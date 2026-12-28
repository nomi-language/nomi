//! A text that `csv` and `xml` read a piece at a time, as its bytes come
//! (internal/lineinput). The same reader takes one that is there from the
//! start.
//!
//! A [`Pieces`] reads its next piece from what has come of the [`Text`], and
//! when that ends too early says so and is asked again, from where the piece
//! began, with more. So a piece is answered as soon as the bytes that end it
//! have come.

use std::sync::Mutex;

use nomi_rt::{Halt, Opaque, Shared, Value};

use crate::ask::{begin, Operation, Turn};
use crate::io_error::IoError;
use crate::streams::{locked, Much, Reader, Reading};
use crate::{fault, Context, Reply};

const MARK: &[u8] = b"\xef\xbb\xbf";

/// How much is asked of the reader at a time, as Go's bufio does.
const READ: usize = 4096;

/// How much of an unfinished piece is read again for each chunk that comes. A
/// longer one waits until there is a quarter more of it, so that the work
/// grows with its length and not with the square of that.
const LONG: usize = 1 << 20;

#[derive(Default)]
pub(crate) struct Text {
    /// What has come and is still needed.
    pub(crate) octets: Vec<u8>,
    /// Nothing more comes.
    pub(crate) whole: bool,
    /// The byte order mark is dropped, if there was one.
    begun: bool,
    /// How many octets of a piece there have to be before the next look.
    wanted: usize,
}

impl Text {
    pub(crate) fn held(octets: &[u8]) -> Text {
        Text {
            octets: octets.to_vec(),
            whole: true,
            ..Text::default()
        }
    }

    /// Whether the piece at `at` may be read of it.
    fn ready(&mut self, at: usize) -> bool {
        if !self.whole && self.octets.len() - at < self.wanted {
            return false;
        }
        if !self.begun {
            if !self.whole && MARK.starts_with(&self.octets) && self.octets != MARK {
                return false;
            }
            if self.octets.starts_with(MARK) {
                self.octets.drain(..MARK.len());
            }
            self.begun = true;
        }
        true
    }

    /// The piece at `at` ends after what has come.
    fn is_short(&mut self, at: usize) {
        let len = self.octets.len() - at;
        self.wanted = if len < LONG { 0 } else { len + len / 4 };
    }
}

/// Why nothing more is read, and where: a kind of std's, a line and a column.
/// A column counts code points from 1.
#[derive(Clone, Default)]
pub(crate) struct Stop {
    pub(crate) kind: i64,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) message: String,
}

pub(crate) const MALFORMED: i64 = 1;
/// The reader failed.
const FAILED: i64 = 2;

impl Stop {
    pub(crate) fn place(&self) -> Vec<i64> {
        vec![self.kind, self.line as i64, self.column as i64]
    }
}

/// What reads a text.
pub(crate) trait Pieces: Send + 'static {
    /// The name of its handles in std.
    const NAME: &'static str;
    type Piece;

    fn text(&mut self) -> &mut Text;

    /// Where in the text the next piece begins.
    fn at(&self) -> usize;

    /// The next piece, `Ok(None)` when it ends after what has come, or why
    /// there is none.
    fn read(&mut self) -> Result<Result<Option<Self::Piece>, Stop>, Halt>;

    /// Drops the octets that no piece to come needs.
    fn forget(&mut self);

    /// What a program that asked for the piece is told, and for `None` when
    /// there is none.
    fn answer(piece: Option<&Self::Piece>) -> Value;
}

/// What reads a text, and how far it is.
pub(crate) struct Progress<P: Pieces> {
    pub(crate) pieces: P,
    /// The piece read last.
    pub(crate) last: Option<P::Piece>,
    pub(crate) stop: Option<Stop>,
    failure: Option<IoError>,
}

impl<P: Pieces> Progress<P> {
    pub(crate) fn new(pieces: P) -> Progress<P> {
        Progress {
            pieces,
            last: None,
            stop: None,
            failure: None,
        }
    }

    /// Reads the next piece, and answers whether it is known whether there
    /// is one.
    pub(crate) fn step(&mut self) -> Result<bool, Halt> {
        if self.stop.is_some() {
            return Ok(true);
        }
        let at = self.pieces.at();
        if !self.pieces.text().ready(at) {
            return Ok(false);
        }
        match self.pieces.read()? {
            Ok(None) => {
                self.pieces.text().is_short(at);
                return Ok(false);
            }
            Ok(piece) => {
                self.last = piece;
                self.pieces.text().wanted = 0;
            }
            Err(stop) => self.stop = Some(stop),
        }
        Ok(true)
    }

    fn give(&mut self, chunk: Option<Vec<u8>>) {
        match chunk {
            Some(chunk) => {
                self.pieces.forget();
                self.pieces.text().octets.extend(chunk);
            }
            None => self.pieces.text().whole = true,
        }
    }

    fn fail(&mut self, error: IoError) {
        self.failure = Some(error);
        self.stop = Some(Stop {
            kind: FAILED,
            ..Stop::default()
        });
    }

    fn answer(&self) -> Value {
        P::answer(self.last.as_ref().filter(|_| self.stop.is_none()))
    }
}

/// std's handle of what reads a `Reader`.
pub(crate) struct Incoming<P: Pieces> {
    from: Shared<Reader>,
    progress: Mutex<Progress<P>>,
}

impl<P: Pieces> Opaque for Incoming<P>
where
    P::Piece: Send,
{
    fn type_name(&self) -> &str {
        P::NAME
    }
}

impl<P: Pieces> Incoming<P>
where
    P::Piece: Send,
{
    pub(crate) fn new(from: Shared<Reader>, progress: Progress<P>) -> Shared<Incoming<P>> {
        let progress = Mutex::new(progress);
        Shared::new(Incoming { from, progress })
    }

    pub(crate) fn with<T>(&self, read: impl FnOnce(&Progress<P>) -> T) -> T {
        read(&locked(&self.progress))
    }

    pub(crate) fn stop(&self) -> Stop {
        self.with(|progress| progress.stop.clone().unwrap_or_default())
    }

    /// The reader's error, for a function of `module`.
    pub(crate) fn failure(&self, module: &str) -> Result<Reply, Halt> {
        let failure = self.with(|progress| progress.failure.clone());
        let missing = || fault(format!("{module}: the reader did not fail"));
        failure.ok_or_else(missing)?.value().map(Reply::Value)
    }
}

/// Reads the next piece of what comes.
pub(crate) fn next<P: Pieces>(cx: &mut dyn Context, of: Shared<Incoming<P>>) -> Result<Reply, Halt>
where
    P::Piece: Send,
{
    let reading = None;
    begin(cx, Next { of, reading })
}

struct Next<P: Pieces> {
    of: Shared<Incoming<P>>,
    reading: Option<Reading>,
}

impl<P: Pieces> Operation for Next<P>
where
    P::Piece: Send,
{
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        loop {
            if let Some(reading) = &mut self.reading {
                let read = match reading.next(cx, Much::UpTo(READ), answer.take())? {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    Turn::Done(read) => read,
                };
                self.reading = None;
                let mut progress = locked(&self.of.progress);
                match read {
                    Ok(chunk) => progress.give(chunk),
                    Err(error) => progress.fail(error),
                }
            }
            let mut progress = locked(&self.of.progress);
            if progress.step()? {
                return Ok(Turn::Done(progress.answer()));
            }
            match Reading::start(self.of.from.clone())? {
                Ok(reading) => self.reading = Some(reading),
                Err(error) => progress.fail(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use nomi_num::Int;

    use super::*;
    use crate::streams::Input;
    use crate::testing::{shown, Caller};
    use crate::value::Answer;

    /// Gives out so many bytes at a time.
    struct Trickle(Vec<u8>, usize);

    impl Read for Trickle {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let count = self.1.min(self.0.len());
            into[..count].copy_from_slice(&self.0[..count]);
            self.0.drain(..count);
            Ok(count)
        }
    }

    impl Input for Trickle {}

    /// Every piece a module's functions read of the text, then why they
    /// stopped, as `decode` answers them.
    fn read(module: &str, options: &[Value], text: &str, at_once: usize) -> (Vec<String>, String) {
        let mut caller = Caller::default();
        let input = Trickle(text.as_bytes().to_vec(), at_once);
        let mut args = vec![Reader::over("<text>", Box::new(input)).answer()];
        args.extend(options.iter().cloned());
        let mut call = |name: &str, args: &[Value]| caller.call(&format!("{module}.{name}"), args);
        let handle = [call("open", &args)];
        let mut pieces = Vec::new();
        loop {
            let piece = call("next", &handle);
            let stopped = call("stopped", &handle);
            let ended = match &piece {
                Value::List(fields) => fields.is_empty(),
                kind => matches!(kind, Value::Int(kind) if *kind == Int::ZERO),
            };
            if ended {
                let message = call("message", &handle);
                return (pieces, format!("{} {}", shown(&stopped), shown(&message)));
            }
            pieces.push(match module {
                "xml/host" => shown(&call("current", &handle)),
                _ => format!("{} {:?}", shown(&piece), call("line", &handle)),
            });
        }
    }

    fn agree(module: &str, options: &[Value], text: &str, pieces: usize) {
        let whole = read(module, options, text, text.len().max(1));
        assert_eq!(whole.0.len(), pieces, "{text}: {whole:?}");
        for at_once in [1, 2, 3, 7] {
            assert_eq!(read(module, options, text, at_once), whole, "{text}");
        }
    }

    #[test]
    fn records_are_the_same_however_their_bytes_come() {
        let options = [
            ','.answer(),
            Some('#').answer(),
            false.answer(),
            false.answer(),
            0i64.answer(),
        ];
        let csv = |text, pieces| agree("csv/host", &options, text, pieces);
        csv("\u{feff}a,b\r\n\n#c\n\"d\n\"\"\",e\nf,g", 3);
        csv("a,b\nc\n", 1);
        csv("a\n\"é\nb\"c\n", 1);
        csv("a\n\"b", 1);
        csv("", 0);
    }

    #[test]
    fn tokens_are_the_same_however_their_bytes_come() {
        let options = [true.answer()];
        let xml = |text, pieces| agree("xml/host", &options, text, pieces);
        xml(
            "\u{feff}<?xml version='1.0'?>\n<!DOCTYPE a>\n<a b='1'>x&amp;\n<c/><!-- d --></a>\n",
            7,
        );
        xml("<a>\n<b>é</c>", 4);
        xml("<a>\n\n é <b", 2);
        xml("<a>", 1);
    }
}
