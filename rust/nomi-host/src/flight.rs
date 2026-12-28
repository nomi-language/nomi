//! One request of `http/host`'s client on its way over a connection, and the
//! response that comes back (Go's `persistConn` in net/http/transport.go).
//!
//! Both go on at once, since a server may answer a request it has not read
//! all of. Whoever waits for the response, or reads its body, sends what is
//! left of the request too. Nothing here waits by itself.

use std::io::{Error, ErrorKind};
use std::time::Instant;

use nomi_crypto::compress::{self, Failure, Format, Step};
use nomi_rt::{Halt, Shared, Value};

use crate::ask::{later, Turn, Wants};
use crate::connection::{Line, Put};
use crate::http1::{chunk, flat, read_response, says, wrong_length, Decoder, Response, ANY};
use crate::inbox::{Body, Inbox};
use crate::io_error::IoError;
use crate::streams::{Chunks, CHUNK};
use crate::trace::Trace;
use crate::Context;

/// What a connection that fails is called.
const BROKEN: &str = "net/http: HTTP/1.x transport connection broken: ";

/// What is left of a request to send.
pub(crate) enum Rest {
    Nothing,
    Octets(Vec<u8>),
    /// A body whose reader has failed.
    Broken(IoError),
    /// What a reader gives, in chunks or as it is.
    Stream(Chunks, Shape),
}

pub(crate) enum Shape {
    /// The last chunk, with the headers after it.
    Chunks(Vec<u8>),
    /// So many octets, and how many came.
    Exactly(i64, usize),
}

/// Why there is no response.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Lost {
    /// The connection had ended before the server answered anything. Another
    /// one may do.
    Early(String),
    Failed(String),
    Halted(Halt),
}

pub(crate) struct Flight {
    pub(crate) line: Shared<Line>,
    put: Option<Put>,
    pub(crate) rest: Rest,
    /// Until when the body waits for the server to ask for it.
    waits: Option<Instant>,
    /// Whether what `rest` waits for is the program's to answer.
    asks: bool,
    failed: Option<String>,
    /// When all of it was sent.
    pub(crate) sent_at: Option<Instant>,
    inbox: Inbox,
    /// The most that the head of the response takes, and what is left of that.
    room: usize,
    most: usize,
    closes: bool,
    trace: Trace,
    /// Whether the server may yet ask for the body, and whether none of its
    /// answer has come, which a tracer is told of.
    is_asked: bool,
    is_silent: bool,
}

/// What an operation on the connection is called when it fails.
pub(crate) fn failure(line: &Line, way: &str, error: &Error) -> String {
    match error.raw_os_error() {
        Some(_) => line.says(way, error),
        None => says(error),
    }
}

impl Flight {
    /// Sends `head` and then `rest`, once the server asks for it when that is
    /// waited for. `closes` is whether the request ends the connection.
    pub(crate) fn new(
        line: Shared<Line>,
        head: Vec<u8>,
        rest: Rest,
        waits: Option<Instant>,
        most: usize,
        closes: bool,
        trace: Trace,
    ) -> Flight {
        Flight {
            put: Some(Put::new(&line, head)),
            line,
            rest,
            waits,
            asks: false,
            failed: None,
            sent_at: None,
            inbox: Inbox::default(),
            room: most,
            most,
            closes,
            trace,
            is_asked: waits.is_some(),
            is_silent: true,
        }
    }

    /// Sends no more of the request. `breaks` is whether the connection is
    /// what broke.
    fn fails(&mut self, why: String, breaks: bool) {
        self.trace.event(&["WroteRequest", &why]);
        self.failed = Some(match breaks {
            true => format!("{BROKEN}{why}"),
            false => why,
        });
    }

    /// Sends as much as goes. Answers what the program has to do first, when
    /// it makes the body. `answer` is what the caller waited for.
    pub(crate) fn send(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Option<Wants>, Halt> {
        // Only the body waits for more than time.
        let mut answer = answer.filter(|_| std::mem::take(&mut self.asks));
        while self.failed.is_none() && self.sent_at.is_none() {
            if let Some(put) = &mut self.put {
                match put.go() {
                    None => return Ok(None),
                    Some(Ok(())) => self.put = None,
                    Some(Err(error)) => {
                        let why = failure(&self.line, "write", &error);
                        self.fails(why, true);
                    }
                }
                continue;
            }
            if self.waits.is_some_and(|until| Instant::now() < until) {
                return Ok(None);
            }
            self.waits = None;
            let octets = match std::mem::replace(&mut self.rest, Rest::Nothing) {
                Rest::Nothing => {
                    self.trace.event(&["WroteRequest", ""]);
                    self.sent_at = Some(Instant::now());
                    return Ok(None);
                }
                Rest::Broken(error) => {
                    self.fails(error.says()?, false);
                    break;
                }
                Rest::Octets(octets) => octets,
                Rest::Stream(mut from, shape) => match from.next(cx, CHUNK, answer.take())? {
                    Turn::Wait(wants) => {
                        self.rest = Rest::Stream(from, shape);
                        if let Wants::Time(_) = wants {
                            return Ok(None);
                        }
                        self.asks = true;
                        return Ok(Some(wants));
                    }
                    Turn::Done(Err(error)) => {
                        self.fails(error.says()?, false);
                        break;
                    }
                    Turn::Done(Ok(Some(mut octets))) => match shape {
                        Shape::Chunks(last) => {
                            self.rest = Rest::Stream(from, Shape::Chunks(last));
                            chunk(&octets)
                        }
                        Shape::Exactly(length, came) => {
                            let whole = came + octets.len();
                            let fits = usize::try_from(length).unwrap_or(usize::MAX);
                            octets.truncate(fits.saturating_sub(came));
                            self.rest = Rest::Stream(from, Shape::Exactly(length, whole));
                            octets
                        }
                    },
                    Turn::Done(Ok(None)) => match shape {
                        Shape::Chunks(last) => last,
                        Shape::Exactly(length, came) if length != came as i64 => {
                            self.fails(wrong_length(length, came), true);
                            break;
                        }
                        Shape::Exactly(..) => continue,
                    },
                },
            };
            self.put = Some(Put::new(&self.line, octets));
        }
        Ok(None)
    }

    /// The response's head, once it has come.
    pub(crate) fn head(&mut self, method: &str) -> Result<Option<Response>, Lost> {
        let more = self.inbox.fill(&self.line);
        let broke = match more {
            Ok(true) => None,
            Ok(false) => return self.unanswered(),
            Err(error) => Some(failure(&self.line, "read", &error)),
        };
        if self.is_silent && !self.inbox.held.is_empty() {
            self.is_silent = false;
            self.trace.event(&["FirstResponseByte"]);
        }
        loop {
            let held = &self.inbox.held;
            if held.is_empty() && self.inbox.ended {
                // Go says no more of it than that.
                return Err(Lost::Early(broke.unwrap_or_else(|| "EOF".to_owned())));
            }
            let within = &held[..held.len().min(self.most)];
            // Go looks no further than that.
            let ended = self.inbox.ended && within.len() == held.len();
            let (response, count) = match read_response(within, ended, method) {
                Ok(Some(found)) => found,
                Ok(None) if within.len() == self.most => {
                    let most = self.most;
                    let why = format!("server response headers exceeded {most} bytes; aborted");
                    return Err(Lost::Failed(format!("{BROKEN}net/http: {why}")));
                }
                Ok(None) => break,
                Err(bad) => {
                    let why = broke.unwrap_or_else(|| bad.text());
                    return Err(Lost::Failed(format!("{BROKEN}{why}")));
                }
            };
            self.inbox.held.drain(..count);
            self.most -= count;
            if response.status == 101 || !(100..200).contains(&response.status) {
                if self.waits.is_some() {
                    self.closes |= response.head.closes;
                    match self.closes {
                        // The body has nowhere to go.
                        true => self.fails(String::new(), false),
                        false => self.waits = None,
                    }
                }
                return Ok(Some(response));
            }
            if response.status == 100 {
                self.waits = None;
                if std::mem::take(&mut self.is_asked) {
                    self.trace.event(&["Continue"]);
                }
            }
            if self.trace.is_on() {
                // Go counts anew when a tracer is told.
                self.most = self.room;
                let headers = flat(&response.head.headers).map_err(Lost::Halted)?;
                let mut event = vec!["Informational".to_owned(), response.status.to_string()];
                event.extend(headers);
                self.trace.with(|| vec![event]);
            }
        }
        self.unanswered()
    }

    /// No response has come. None will, of a request that could not be sent.
    fn unanswered(&self) -> Result<Option<Response>, Lost> {
        match &self.failed {
            Some(why) => Err(Lost::Failed(why.clone())),
            None => Ok(None),
        }
    }

    /// The response's body, which is compressed when it is `zipped`, and what
    /// is left of the request.
    pub(crate) fn arrive(mut self, response: &Response, zipped: bool) -> Arriving {
        let inbox = std::mem::take(&mut self.inbox);
        let framing = Decoder::new(response.head.body, ANY);
        self.closes |= response.head.closes || response.status < 200;
        Arriving {
            body: Body::new(&self.line, inbox, framing, None),
            flight: self,
            zipped: zipped.then(|| compress::Decoder::new(Format::Gzip, None)),
            starts: true,
            lost: None,
        }
    }
}

/// The body of a response as it comes.
pub(crate) struct Arriving {
    flight: Flight,
    pub(crate) body: Body,
    /// What decompresses it.
    zipped: Option<compress::Decoder>,
    /// Whether none of it has come yet.
    starts: bool,
    /// How it failed, for what decompresses it to say each time.
    lost: Option<Error>,
}

/// The same error.
fn again(error: &Error) -> Error {
    match error.raw_os_error() {
        Some(code) => Error::from_raw_os_error(code),
        None => Error::new(error.kind(), error.to_string()),
    }
}

impl Arriving {
    /// Its next octets, or none at the end.
    pub(crate) fn next(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<std::io::Result<Vec<u8>>>, Halt> {
        loop {
            let Some(zipped) = &mut self.zipped else {
                return self.came(cx, answer);
            };
            let done = match zipped.step() {
                Step::Need => match self.came(cx, answer.take())? {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    // Go takes nothing at all for a whole body.
                    Turn::Done(Ok(octets)) if octets.is_empty() && self.starts => Ok(octets),
                    Turn::Done(came) => {
                        self.starts = false;
                        let Some(zipped) = &mut self.zipped else {
                            continue;
                        };
                        match came {
                            Ok(octets) if octets.is_empty() => zipped.end(),
                            Ok(octets) => zipped.feed(&octets),
                            Err(error) => {
                                self.lost = Some(error);
                                zipped.source_failed();
                            }
                        }
                        continue;
                    }
                },
                Step::Piece(octets) if octets.is_empty() => continue,
                Step::Piece(octets) => Ok(octets),
                Step::End => Ok(Vec::new()),
                Step::Failed(Failure::Truncated) => Err(ErrorKind::UnexpectedEof.into()),
                Step::Failed(_) => Err(Error::other(zipped.says().unwrap_or_default())),
                Step::SourceFailed => Err(match &self.lost {
                    Some(error) => again(error),
                    None => ErrorKind::UnexpectedEof.into(),
                }),
            };
            return Ok(Turn::Done(done));
        }
    }

    /// The next octets that the server sent of it, or none at the end.
    fn came(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<std::io::Result<Vec<u8>>>, Halt> {
        let wants = self.flight.send(cx, answer)?;
        Ok(match self.body.next(CHUNK) {
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                Turn::Wait(wants.unwrap_or_else(later))
            }
            // The program's body is asked for again with the next octets.
            got => {
                self.flight.asks = false;
                Turn::Done(got)
            }
        })
    }

    /// Whether all of the request and all of the response are through.
    pub(crate) fn is_over(&self) -> bool {
        self.flight.sent_at.is_some() && self.body.is_read()
    }

    /// The connection, when it may carry another request.
    pub(crate) fn home(mut self) -> Option<Shared<Line>> {
        let is_whole = self.is_over() && !self.flight.closes;
        (is_whole && self.body.rest().held.is_empty()).then_some(self.flight.line)
    }

    pub(crate) fn says(&self, error: &Error) -> String {
        failure(&self.flight.line, "read", error)
    }
}
