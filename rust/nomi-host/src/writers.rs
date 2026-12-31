//! std::io's `Writer`: the standard streams, memory, a file, a function of the
//! program, and another writer through a compressor or in chunks
//! (rt/streams.go, rt/pushwriter.go, internal/stdcompress/stream.go).
//!
//! A write takes the writer's [`Sunk`] while it goes on and puts it back at
//! its end, as a read does a reader's buffer. One whose bytes the program
//! takes stops for each chunk.

use std::collections::VecDeque;
use std::sync::Mutex;

use nomi_crypto::compress::Encoder;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, later, Operation, Turn, Wants};
use crate::io_error::{answered, reply, settle, Did, IoError, CLOSED};
use crate::streams::{locked, CHUNK};
use crate::{Context, Reply};

/// A stream a program writes to that is its own from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standard {
    Output,
    Error,
}

/// What takes the bytes of a writer: a file, or another program's input. One
/// that is dropped is given up.
pub(crate) trait Sink: Send {
    /// Takes all of `octets`. `now` is the program's time.
    fn write(&mut self, now: i64, octets: &[u8]) -> Did<()>;

    /// How the last write ended, or `None` when what it was given is still on
    /// its way. No other write is made until then.
    fn written(&mut self) -> Option<Did<()>> {
        Some(Ok(()))
    }

    /// What it waits for while that is on its way.
    fn wait(&self, _: &mut dyn Context) -> Wants {
        later()
    }

    /// Ends it, and keeps what was written.
    fn commit(&mut self) -> Did<()>;

    /// Ends it. What was written to take another file's place does not.
    fn abort(&mut self) {
        // There is nobody to tell.
        let _ = self.commit();
    }
}

/// std's `Writer`.
pub(crate) enum Writer {
    Standard(Standard),
    Own(Mutex<State>),
}

pub(crate) enum State {
    Open(Sunk),
    /// A write has it.
    Writing,
    /// It is closed, and collected this.
    Closed(Vec<u8>),
}

pub(crate) struct Sunk {
    to: To,
    /// What was written and not sent on, or `None` when each write is sent on
    /// as it is made.
    waiting: Option<Vec<u8>>,
    /// Why it takes no more. A writer that sends its bytes on later fails at
    /// each write after one that could not be.
    failed: Option<IoError>,
}

enum To {
    /// `Writer.collect`'s.
    Memory(Vec<u8>),
    Sink(Box<dyn Sink>),
    /// `Writer.from_fn`'s.
    Program {
        write: Value,
        close: Value,
    },
    Encoded(Box<Encoded>),
}

/// How the bytes of a writer go into another one.
pub(crate) enum Coder {
    Compressed(Box<Encoder>),
    /// In HTTP's chunks (`httputil.NewChunkedWriter`).
    Chunked,
}

impl Coder {
    /// The writes that `octets` and what `then` adds come to, and what the
    /// writer below does after them. A flush of a compressor goes on to that
    /// writer, and a close does not.
    fn writes(&mut self, octets: &[u8], then: Then) -> (Vec<Vec<u8>>, Then) {
        match (self, then) {
            (Coder::Compressed(encoder), Then::Nothing) => {
                (vec![encoder.write(octets)], Then::Nothing)
            }
            (Coder::Compressed(encoder), Then::Flush) => (vec![encoder.flush()], Then::Flush),
            (Coder::Compressed(encoder), Then::Close) => (vec![encoder.close()], Then::Nothing),
            // One of nothing would be the last.
            (Coder::Chunked, Then::Nothing) if octets.is_empty() => (Vec::new(), Then::Nothing),
            (Coder::Chunked, Then::Nothing) => {
                let size = format!("{:x}\r\n", octets.len()).into_bytes();
                (vec![size, octets.to_vec(), b"\r\n".to_vec()], Then::Nothing)
            }
            (Coder::Chunked, Then::Flush) => (Vec::new(), Then::Nothing),
            (Coder::Chunked, Then::Close) => (vec![b"0\r\n".to_vec()], Then::Nothing),
        }
    }
}

/// A writer whose bytes go into another one through a [`Coder`].
struct Encoded {
    coder: Coder,
    into: Shared<Writer>,
    /// The write below that is on its way, and those after it.
    below: Option<Box<Writing>>,
    left: VecDeque<(Vec<u8>, Then)>,
    /// Why the writer below took no more. Nothing is compressed after it.
    broken: Option<IoError>,
}

impl Encoded {
    /// Writes what `octets` and `then` come to below.
    fn send(
        &mut self,
        cx: &mut dyn Context,
        octets: &[u8],
        then: Then,
    ) -> Result<Turn<Did<()>>, Halt> {
        if let Some(error) = &self.broken {
            return Ok(Turn::Done(Err(error.clone())));
        }
        let (writes, then) = self.coder.writes(octets, then);
        let writes = writes.into_iter().map(|octets| (octets, then));
        self.left = writes
            .filter(|(octets, then)| !octets.is_empty() || *then != Then::Nothing)
            .collect();
        self.go(cx, None)
    }

    /// Goes on with the writes below.
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<()>>, Halt> {
        loop {
            let mut below = match self.below.take() {
                Some(below) => below,
                None => {
                    let Some((octets, then)) = self.left.pop_front() else {
                        return Ok(Turn::Done(Ok(())));
                    };
                    match Writing::start(self.into.clone(), octets, then)? {
                        Ok(writing) => Box::new(writing),
                        Err(error) => return Ok(self.failed(error)),
                    }
                }
            };
            match below.step(cx, answer.take())? {
                Turn::Wait(wants) => {
                    self.below = Some(below);
                    return Ok(Turn::Wait(wants));
                }
                Turn::Done(Ok(())) => {}
                Turn::Done(Err(error)) => return Ok(self.failed(error)),
            }
        }
    }

    fn failed(&mut self, error: IoError) -> Turn<Did<()>> {
        self.left.clear();
        if let Coder::Compressed(_) = self.coder {
            self.broken = Some(error.clone());
        }
        Turn::Done(Err(error))
    }
}

/// What still waits when nothing holds the writer any more, or the program is
/// over, is sent on. A function of the program is not called for it, and
/// nothing is compressed.
impl Drop for Sunk {
    fn drop(&mut self) {
        if let (To::Sink(sink), Some(waiting), None) = (&mut self.to, &self.waiting, &self.failed) {
            if !waiting.is_empty() {
                // There is nobody to tell.
                let _ = sink.write(0, waiting);
            }
        }
    }
}

impl Opaque for Writer {
    fn type_name(&self) -> &str {
        "io.Writer"
    }
}

impl Writer {
    pub(crate) fn standard(stream: Standard) -> Shared<Writer> {
        Shared::new(Writer::Standard(stream))
    }

    fn of(to: To, buffered: bool) -> Shared<Writer> {
        Shared::new(Writer::Own(Mutex::new(State::Open(Sunk {
            to,
            waiting: buffered.then(Vec::new),
            failed: None,
        }))))
    }

    pub(crate) fn memory() -> Shared<Writer> {
        Writer::of(To::Memory(Vec::new()), false)
    }

    pub(crate) fn over(sink: Box<dyn Sink>, buffered: bool) -> Shared<Writer> {
        Writer::of(To::Sink(sink), buffered)
    }

    /// `Writer.from_fn`.
    pub(crate) fn from_fn(write: &Value, close: &Value, unbuffered: bool) -> Shared<Writer> {
        let (write, close) = (write.clone(), close.clone());
        Writer::of(To::Program { write, close }, !unbuffered)
    }

    /// One into another writer.
    pub(crate) fn encoded(coder: Coder, into: Shared<Writer>) -> Shared<Writer> {
        let encoded = Encoded {
            coder,
            into,
            below: None,
            left: VecDeque::new(),
            broken: None,
        };
        Writer::of(To::Encoded(Box::new(encoded)), true)
    }

    /// `Writer.discard`: ends a write the program gave up.
    pub(crate) fn discard(&self) -> Value {
        if let Writer::Own(state) = self {
            let mut state = locked(state);
            if let State::Open(sunk) = &mut *state {
                if let (To::Sink(sink), Some(waiting)) = (&mut sunk.to, &mut sunk.waiting) {
                    if sunk.failed.is_none() {
                        let _ = sink.write(0, waiting);
                    }
                    waiting.clear();
                }
                if let To::Sink(sink) = &mut sunk.to {
                    sink.abort();
                }
                let collected = sunk.collected();
                *state = State::Closed(collected);
            }
        }
        Value::Unit
    }

    /// `io.collected`.
    pub(crate) fn collected(&self) -> Bytes {
        let Writer::Own(state) = self else {
            return Bytes::from(&[][..]);
        };
        match &*locked(state) {
            State::Closed(octets) => Bytes::from(&octets[..]),
            State::Open(sunk) => match &sunk.to {
                To::Memory(octets) => Bytes::from(&octets[..]),
                _ => Bytes::from(&[][..]),
            },
            State::Writing => Bytes::from(&[][..]),
        }
    }
}

impl Sunk {
    /// What is kept of it when it is closed.
    fn collected(&mut self) -> Vec<u8> {
        match &mut self.to {
            To::Memory(octets) => std::mem::take(octets),
            _ => Vec::new(),
        }
    }
}

/// What a write does when its bytes are taken.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    Nothing,
    Flush,
    Close,
}

/// A write, a flush or a close in progress.
pub(crate) struct Writing {
    writer: Shared<Writer>,
    /// `None` when the writer is a standard stream.
    open: Option<Sunk>,
    octets: Vec<u8>,
    /// How many of them are taken.
    at: usize,
    /// Whether there is nothing more to send on of what comes unbuffered.
    sent: bool,
    then: Then,
    /// Whether it has got to a flush of what it writes to.
    flushing: bool,
    /// What a close that has got to its last step answers, unless that fails.
    closing: Option<Did<()>>,
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let (Writer::Own(state), Some(mut sunk)) = (&*self.writer, self.open.take()) {
            if let To::Encoded(encoded) = &mut sunk.to {
                encoded.below = None;
                encoded.left.clear();
            }
            *locked(state) = match self.closing {
                Some(_) => State::Closed(sunk.collected()),
                None => State::Open(sunk),
            };
        }
    }
}

impl Writing {
    pub(crate) fn start(
        writer: Shared<Writer>,
        octets: Vec<u8>,
        then: Then,
    ) -> Result<Did<Writing>, Halt> {
        let open = match &*writer {
            Writer::Standard(_) => None,
            Writer::Own(state) => {
                let mut state = locked(state);
                match std::mem::replace(&mut *state, State::Writing) {
                    State::Open(sunk) => Some(sunk),
                    State::Writing => {
                        return Err(Halt::unsupported(
                            "a write to a stream in the middle of one",
                        ))
                    }
                    closed @ State::Closed(_) => {
                        *state = closed;
                        return Ok(Err(CLOSED));
                    }
                }
            }
        };
        Ok(Ok(Writing {
            writer,
            open,
            // A flush or a close with no bytes makes no write of its own.
            sent: octets.is_empty() && then != Then::Nothing,
            octets,
            at: 0,
            then,
            flushing: false,
            closing: None,
        }))
    }

    pub(crate) fn step(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<Did<()>>, Halt> {
        let Some(sunk) = &mut self.open else {
            if let Writer::Standard(stream) = *self.writer {
                cx.write(stream, &self.octets);
            }
            return Ok(Turn::Done(Ok(())));
        };
        if let Some(answer) = answer {
            let taken = match &mut sunk.to {
                To::Sink(sink) => match sink.written() {
                    Some(taken) => taken,
                    None => return Ok(Turn::Wait(sink.wait(cx))),
                },
                To::Encoded(encoded) => match encoded.go(cx, Some(answer))? {
                    Turn::Done(taken) => taken,
                    waits => return Ok(waits),
                },
                _ => answered(answer)?.map(drop),
            };
            if let Some(ending) = &self.closing {
                return Ok(Turn::Done(ending.clone().and(taken)));
            }
            if self.flushing {
                return Ok(Turn::Done(taken));
            }
            match taken {
                Ok(()) => match &mut sunk.waiting {
                    Some(waiting) => waiting.clear(),
                    None => self.sent = true,
                },
                Err(error) => return self.fail(cx, error),
            }
        }
        loop {
            if let Some(error) = sunk.failed.clone() {
                return self.fail(cx, error);
            }
            let chunk = match &mut sunk.waiting {
                None if self.sent => break,
                None => &self.octets[..],
                Some(waiting) => {
                    let room = CHUNK - waiting.len();
                    let rest = &self.octets[self.at..];
                    let taken = rest.len().min(room);
                    waiting.extend_from_slice(&rest[..taken]);
                    self.at += taken;
                    let more = rest.len() > taken;
                    if !more && (self.then == Then::Nothing || waiting.is_empty()) {
                        break;
                    }
                    &waiting[..]
                }
            };
            let taken = match &mut sunk.to {
                To::Memory(octets) => {
                    octets.extend_from_slice(chunk);
                    Ok(())
                }
                To::Sink(sink) => match sink.write(cx.now(), chunk).map(|()| sink.written()) {
                    Ok(Some(taken)) => taken,
                    Ok(None) => return Ok(Turn::Wait(sink.wait(cx))),
                    Err(error) => Err(error),
                },
                // No write of nothing is made.
                To::Program { .. } if chunk.is_empty() => Ok(()),
                To::Program { write, .. } => {
                    let args = vec![Value::Bytes(Bytes::from(chunk))];
                    return Ok(Turn::Wait(Wants::Call(write.clone(), args)));
                }
                To::Encoded(encoded) => match encoded.send(cx, chunk, Then::Nothing)? {
                    Turn::Done(taken) => taken,
                    waits => return Ok(waits),
                },
            };
            if let Err(error) = taken {
                return self.fail(cx, error);
            }
            match &mut sunk.waiting {
                Some(waiting) => waiting.clear(),
                None => self.sent = true,
            }
        }
        match (self.then, &mut sunk.to) {
            (Then::Close, _) => self.close(cx, Ok(())),
            (Then::Flush, To::Encoded(encoded)) => {
                self.flushing = true;
                encoded.send(cx, &[], Then::Flush)
            }
            _ => Ok(Turn::Done(Ok(()))),
        }
    }

    /// Ends the write with an error of a chunk.
    fn fail(&mut self, cx: &mut dyn Context, error: IoError) -> Result<Turn<Did<()>>, Halt> {
        if let Some(sunk) = &mut self.open {
            if sunk.waiting.is_some() {
                sunk.failed = Some(error.clone());
            }
        }
        match self.then {
            Then::Close => self.close(cx, Err(error)),
            _ => Ok(Turn::Done(Err(error))),
        }
    }

    /// Closes what it writes to, for an answer of `flushed` unless that fails.
    fn close(&mut self, cx: &mut dyn Context, flushed: Did<()>) -> Result<Turn<Did<()>>, Halt> {
        self.closing = Some(flushed.clone());
        let to = self.open.as_mut().map(|sunk| &mut sunk.to);
        Ok(match (to, flushed) {
            (None | Some(To::Memory(_)), flushed) => Turn::Done(flushed),
            (Some(To::Program { close, .. }), _) => {
                Turn::Wait(Wants::Call(close.clone(), Vec::new()))
            }
            (Some(To::Sink(sink)), Ok(())) => Turn::Done(sink.commit()),
            (Some(To::Sink(sink)), Err(error)) => {
                sink.abort();
                Turn::Done(Err(error))
            }
            (Some(To::Encoded(encoded)), Ok(())) => encoded.send(cx, &[], Then::Close)?,
            (Some(To::Encoded(encoded)), Err(error)) => match encoded.coder {
                Coder::Compressed(_) => Turn::Done(Err(error)),
                // Go writes the last chunk all the same.
                Coder::Chunked => match encoded.send(cx, &[], Then::Close)? {
                    Turn::Wait(wants) => Turn::Wait(wants),
                    Turn::Done(_) => Turn::Done(Err(error)),
                },
            },
        })
    }
}

impl Operation for Writing {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        Ok(match self.step(cx, answer)? {
            Turn::Done(did) => Turn::Done(settle(did)?),
            Turn::Wait(wants) => Turn::Wait(wants),
        })
    }
}

/// Writes to a stream, flushes it or closes it.
pub(crate) fn write(
    cx: &mut dyn Context,
    to: Shared<Writer>,
    octets: &[u8],
    then: Then,
) -> Result<Reply, Halt> {
    match Writing::start(to, octets.to_vec(), then)? {
        Ok(writing) => begin(cx, writing),
        Err(error) => reply(Err::<(), _>(error)),
    }
}
