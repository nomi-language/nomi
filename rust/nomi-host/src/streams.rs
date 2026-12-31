//! std::io's `Reader`: standard input, a file, and data the program holds or
//! makes as it is read (rt/streams.go, rt/input.go, rt/pullreader.go).
//!
//! A read takes the reader's [`Buffer`] while it goes on and puts it back at
//! its end. One that finds it taken waits until it is back, as a read waits for
//! the lock of a Go reader, whatever the read before it waits for. A read that
//! needs bytes the program makes stops there (`ask.rs`), so no read runs Nomi
//! code itself.
//!
//! Text here is UTF-8, so what a program writes to a standard stream has to
//! be, and octets that are not are refused as unsupported.

use std::io::{ErrorKind, Read};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Str, Value};

use crate::ask::{begin, Operation, Turn, Waiting, Wants};
use crate::io_error::{answered, settle, text, Did, IoError, CLOSED};
use crate::value::Answer;
use crate::writers::{write, Then, Writer, Writing};
use crate::{argument, fault, Acting, Context, Reply};

/// How much is read ahead of a program that takes less, how much a writer
/// holds back, and how much one step of a copy moves.
pub(crate) const CHUNK: usize = 64 << 10;

/// The most that one read answers (`readChunk` in rt/filehandle.go).
pub(crate) const MOST: usize = 1 << 20;

/// What the operating system reads for a [`Buffer`]. A read that would wait may
/// fail with `WouldBlock` instead, and is made again later.
pub(crate) trait Input: Read + Send {
    /// Whether it is not read again once a read of it has met its end. A file
    /// is, since it may have grown.
    fn ends_for_good(&self) -> bool {
        false
    }

    /// What a read that failed with `WouldBlock` waits for. One that never
    /// does has nothing to say of it.
    fn wait(&self, _: &mut dyn Context) -> Wants {
        Wants::Time(0)
    }

    fn close(&mut self) -> Did<()> {
        Ok(())
    }
}

/// Standard input, whose end is for good (`end` of rt/input.go).
struct Standing(Box<dyn Read + Send>);

impl Read for Standing {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(into)
    }
}

impl Input for Standing {
    fn ends_for_good(&self) -> bool {
        true
    }
}

/// Where the bytes a [`Buffer`] does not hold come from.
enum Source {
    /// It holds them all.
    Held,
    Machine(Box<dyn Input>),
    /// A function that answers the next chunk, or an engine's own handle.
    Program(Value),
    /// Another stream, on its way through this.
    Stage(Box<dyn Stage>),
}

impl Source {
    /// Whether it is not asked again once it has said that it is at its end.
    fn ends_for_good(&self) -> bool {
        match self {
            // What a program makes ends once (`done` of rt/pullreader.go).
            Source::Held | Source::Program(_) => true,
            Source::Machine(input) => input.ends_for_good(),
            // It knows whether there can be more.
            Source::Stage(_) => false,
        }
    }
}

/// What makes the bytes of a stream from another's: a limit, a decoder.
pub(crate) trait Stage: Send {
    /// The next of them, or `None` at the end, after which a later read asks
    /// again. `answer` is what the last call waited for.
    fn next(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt>;
}

/// Bytes that were read ahead of what a program has taken, and where the rest
/// come from.
pub struct Buffer {
    name: Str,
    source: Source,
    octets: Vec<u8>,
    /// Where those not taken yet start.
    at: usize,
    /// How many of them are read ahead. The others wait to be, so that a read
    /// answers as much as it does of a chunk no longer than [`CHUNK`].
    ahead: usize,
    /// The start of a line longer than that.
    line: Vec<u8>,
    /// Whether the source has said that it is at its end. As in Go's bufio, one
    /// read answers that and the next asks the source again, unless it
    /// [ends for good](Source::ends_for_good).
    ended: bool,
}

/// What a buffer has for a read.
pub enum Got {
    Octets(Vec<u8>),
    End,
    /// Its source is to give a chunk first, which the program may have to run
    /// for.
    Ask,
    /// The machine's has nothing yet.
    Later,
    /// The read failed with this `io.Error`.
    Failed(Value),
}

enum Filled {
    More,
    End,
    Ask,
    Later,
    Failed(Value),
}

pub(crate) const STANDARD: &str = "<stdin>";

impl Buffer {
    fn new(name: impl Into<Str>, octets: &[u8], source: Source) -> Buffer {
        Buffer {
            name: name.into(),
            ended: matches!(source, Source::Held),
            source,
            octets: octets.to_vec(),
            at: 0,
            ahead: 0,
            line: Vec::new(),
        }
    }

    /// A program's standard input.
    pub fn standard_input(input: Box<dyn Read + Send>) -> Buffer {
        Buffer::new(STANDARD, &[], Source::Machine(Box::new(Standing(input))))
    }

    /// Standard input that is this text.
    pub fn standard_text(text: &str) -> Buffer {
        Buffer::new(STANDARD, text.as_bytes(), Source::Held)
    }

    fn take(&mut self, count: usize) -> Vec<u8> {
        let taken = self.octets[self.at..self.at + count].to_vec();
        self.at += count;
        self.ahead = self.ahead.saturating_sub(count);
        taken
    }

    /// Reads further ahead, `most` bytes of the machine's at once.
    fn fill(&mut self, most: usize) -> Result<Filled, Halt> {
        let waiting = self.octets.len() - self.at - self.ahead;
        if waiting > 0 {
            self.ahead += waiting.min(CHUNK.saturating_sub(self.ahead));
            return Ok(Filled::More);
        }
        if self.ended {
            self.ended = self.source.ends_for_good();
            return Ok(Filled::End);
        }
        match &mut self.source {
            Source::Held => Ok(Filled::End),
            Source::Program(_) | Source::Stage(_) => Ok(Filled::Ask),
            Source::Machine(input) => {
                let mut chunk = vec![0; most];
                let read = loop {
                    match input.read(&mut chunk) {
                        Err(e) if e.kind() == ErrorKind::Interrupted => {}
                        read => break read,
                    }
                };
                match read {
                    Ok(count) => {
                        self.give((count > 0).then_some(&chunk[..count]));
                        self.fill(most)
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(Filled::Later),
                    Err(error) => {
                        self.failed();
                        let error = IoError::of("read", &self.name, &error);
                        Ok(Filled::Failed(error.value()?))
                    }
                }
            }
        }
    }

    /// Takes the next chunk of its source, or its end.
    fn give(&mut self, chunk: Option<&[u8]>) {
        match chunk {
            Some(chunk) => {
                self.octets.drain(..self.at);
                self.at = 0;
                self.octets.extend_from_slice(chunk);
            }
            None => self.ended = true,
        }
    }

    /// Drops what a read had of a line when its source failed.
    fn failed(&mut self) {
        self.line.clear();
        self.take(self.ahead);
    }

    /// Whether a read answers without its source.
    pub fn has_some(&self) -> bool {
        self.at < self.octets.len() || self.ended
    }

    /// Up to `max` bytes: what is read ahead, or one read's worth.
    pub fn chunk(&mut self, max: usize) -> Result<Got, Halt> {
        while self.ahead == 0 {
            match self.fill(max.max(CHUNK))? {
                // Nothing is read ahead of a read that takes as much.
                Filled::More if max >= CHUNK => self.ahead = self.octets.len() - self.at,
                Filled::More => {}
                Filled::End => return Ok(Got::End),
                Filled::Ask => return Ok(Got::Ask),
                Filled::Later => return Ok(Got::Later),
                Filled::Failed(error) => return Ok(Got::Failed(error)),
            }
        }
        let taken = Got::Octets(self.take(self.ahead.min(max)));
        self.ahead = self.ahead.min(CHUNK);
        Ok(taken)
    }

    /// The next line, without what ends it.
    pub fn line(&mut self) -> Result<Got, Halt> {
        loop {
            let ahead = &self.octets[self.at..self.at + self.ahead];
            let end = ahead.iter().position(|&b| b == b'\n');
            if end.is_some() || self.ahead == CHUNK {
                let part = self.take(end.map_or(CHUNK, |end| end + 1));
                self.line.extend(part);
            }
            let ends = end.is_some()
                || match self.fill(CHUNK)? {
                    Filled::More => false,
                    Filled::Ask => return Ok(Got::Ask),
                    Filled::Later => return Ok(Got::Later),
                    Filled::Failed(error) => return Ok(Got::Failed(error)),
                    Filled::End => {
                        let rest = self.take(self.ahead);
                        self.line.extend(rest);
                        if self.line.is_empty() {
                            return Ok(Got::End);
                        }
                        true
                    }
                };
            if ends {
                let mut line = std::mem::take(&mut self.line);
                for end in [b'\n', b'\r'] {
                    if line.last() == Some(&end) {
                        line.pop();
                    }
                }
                return Ok(Got::Octets(line));
            }
        }
    }
}

/// std's `Reader`.
pub struct Reader(Option<Mutex<Open>>);

enum Open {
    Yes(Buffer),
    /// A read has the buffer, and others wait for it.
    Reading(Option<Shared<Waiting>>),
    No,
}

impl Opaque for Reader {
    fn type_name(&self) -> &str {
        "io.Reader"
    }
}

pub(crate) fn locked<T: ?Sized>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing that holds the lock can leave the state half changed.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Reader {
    /// `io.stdin`, which names standard input: a read finds what that is when
    /// it is made.
    pub(crate) fn standard() -> Shared<Reader> {
        Shared::new(Reader(None))
    }

    fn of(buffer: Buffer) -> Shared<Reader> {
        Shared::new(Reader(Some(Mutex::new(Open::Yes(buffer)))))
    }

    pub(crate) fn held(name: &'static str, octets: &[u8]) -> Shared<Reader> {
        Reader::of(Buffer::new(name, octets, Source::Held))
    }

    pub(crate) fn over(name: &str, input: Box<dyn Input>) -> Shared<Reader> {
        Reader::of(Buffer::new(name, &[], Source::Machine(input)))
    }

    pub(crate) fn through(name: &'static str, stage: impl Stage + 'static) -> Shared<Reader> {
        Reader::of(Buffer::new(name, &[], Source::Stage(Box::new(stage))))
    }

    /// A reader whose bytes come from the program: from a function that
    /// answers the next chunk, or from an engine's own handle. A read of it
    /// answers [`Reply::Ask`] when it needs one.
    pub fn pulled(name: &'static str, source: Value) -> Shared<Reader> {
        Reader::of(Buffer::new(name, &[], Source::Program(source)))
    }
}

/// How much one read takes.
#[derive(Clone, Copy)]
pub(crate) enum Much {
    Line,
    UpTo(usize),
}

/// A read in progress, or several of one reader that no other comes between.
pub(crate) struct Reading {
    reader: Shared<Reader>,
    /// `None` when the reader is standard input, and while another read has it.
    buffer: Option<Buffer>,
    /// It ends the reader.
    closes: bool,
}

impl Drop for Reading {
    fn drop(&mut self) {
        if let (Some(state), Some(mut buffer)) = (&self.reader.0, self.buffer.take()) {
            // A line that a fault cut short is not read again.
            buffer.line.clear();
            let open = match self.closes {
                true => Open::No,
                false => Open::Yes(buffer),
            };
            let had = std::mem::replace(&mut *locked(state), open);
            if let Open::Reading(Some(waiting)) = had {
                waiting.wake_all();
            }
        }
    }
}

impl Reading {
    /// A read of `reader`, whose turn comes with its first step.
    pub(crate) fn of(reader: Shared<Reader>) -> Reading {
        Reading {
            reader,
            buffer: None,
            closes: false,
        }
    }

    /// Takes the buffer, or waits for the read that has it.
    fn take(&mut self, cx: &mut dyn Context) -> Turn<Did<()>> {
        let state = match &self.reader.0 {
            Some(state) if self.buffer.is_none() => state,
            _ => return Turn::Done(Ok(())),
        };
        let mut state = locked(state);
        match std::mem::replace(&mut *state, Open::Reading(None)) {
            Open::Yes(buffer) => {
                self.buffer = Some(buffer);
                Turn::Done(Ok(()))
            }
            Open::Reading(waiting) => {
                let waiting = waiting.unwrap_or_default();
                let wait = waiting.list(&cx.waker());
                *state = Open::Reading(Some(waiting));
                Turn::Wait(Wants::Outside(wait))
            }
            Open::No => {
                *state = Open::No;
                Turn::Done(Err(CLOSED))
            }
        }
    }

    fn name(&self) -> &str {
        self.buffer.as_ref().map_or(STANDARD, |b| &b.name)
    }

    /// The next bytes, or `None` at the end. A chunk its source answers may be
    /// a String.
    pub(crate) fn next(
        &mut self,
        cx: &mut dyn Context,
        much: Much,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        if self.buffer.is_none() && self.reader.0.is_some() {
            // Whatever came was the turn.
            answer = None;
            match self.take(cx) {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Err(error)) => return Ok(Turn::Done(Err(error))),
                Turn::Done(Ok(())) => {}
            }
        }
        let given = answer.filter(|_| self.source().is_some());
        if let (Some(answer), Some(buffer)) = (given, &mut self.buffer) {
            let wrong = || Halt::malformed(format!("a reader's source answered {answer:?}"));
            match answered(answer)? {
                Err(error) => {
                    buffer.failed();
                    return Ok(Turn::Done(Err(error)));
                }
                Ok(chunk) => match chunk.as_variant().ok_or_else(wrong)?.payload() {
                    None => buffer.give(None),
                    Some(Value::Bytes(chunk)) => buffer.give(Some(chunk)),
                    Some(Value::String(chunk)) => buffer.give(Some(chunk.as_bytes())),
                    Some(_) => return Err(wrong()),
                },
            }
        }
        let got = loop {
            let got = match (&mut self.buffer, much) {
                (Some(buffer), Much::Line) => buffer.line()?,
                (Some(buffer), Much::UpTo(max)) => buffer.chunk(max)?,
                (None, Much::Line) => cx.read_line()?,
                (None, Much::UpTo(max)) => cx.read_chunk(max)?,
            };
            let Some(buffer) = &mut self.buffer else {
                break got;
            };
            let (Got::Ask, Source::Stage(stage)) = (&got, &mut buffer.source) else {
                break got;
            };
            match stage.next(cx, answer.take())? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Ok(chunk)) => buffer.give(chunk.as_deref()),
                Turn::Done(Err(error)) => {
                    buffer.failed();
                    return Ok(Turn::Done(Err(error)));
                }
            }
        };
        Ok(match got {
            Got::Octets(octets) => Turn::Done(Ok(Some(octets))),
            Got::End => Turn::Done(Ok(None)),
            Got::Failed(error) => Turn::Done(Err(IoError::Made(error))),
            Got::Later => Turn::Wait(match self.buffer.as_ref().map(|b| &b.source) {
                Some(Source::Machine(input)) => input.wait(cx),
                // Standard input that another process has made not to block.
                // Its reads take a worker, and so does the wait.
                _ => {
                    cx.input_is_ready(Duration::from_millis(2));
                    Wants::Time(0)
                }
            }),
            Got::Ask => Turn::Wait(match self.source() {
                Some(function @ Value::Function(_)) => Wants::Call(function.clone(), Vec::new()),
                Some(handle) => Wants::Chunk(handle.clone()),
                None => return Err(Halt::malformed("a read that waits for nothing")),
            }),
        })
    }

    /// Where the program makes its bytes.
    fn source(&self) -> Option<&Value> {
        match self.buffer.as_ref().map(|b| &b.source) {
            Some(Source::Program(source)) => Some(source),
            _ => None,
        }
    }
}

/// One stream's bytes, a read of its own for each chunk.
pub(crate) struct Chunks {
    from: Shared<Reader>,
    reading: Option<Reading>,
}

impl Chunks {
    pub(crate) fn of(from: Shared<Reader>) -> Chunks {
        let reading = None;
        Chunks { from, reading }
    }

    /// Up to `max` bytes, or `None` at the end.
    pub(crate) fn next(
        &mut self,
        cx: &mut dyn Context,
        max: usize,
        answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        let mut reading = match self.reading.take() {
            Some(reading) => reading,
            None => Reading::of(self.from.clone()),
        };
        let turn = reading.next(cx, Much::UpTo(max), answer)?;
        if let Turn::Wait(_) = turn {
            self.reading = Some(reading);
        }
        Ok(turn)
    }

    /// Ends a read that nobody goes on with.
    pub(crate) fn give_up(&mut self) {
        self.reading = None;
    }
}

/// What a read of a program's answers.
enum Asks {
    Line,
    Chunk(usize),
    All(Vec<u8>),
    Text(Vec<u8>),
}

/// A read a program makes.
pub(crate) struct ReadOp {
    reading: Reading,
    asks: Asks,
}

impl ReadOp {
    /// `Reader.read_all`.
    pub(crate) fn all(reader: Shared<Reader>) -> ReadOp {
        let (reading, asks) = (Reading::of(reader), Asks::All(Vec::new()));
        ReadOp { reading, asks }
    }
}

fn read(cx: &mut dyn Context, reader: Shared<Reader>, asks: Asks) -> Result<Reply, Halt> {
    let reading = Reading::of(reader);
    begin(cx, ReadOp { reading, asks })
}

impl Operation for ReadOp {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        loop {
            let much = match &self.asks {
                Asks::Line => Much::Line,
                Asks::Chunk(max) => Much::UpTo(*max),
                Asks::All(_) | Asks::Text(_) => Much::UpTo(CHUNK),
            };
            let got = match self.reading.next(cx, much, answer.take())? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(got) => got,
            };
            let name = self.reading.name();
            let done = match (got, &mut self.asks) {
                (Err(error), _) => Err(error),
                (Ok(line), Asks::Line) => {
                    let line = line.map(|line| text(name, line)).transpose();
                    line.map(Answer::answer)
                }
                (Ok(chunk), Asks::Chunk(_)) => Ok(chunk.map(|c| Bytes::from(&c[..])).answer()),
                (Ok(Some(octets)), Asks::All(all) | Asks::Text(all)) => {
                    all.extend(octets);
                    continue;
                }
                (Ok(None), Asks::All(all)) => Ok(Bytes::from(&all[..]).answer()),
                (Ok(None), Asks::Text(all)) => text(name, std::mem::take(all)).map(Answer::answer),
            };
            return Ok(Turn::Done(settle(done)?));
        }
    }
}

/// `Reader.close`. Closing standard input does nothing.
struct Close(Reading);

impl Operation for Close {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        if self.0.buffer.is_none() {
            answer = None;
            match self.0.take(cx) {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Err(error)) => return Ok(Turn::Done(settle(Err::<(), _>(error))?)),
                Turn::Done(Ok(())) => {}
            }
        }
        let Some(buffer) = &mut self.0.buffer else {
            return Ok(Turn::Done(settle(Ok(()))?));
        };
        let done = match (&mut buffer.source, answer) {
            (_, Some(answer)) => answered(answer)?.map(drop),
            // A function has nothing to end.
            (Source::Program(handle @ Value::Handle(_)), None) if !buffer.ended => {
                return Ok(Turn::Wait(Wants::End(handle.clone())));
            }
            (Source::Machine(input), None) => input.close(),
            _ => Ok(()),
        };
        Ok(Turn::Done(settle(done)?))
    }
}

/// `Reader.copy_to`: a chunk is read and written at a time, and each is a
/// read and a write of its own.
struct Copy {
    from: Chunks,
    to: Shared<Writer>,
    total: usize,
    writing: Option<Writing>,
}

impl Copy {
    fn run(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<usize>>, Halt> {
        loop {
            if let Some(writing) = &mut self.writing {
                match writing.step(cx, answer.take())? {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    Turn::Done(Err(error)) => return Ok(Turn::Done(Err(error))),
                    Turn::Done(Ok(())) => self.writing = None,
                }
            }
            let octets = match self.from.next(cx, CHUNK, answer.take())? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Err(error)) => return Ok(Turn::Done(Err(error))),
                Turn::Done(Ok(None)) => return Ok(Turn::Done(Ok(self.total))),
                Turn::Done(Ok(Some(octets))) => octets,
            };
            // The count is answered only when every chunk is written.
            self.total += octets.len();
            match Writing::start(self.to.clone(), octets, Then::Nothing)? {
                Ok(writing) => self.writing = Some(writing),
                Err(error) => return Ok(Turn::Done(Err(error))),
            }
        }
    }
}

impl Operation for Copy {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        Ok(match self.run(cx, answer)? {
            Turn::Done(did) => Turn::Done(settle(did)?),
            Turn::Wait(wants) => Turn::Wait(wants),
        })
    }
}

/// The functions that read or write a stream.
pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "io.read_line" => |cx, _| read(cx, Reader::standard(), Asks::Line),
        "io.Reader.read_line" => |cx, a| read(cx, argument(a, 0)?, Asks::Line),
        "io.read_up_to" => |cx, a| {
            let max: &Int = argument(a, 1)?;
            let bound = usize::try_from(max.saturated()).unwrap_or(0).min(MOST);
            if bound == 0 {
                let what = format!("Reader.read: max is {max}; it must be at least 1");
                return Err(fault(what));
            }
            read(cx, argument(a, 0)?, Asks::Chunk(bound))
        },
        "io.Reader.read_all" => |cx, a| read(cx, argument(a, 0)?, Asks::All(Vec::new())),
        "io.Reader.read_all_text" => |cx, a| read(cx, argument(a, 0)?, Asks::Text(Vec::new())),
        "io.Reader.copy_to" => |cx, a| {
            let copy = Copy {
                from: Chunks::of(argument(a, 0)?),
                to: argument(a, 1)?,
                total: 0,
                writing: None,
            };
            begin(cx, copy)
        },
        "io.Reader.close" => |cx, a| {
            let mut reading = Reading::of(argument(a, 0)?);
            reading.closes = true;
            begin(cx, Close(reading))
        },
        "io.Writer.write" => |cx, a| write(cx, argument(a, 0)?, argument(a, 1)?, Then::Nothing),
        "io.Writer.write_text" => |cx, a| {
            let text: &str = argument(a, 1)?;
            write(cx, argument(a, 0)?, text.as_bytes(), Then::Nothing)
        },
        "io.Writer.flush" => |cx, a| write(cx, argument(a, 0)?, &[], Then::Flush),
        "io.Writer.close" => |cx, a| write(cx, argument(a, 0)?, &[], Then::Close),
        "io.writer_from_fn" => |_, a| {
            let writer = Writer::from_fn(argument(a, 0)?, argument(a, 1)?, argument(a, 2)?);
            Ok(Reply::Value(writer.answer()))
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    /// Gives a reader's bytes out by chunks of these lengths, one at a time.
    struct Slow(Vec<Vec<u8>>);

    impl Read for Slow {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let Some(chunk) = (!self.0.is_empty()).then(|| self.0.remove(0)) else {
                return Ok(0);
            };
            into[..chunk.len()].copy_from_slice(&chunk);
            Ok(chunk.len())
        }
    }

    impl Input for Slow {}

    fn chunks(chunks: &[&str]) -> Slow {
        Slow(chunks.iter().map(|c| c.as_bytes().to_vec()).collect())
    }

    fn slow(given: &[&str]) -> Buffer {
        Buffer::standard_input(Box::new(chunks(given)))
    }

    fn octets(got: Result<Got, Halt>) -> Option<Vec<u8>> {
        match got {
            Ok(Got::Octets(octets)) => Some(octets),
            Ok(Got::End) => None,
            Ok(Got::Ask | Got::Later | Got::Failed(_)) | Err(_) => panic!("no octets and no end"),
        }
    }

    #[test]
    fn a_line_is_whole_however_its_bytes_come() {
        let mut input = slow(&["a", "b\r", "\n\nc", "d"]);
        let mut line = || octets(input.line()).map(|l| String::from_utf8(l).unwrap());
        let lines: [_; 5] = std::array::from_fn(|_| line());
        let want = [Some("ab"), Some(""), Some("cd"), None, None];
        assert_eq!(lines.each_ref().map(Option::as_deref), want);
    }

    #[test]
    fn a_line_longer_than_what_is_read_ahead_is_whole() {
        let long = "x".repeat(CHUNK + 10);
        let mut input = Buffer::standard_text(&format!("{long}\nend"));
        assert_eq!(octets(input.line()).map(|l| l.len()), Some(CHUNK + 10));
        assert_eq!(octets(input.chunk(2)).as_deref(), Some(&b"en"[..]));
        assert_eq!(octets(input.line()).as_deref(), Some(&b"d"[..]));
        assert_eq!(octets(input.chunk(2)), None);
    }

    /// As bufio reads them: a read that takes less than it reads ahead has
    /// the rest of that first, and one that takes as much has all there is.
    #[test]
    fn a_read_answers_what_is_read_ahead_or_one_read() {
        let mut lengths = Vec::new();
        let mut input = Buffer::new("<bytes>", &[7; 100_000], Source::Held);
        while let Some(chunk) = octets(input.chunk(50_000)) {
            lengths.push(chunk.len());
        }
        assert_eq!(lengths, [50_000, CHUNK - 50_000, 100_000 - CHUNK]);
        let mut input = Buffer::new("<bytes>", &[7; 100_000], Source::Held);
        assert_eq!(octets(input.chunk(MOST)).map(|c| c.len()), Some(100_000));
    }

    fn waits(reply: &Reply) -> bool {
        matches!(reply, Reply::Ask(ask) if matches!(ask.wants(), Wants::Outside(_)))
    }

    /// What a function of the program answers for the next chunk.
    fn chunk(caller: &mut Caller, reply: Reply, text: &str) -> Reply {
        match reply {
            Reply::Ask(ask) if matches!(ask.wants(), Wants::Chunk(_)) => {
                let next = Ok::<_, IoError>(Some(Bytes::from(text.as_bytes())).answer());
                ask.answer(caller, &settle(next).unwrap()).unwrap()
            }
            _ => panic!("it asks for no chunk"),
        }
    }

    /// The bytes of a stream are one read's at a time, and a close waits too.
    #[test]
    fn a_read_waits_for_the_one_before_it() {
        let mut caller = Caller::default();
        let from = [Reader::pulled("<fn>", Value::Unit).answer()];
        let first = caller.begin("io.Reader.read_line", &from);
        let second = caller.begin("io.Reader.read_line", &from);
        let third = caller.begin("io.Reader.close", &from);
        assert!(waits(&second) && waits(&third));
        let first = chunk(&mut caller, first, "one\ntw");
        assert!(matches!(first, Reply::Value(line) if shown(&line).contains("one")));

        // It has its turn, and goes on with what the first left.
        let Reply::Ask(second) = second else {
            panic!("it waits")
        };
        let second = second.answer(&mut caller, &Value::Unit).unwrap();
        let second = chunk(&mut caller, second, "o\n");
        assert!(matches!(second, Reply::Value(line) if shown(&line).contains("two")));
        let closed = caller.finish(third);
        assert!(matches!(answered(&closed), Ok(Ok(_))), "{closed:?}");
        let late = caller.call("io.Reader.read_line", &from);
        assert!(shown(&late).contains("Closed"), "{late:?}");
    }

    /// One that is canceled leaves the stream to the next, and nobody listed.
    #[test]
    fn a_read_that_is_given_up_lets_the_next_go_on() {
        let mut caller = Caller::default();
        let reader = Reader::pulled("<fn>", Value::Unit);
        let from = [reader.answer()];
        let first = caller.begin("io.Reader.read_line", &from);
        let second = caller.begin("io.Reader.read_line", &from);
        let third = caller.begin("io.Reader.read_line", &from);
        assert!(waits(&second) && waits(&third));
        drop(second);
        drop(first);
        let Reply::Ask(third) = third else {
            panic!("it waits")
        };
        let third = third.answer(&mut caller, &Value::Unit).unwrap();
        let third = chunk(&mut caller, third, "one\n");
        assert!(matches!(third, Reply::Value(line) if shown(&line).contains("one")));
    }

    /// An empty chunk is an end, which each read answers once.
    #[test]
    fn a_source_that_goes_on_is_read_past_its_end() {
        let given = ["a\nb", "", "", "c\n", "", "de"];
        let mut input = Buffer::new("a", &[], Source::Machine(Box::new(chunks(&given))));
        let mut line = || octets(input.line()).map(|l| String::from_utf8(l).unwrap());
        let lines: [_; 6] = std::array::from_fn(|_| line());
        let want = [Some("a"), Some("b"), None, Some("c"), None, Some("de")];
        assert_eq!(lines.each_ref().map(Option::as_deref), want);
        assert!(!input.has_some(), "it has to ask");
    }

    #[test]
    fn the_end_of_standard_input_is_for_good() {
        let mut input = slow(&["a", "", "b"]);
        assert_eq!(octets(input.line()).as_deref(), Some(&b"a"[..]));
        assert!(input.has_some(), "it has its end");
        assert_eq!(octets(input.line()), None);
        assert_eq!(octets(input.chunk(1)), None);
        assert!(input.has_some(), "it has its end still");
    }

    /// What the function of a reader made with `from_fn` is asked for.
    #[test]
    fn a_function_that_said_it_has_no_more_is_not_asked_again() {
        let mut cx = Caller::default();
        let from_fn = Reader::pulled("<fn>", Value::Unit).answer();
        let mut asked = 0;
        let mut read = |cx: &mut Caller| {
            let mut reply = cx.begin("io.Reader.read_all_text", std::slice::from_ref(&from_fn));
            while let Reply::Ask(ask) = reply {
                asked += 1;
                let chunk = (asked % 2 == 1).then(|| Bytes::from(&b"ab"[..]));
                let chunk = settle(Ok(chunk)).unwrap();
                reply = ask.answer(cx, &chunk).unwrap();
            }
            shown(&cx.finish(reply))
        };
        assert_eq!(read(&mut cx), shown(&settle(Ok("ab")).unwrap()));
        assert_eq!(read(&mut cx), shown(&settle(Ok("")).unwrap()));
        assert_eq!(asked, 2);
    }

    /// Reads of a file of `files`, which others write, through a reader of it
    /// and through one that limits another.
    fn reads_of_one_that_grows(cx: &mut Caller, files: Value, path: &str) -> [[String; 4]; 2] {
        let append = |cx: &mut Caller, text: &str| {
            let data = Bytes::from(text.as_bytes()).answer();
            let write = [files.clone(), path.answer(), data, 2i64.answer()];
            cx.must("fs/host.write", &write);
        };
        let open = |cx: &mut Caller| cx.must("fs/host.open", &[files.clone(), path.answer()]);
        [false, true].map(|limited| {
            append(cx, "one\ntwo");
            let mut reader = open(cx);
            if limited {
                reader = cx.call("http/host.limit_body", &[reader, 1000i64.answer()]);
            }
            let reader = [reader];
            let all = shown(&cx.call("io.Reader.read_all_text", &reader));
            let line = shown(&cx.call("io.Reader.read_line", &reader));
            append(cx, "more");
            let grown = shown(&cx.call("io.Reader.read_all_text", &reader));
            append(cx, "!\n");
            let line_of_it = shown(&cx.call("io.Reader.read_line", &reader));
            cx.must("fs/host.remove", &[files.clone(), path.answer()]);
            [all, line, grown, line_of_it]
        })
    }

    #[test]
    fn a_file_that_grew_has_more_to_read() {
        let mut cx = Caller::default();
        let path = std::env::temp_dir().join(format!("nomi-grows-{}", std::process::id()));
        let disk = cx.files().answer();
        let reads = reads_of_one_that_grows(&mut cx, disk, path.to_str().unwrap());
        let text = |text: &str| shown(&settle(Ok(text)).unwrap());
        let line = |line: Option<&str>| shown(&settle(Ok(line)).unwrap());
        let want = [text("one\ntwo"), line(None), text("more"), line(Some("!"))];
        assert_eq!(reads, [want.clone(), want]);
    }

    /// A reader of a sandbox has what the file held when it was opened.
    #[test]
    fn a_file_in_memory_that_grew_has_no_more_to_read() {
        let mut cx = Caller::default();
        let nothing = Value::Map(nomi_rt::Map::default());
        let args = [
            "/work".answer(),
            nothing.clone(),
            Vec::<&str>::new().answer(),
            nothing,
        ];
        let sandbox = cx.call("fs/host.new_sandbox", &args);
        let reads = reads_of_one_that_grows(&mut cx, sandbox, "grows");
        let text = |text: &str| shown(&settle(Ok(text)).unwrap());
        let none = shown(&settle(Ok(None::<&str>)).unwrap());
        let want = [text("one\ntwo"), none.clone(), text(""), none];
        assert_eq!(reads, [want.clone(), want]);
    }
}
