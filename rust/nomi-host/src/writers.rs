//! std::io's `Writer`: the standard streams, memory, a file, and a function
//! of the program (rt/streams.go, rt/pushwriter.go).
//!
//! A write takes the writer's [`Sunk`] while it goes on and puts it back at
//! its end, as a read does a reader's buffer. One whose bytes the program
//! takes stops for each chunk.

use std::sync::Mutex;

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
}

/// What still waits when nothing holds the writer any more, or the program is
/// over, is sent on. A function of the program is not called for it.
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
    /// What a close that has got to its last step answers, unless that fails.
    closing: Option<Did<()>>,
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let (Writer::Own(state), Some(mut sunk)) = (&*self.writer, self.open.take()) {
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
            octets,
            at: 0,
            sent: then != Then::Nothing,
            then,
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
                let text = std::str::from_utf8(&self.octets);
                let refused = |_| Halt::unsupported("output that is not UTF-8");
                cx.write(stream, text.map_err(refused)?);
            }
            return Ok(Turn::Done(Ok(())));
        };
        if let Some(answer) = answer {
            let taken = match &mut sunk.to {
                To::Sink(sink) => match sink.written() {
                    Some(taken) => taken,
                    None => return Ok(Turn::Wait(later())),
                },
                _ => answered(answer)?.map(drop),
            };
            if let Some(ending) = &self.closing {
                return Ok(Turn::Done(ending.clone().and(taken)));
            }
            match taken {
                Ok(()) => match &mut sunk.waiting {
                    Some(waiting) => waiting.clear(),
                    None => self.sent = true,
                },
                Err(error) => return Ok(self.fail(error)),
            }
        }
        loop {
            if let Some(error) = sunk.failed.clone() {
                return Ok(self.fail(error));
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
                    Ok(None) => return Ok(Turn::Wait(later())),
                    Err(error) => Err(error),
                },
                // No write of nothing is made.
                To::Program { .. } if chunk.is_empty() => Ok(()),
                To::Program { write, .. } => {
                    let args = vec![Value::Bytes(Bytes::from(chunk))];
                    return Ok(Turn::Wait(Wants::Call(write.clone(), args)));
                }
            };
            if let Err(error) = taken {
                return Ok(self.fail(error));
            }
            match &mut sunk.waiting {
                Some(waiting) => waiting.clear(),
                None => self.sent = true,
            }
        }
        if self.then != Then::Close {
            return Ok(Turn::Done(Ok(())));
        }
        Ok(self.close(Ok(())))
    }

    /// Ends the write with an error of a chunk.
    fn fail(&mut self, error: IoError) -> Turn<Did<()>> {
        if let Some(sunk) = &mut self.open {
            if sunk.waiting.is_some() {
                sunk.failed = Some(error.clone());
            }
        }
        match self.then {
            Then::Close => self.close(Err(error)),
            _ => Turn::Done(Err(error)),
        }
    }

    /// Closes what it writes to, for an answer of `flushed` unless that fails.
    fn close(&mut self, flushed: Did<()>) -> Turn<Did<()>> {
        self.closing = Some(flushed.clone());
        match self.open.as_mut().map(|sunk| &mut sunk.to) {
            None | Some(To::Memory(_)) => Turn::Done(flushed),
            Some(To::Program { close, .. }) => Turn::Wait(Wants::Call(close.clone(), Vec::new())),
            Some(To::Sink(sink)) => match flushed {
                Ok(()) => Turn::Done(sink.commit()),
                Err(error) => {
                    sink.abort();
                    Turn::Done(Err(error))
                }
            },
        }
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
