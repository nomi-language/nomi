//! std::io's `Reader` and `Writer`: the standard streams, and streams over
//! data the program holds or makes as it is read (rt/streams.go, rt/input.go,
//! rt/pullreader.go).
//!
//! A read takes the reader's [`Buffer`] while it goes on and puts it back at
//! its end. A read that needs bytes the program makes stops there and answers
//! [`Reply::Pull`]. Whoever called it gets the next chunk and goes on with
//! [`Pull::answer`], so no read runs Nomi code itself.
//!
//! Text here is UTF-8, so what a program writes to a standard stream has to
//! be, and octets that are not are refused as unsupported.

use std::io::Read;
use std::sync::{Mutex, MutexGuard, PoisonError};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::value::{Answer, Enum, Outcome, Tried};
use crate::{argument, fault, Acting, Context, Reply};

/// How much is read ahead of a program that takes less, and how much one step
/// of a copy moves.
const CHUNK: usize = 64 << 10;

/// The most that one read answers (`readChunk` in rt/filehandle.go).
const MOST: usize = 1 << 20;

const ERROR: Enum = Enum {
    name: "io.Error",
    variants: &[
        ("NotFound", &["path"]),
        ("AlreadyExists", &["path"]),
        ("PermissionDenied", &["path"]),
        ("NotADirectory", &["path"]),
        ("IsADirectory", &["path"]),
        ("DirectoryNotEmpty", &["path"]),
        ("InvalidPath", &["path", "reason"]),
        ("InvalidText", &["path", "offset"]),
        ("Corrupt", &["path", "reason"]),
        ("Truncated", &["path"]),
        ("NoSpace", &["path"]),
        ("ReadOnly", &["path"]),
        ("TooManyOpen", &[]),
        ("Closed", &[]),
        ("BrokenPipe", &[]),
        ("Reset", &["path"]),
        ("TimedOut", &[]),
        ("Unsupported", &["operation", "target"]),
        ("Other", &["operation", "path", "code"]),
    ],
};

fn closed() -> Value {
    ERROR.make("Closed", Vec::new())
}

/// The octets as text, or `InvalidText` with where the first that is not
/// UTF-8 stands.
fn text(name: &str, octets: Vec<u8>) -> Result<String, Value> {
    String::from_utf8(octets).map_err(|error| {
        let offset = error.utf8_error().valid_up_to();
        ERROR.make("InvalidText", vec![name.answer(), offset.answer()])
    })
}

/// Where the bytes a [`Buffer`] does not hold come from.
enum Source {
    /// It holds them all.
    Held,
    Machine(Box<dyn Read + Send>),
    /// A function that answers the next chunk, or an engine's own handle.
    Program(Value),
}

/// Bytes that were read ahead of what a program has taken, and where the rest
/// come from.
pub struct Buffer {
    name: &'static str,
    source: Source,
    octets: Vec<u8>,
    /// Where those not taken yet start.
    at: usize,
    /// How many of them are read ahead. The others wait to be, so that a read
    /// answers as much as it does of a chunk no longer than [`CHUNK`].
    ahead: usize,
    /// The start of a line longer than that.
    line: Vec<u8>,
    ended: bool,
}

/// What a buffer has for a read.
pub enum Got {
    Octets(Vec<u8>),
    End,
    /// The program's source is to give a chunk first.
    Ask,
}

enum Filled {
    More,
    End,
    Ask,
}

impl Buffer {
    fn new(name: &'static str, octets: &[u8], source: Source) -> Buffer {
        Buffer {
            name,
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
        Buffer::new("<stdin>", &[], Source::Machine(input))
    }

    /// Standard input that is this text.
    pub fn standard_text(text: &str) -> Buffer {
        Buffer::new("<stdin>", text.as_bytes(), Source::Held)
    }

    fn take(&mut self, count: usize) -> Vec<u8> {
        let taken = self.octets[self.at..self.at + count].to_vec();
        self.at += count;
        self.ahead = self.ahead.saturating_sub(count);
        taken
    }

    /// Reads further ahead.
    fn fill(&mut self) -> Result<Filled, Halt> {
        let waiting = self.octets.len() - self.at - self.ahead;
        if waiting > 0 {
            self.ahead += waiting.min(CHUNK.saturating_sub(self.ahead));
            return Ok(Filled::More);
        }
        if self.ended {
            return Ok(Filled::End);
        }
        match &mut self.source {
            Source::Held => Ok(Filled::End),
            Source::Program(_) => Ok(Filled::Ask),
            Source::Machine(input) => {
                let mut chunk = vec![0; CHUNK];
                let read = loop {
                    match input.read(&mut chunk) {
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        read => break read,
                    }
                };
                // The io.Error for it needs the names of the machine's codes.
                let failed = |e| Halt::unsupported(format!("a failed read of {}: {e}", self.name));
                let count = read.map_err(failed)?;
                self.give((count > 0).then_some(&chunk[..count]));
                self.fill()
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

    /// Up to `max` bytes: what is read ahead, or one read's worth.
    pub fn chunk(&mut self, max: usize) -> Result<Got, Halt> {
        while self.ahead == 0 {
            match self.fill()? {
                // Nothing is read ahead of a read that takes as much.
                Filled::More if max >= CHUNK => self.ahead = self.octets.len() - self.at,
                Filled::More => {}
                Filled::End => return Ok(Got::End),
                Filled::Ask => return Ok(Got::Ask),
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
                || match self.fill()? {
                    Filled::More => false,
                    Filled::Ask => return Ok(Got::Ask),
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
    /// A read has the buffer.
    Reading,
    No,
}

impl Opaque for Reader {
    fn type_name(&self) -> &str {
        "io.Reader"
    }
}

fn locked<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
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

    /// A reader whose bytes come from the program: from a function that
    /// answers the next chunk, or from an engine's own handle. A read of it
    /// answers [`Reply::Pull`] when it needs one.
    pub fn pulled(name: &'static str, source: Value) -> Shared<Reader> {
        Reader::of(Buffer::new(name, &[], Source::Program(source)))
    }
}

/// What a read is of.
enum Asks {
    Line,
    Chunk(usize),
    All(Vec<u8>),
    Text(Vec<u8>),
    Copy(Shared<Writer>, usize),
    /// It ends the reader.
    Close,
}

/// A read that waits for a chunk its reader's program makes.
pub struct Pull {
    reader: Shared<Reader>,
    /// `None` when the reader is standard input.
    buffer: Option<Buffer>,
    asks: Asks,
}

impl Drop for Pull {
    fn drop(&mut self) {
        if let (Some(state), Some(mut buffer)) = (&self.reader.0, self.buffer.take()) {
            // A line that a fault cut short is not read again.
            buffer.line.clear();
            *locked(state) = match self.asks {
                Asks::Close => Open::No,
                _ => Open::Yes(buffer),
            };
        }
    }
}

impl Pull {
    fn start(cx: &mut dyn Context, reader: Shared<Reader>, asks: Asks) -> Result<Reply, Halt> {
        let buffer = match &reader.0 {
            None => None,
            Some(state) => {
                let mut state = locked(state);
                match std::mem::replace(&mut *state, Open::Reading) {
                    Open::Yes(buffer) => Some(buffer),
                    Open::Reading => {
                        return Err(Halt::unsupported("a read of a stream in the middle of one"))
                    }
                    Open::No => {
                        *state = Open::No;
                        return error(closed());
                    }
                }
            }
        };
        let read = Pull {
            reader,
            buffer,
            asks,
        };
        read.go(cx)
    }

    /// What the next chunk comes from: a function of no arguments that
    /// answers a `Result<Option<Bytes>, io.Error>`, or the handle the reader
    /// was made with.
    pub fn source(&self) -> &Value {
        match self.buffer.as_ref().map(|b| &b.source) {
            Some(Source::Program(source)) => source,
            _ => &Value::Unit,
        }
    }

    /// The reader is closed, so nothing asks its source for more.
    pub fn closes(&self) -> bool {
        matches!(self.asks, Asks::Close)
    }

    /// Goes on with what the source answered, in the function's terms. A
    /// chunk may be a String.
    pub fn answer(mut self, cx: &mut dyn Context, answer: &Value) -> Result<Reply, Halt> {
        let wrong = || Halt::malformed(format!("a reader's source answered {answer:?}"));
        let result = answer.as_variant().ok_or_else(wrong)?;
        let payload = result.payload().ok_or_else(wrong)?;
        let buffer = self.buffer.as_mut().ok_or_else(wrong)?;
        if result.variant_of(nomi_rt::RESULT) == Some("Err") {
            buffer.line.clear();
            buffer.take(buffer.ahead);
            return error(payload.clone());
        }
        match payload.as_variant().ok_or_else(wrong)?.payload() {
            None => buffer.give(None),
            Some(Value::Bytes(chunk)) => buffer.give(Some(chunk)),
            Some(Value::String(chunk)) => buffer.give(Some(chunk.as_bytes())),
            Some(_) => return Err(wrong()),
        }
        self.go(cx)
    }

    fn chunk(&mut self, cx: &mut dyn Context, max: usize) -> Result<Got, Halt> {
        match &mut self.buffer {
            Some(buffer) => buffer.chunk(max),
            None => cx.read_chunk(max),
        }
    }

    fn go(mut self, cx: &mut dyn Context) -> Result<Reply, Halt> {
        let name = self.buffer.as_ref().map_or("<stdin>", |b| b.name);
        loop {
            let max = match &self.asks {
                Asks::Chunk(max) => *max,
                _ => CHUNK,
            };
            let got = match (&self.asks, &mut self.buffer) {
                // A function has nothing to end.
                (Asks::Close, Some(buffer)) => match &buffer.source {
                    Source::Program(Value::Handle(_)) if !buffer.ended => Got::Ask,
                    _ => Got::End,
                },
                (Asks::Close, None) => Got::End,
                (Asks::Line, Some(buffer)) => buffer.line()?,
                (Asks::Line, None) => cx.read_line()?,
                _ => self.chunk(cx, max)?,
            };
            let got = match got {
                Got::Ask => return Ok(Reply::Pull(self)),
                Got::Octets(octets) => Some(octets),
                Got::End => None,
            };
            let answer: Result<Value, Value> = match (&mut self.asks, got) {
                (Asks::Line, line) => {
                    let line = line.map(|line| text(name, line)).transpose();
                    line.map(Answer::answer)
                }
                (Asks::Chunk(_), chunk) => Ok(chunk.map(|c| Bytes::from(&c[..])).answer()),
                (Asks::All(all) | Asks::Text(all), Some(octets)) => {
                    all.extend(octets);
                    continue;
                }
                (Asks::All(all), None) => Ok(Bytes::from(&all[..]).answer()),
                (Asks::Text(all), None) => text(name, std::mem::take(all)).map(Answer::answer),
                (Asks::Copy(to, total), Some(octets)) => match to.write(cx, &octets)?.0 {
                    Ok(_) => {
                        *total += octets.len();
                        continue;
                    }
                    Err(error) => Err(error),
                },
                (Asks::Copy(_, total), None) => Ok(total.answer()),
                (Asks::Close, _) => Ok(Value::Unit),
            };
            return Ok(Reply::Value(Tried(answer).answer()));
        }
    }
}

fn error(error: Value) -> Result<Reply, Halt> {
    Ok(Reply::Value(Tried::<Value, Value>(Err(error)).answer()))
}

/// The functions that read or write a stream.
pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "io.read_line" => |cx, _| Pull::start(cx, Reader::standard(), Asks::Line),
        "io.Reader.read_line" => |cx, a| Pull::start(cx, argument(a, 0)?, Asks::Line),
        "io.read_up_to" => |cx, a| {
            let max: &Int = argument(a, 1)?;
            let bound = usize::try_from(max.saturated()).unwrap_or(0).min(MOST);
            if bound == 0 {
                let what = format!("Reader.read: max is {max}; it must be at least 1");
                return Err(fault(what));
            }
            Pull::start(cx, argument(a, 0)?, Asks::Chunk(bound))
        },
        "io.Reader.read_all" => |cx, a| Pull::start(cx, argument(a, 0)?, Asks::All(Vec::new())),
        "io.Reader.read_all_text" => {
            |cx, a| Pull::start(cx, argument(a, 0)?, Asks::Text(Vec::new()))
        }
        "io.Reader.copy_to" => {
            |cx, a| Pull::start(cx, argument(a, 0)?, Asks::Copy(argument(a, 1)?, 0))
        }
        "io.Reader.close" => |cx, a| Pull::start(cx, argument(a, 0)?, Asks::Close),
        "io.Writer.write" => |cx, a| wrote(cx, argument(a, 0)?, argument(a, 1)?),
        "io.Writer.write_text" => |cx, a| {
            let text: &str = argument(a, 1)?;
            wrote(cx, argument(a, 0)?, text.as_bytes())
        },
        _ => return None,
    })
}

fn wrote(cx: &mut dyn Context, to: Shared<Writer>, octets: &[u8]) -> Result<Reply, Halt> {
    to.write(cx, octets)?.outcome().map(Reply::Value)
}

/// A stream a program writes to that is its own from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standard {
    Output,
    Error,
}

/// std's `Writer`.
pub(crate) enum Writer {
    Standard(Standard),
    /// `Writer.collect`'s.
    Memory(Mutex<Memory>),
}

#[derive(Default)]
pub(crate) struct Memory {
    octets: Vec<u8>,
    closed: bool,
}

impl Opaque for Writer {
    fn type_name(&self) -> &str {
        "io.Writer"
    }
}

type Done = Tried<Value, Value>;

impl Writer {
    pub(crate) fn standard(stream: Standard) -> Shared<Writer> {
        Shared::new(Writer::Standard(stream))
    }

    pub(crate) fn memory() -> Shared<Writer> {
        Shared::new(Writer::Memory(Mutex::default()))
    }

    /// Goes to what it collects, unless it is closed.
    fn open(&self, then: impl FnOnce(&mut Memory)) -> Done {
        if let Writer::Memory(memory) = self {
            let mut memory = locked(memory);
            if memory.closed {
                return Tried(Err(closed()));
            }
            then(&mut memory);
        }
        Tried(Ok(Value::Unit))
    }

    pub(crate) fn write(&self, cx: &mut dyn Context, octets: &[u8]) -> Result<Done, Halt> {
        if let Writer::Standard(stream) = self {
            let text = std::str::from_utf8(octets);
            let refused = |_| Halt::unsupported("output that is not UTF-8");
            cx.write(*stream, text.map_err(refused)?);
        }
        Ok(self.open(|memory| memory.octets.extend_from_slice(octets)))
    }

    /// Nothing here is buffered.
    pub(crate) fn flush(&self) -> Done {
        self.open(|_| {})
    }

    pub(crate) fn close(&self) -> Done {
        self.open(|memory| memory.closed = true)
    }

    /// `Writer.discard`.
    pub(crate) fn discard(&self) -> Value {
        self.close();
        Value::Unit
    }

    /// `io.collected`.
    pub(crate) fn collected(&self) -> Bytes {
        match self {
            Writer::Memory(memory) => Bytes::from(&locked(memory).octets[..]),
            Writer::Standard(_) => Bytes::from(&[][..]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn slow(chunks: &[&str]) -> Buffer {
        let chunks = chunks.iter().map(|c| c.as_bytes().to_vec());
        Buffer::standard_input(Box::new(Slow(chunks.collect())))
    }

    fn octets(got: Result<Got, Halt>) -> Option<Vec<u8>> {
        match got {
            Ok(Got::Octets(octets)) => Some(octets),
            Ok(Got::End) => None,
            Ok(Got::Ask) | Err(_) => panic!("no octets and no end"),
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
}
