//! HTTP/1.1 as octets: a message's head read and written, and a body read out
//! of its framing (Go's `net/http`: request.go, response.go, transfer.go and
//! internal/chunked.go).
//!
//! Nothing here waits. What reads is given the octets that have come and
//! whether there are no more, and answers that it needs more when it does.

use std::io::{Error, ErrorKind};
use std::sync::OnceLock;

use nomi_rt::Halt;
use nomi_text::quote::quote;

use crate::http::{canonical_key, headers, headers_wire, is_token, status_text, version, Headers};
use crate::mime::{in_value, read_block, take_line, values, BadBlock, Block, Room};
use crate::url::Url;

/// The longest line of a chunk, and the longest trailer.
const LONGEST: usize = 4096;

/// What Go says of a chunk whose line is longer.
const LINE_TOO_LONG: &str = "header line too long";

/// No limit on what a head counts.
pub(crate) const ANY: i64 = i64::MAX;

/// Why a message is not read.
#[derive(Debug)]
pub(crate) enum Bad {
    /// The octets end before the first of them, or within the head.
    Ended(&'static str),
    TooLarge(&'static str),
    /// Its transfer encoding is not one there is.
    Encoding(String),
    Malformed(String),
}

impl Bad {
    fn of(what: &str, value: &[u8]) -> Bad {
        Bad::Malformed(format!("{what} {}", quote(value)))
    }

    pub(crate) fn text(self) -> String {
        match self {
            Bad::Ended(text) | Bad::TooLarge(text) => text.to_owned(),
            Bad::Encoding(text) | Bad::Malformed(text) => text,
        }
    }
}

const ENDED: Bad = Bad::Ended("unexpected EOF");

/// How the end of a body is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Framing {
    None,
    Exactly(u64),
    Chunked,
    UntilEnd,
}

/// What a request's and a response's heads have in common.
pub(crate) struct Head {
    pub(crate) version: (i64, i64),
    /// Without those that say how the body comes.
    pub(crate) headers: Block,
    /// How long the message says the body is, or -1.
    pub(crate) length: i64,
    pub(crate) chunked: bool,
    /// Whether the connection ends with the message.
    pub(crate) closes: bool,
    pub(crate) body: Framing,
}

pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) target: Vec<u8>,
    pub(crate) host: Vec<u8>,
    /// Those of its Host headers, one at most.
    pub(crate) hosts: Vec<Vec<u8>>,
    pub(crate) head: Head,
}

pub(crate) struct Response {
    pub(crate) status: i64,
    /// The status as the server said it, its reason too.
    pub(crate) said: Vec<u8>,
    pub(crate) head: Head,
}

/// The lines that are whole, and all there is once there is no more.
fn lines(held: &[u8], ended: bool) -> &[u8] {
    let end = held
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |at| at + 1);
    &held[..if ended { held.len() } else { end }]
}

/// The version a message says it is of.
fn read_version(said: &[u8]) -> Result<(i64, i64), Bad> {
    let read = std::str::from_utf8(said).ok().map(version);
    match read.as_deref() {
        Some(&[major, minor]) => Ok((major, minor)),
        _ => Err(Bad::of("malformed HTTP version", said)),
    }
}

/// The headers `rest` starts with, or `None` when there are more to come.
fn read_headers(
    rest: &mut &[u8],
    ended: bool,
    most: i64,
    too_large: &'static str,
) -> Result<Option<Block>, Bad> {
    let room = Room {
        octets: ANY,
        headers: most,
    };
    let mut block = match read_block(rest, room) {
        Ok(block) => block,
        Err(BadBlock::Ended) if ended => return Err(ENDED),
        Err(BadBlock::Ended) => return Ok(None),
        Err(BadBlock::TooLarge) => return Err(Bad::TooLarge(too_large)),
        Err(BadBlock::Malformed(why)) => return Err(Bad::Malformed(why)),
    };
    let pragma = values(&block, "Pragma").next() == Some(b"no-cache");
    if pragma && values(&block, "Cache-Control").next().is_none() {
        block.push(("Cache-Control".to_owned(), b"no-cache".to_vec()));
    }
    Ok(Some(block))
}

/// Reads the head of a request with at most `most` headers, and answers how
/// many octets it takes, or `None` when more have to come.
pub(crate) fn read_request(
    held: &[u8],
    ended: bool,
    most: i64,
) -> Result<Option<(Request, usize)>, Bad> {
    let whole = lines(held, ended);
    let mut rest = whole;
    let line = match take_line(&mut rest) {
        Some(line) => line,
        None if ended => return Err(Bad::Ended("EOF")),
        None => return Ok(None),
    };
    let mut words = line.splitn(3, |&b| b == b' ');
    let (Some(method), Some(target), Some(said)) = (words.next(), words.next(), words.next())
    else {
        return Err(Bad::of("malformed HTTP request", line));
    };
    let named = std::str::from_utf8(method).ok().filter(|m| is_token(m));
    let method = named.ok_or_else(|| Bad::of("invalid method", method))?;
    let version = read_version(said)?;
    // A request for a tunnel names a host and a port alone.
    let is_tunnel = method == "CONNECT" && !target.starts_with(b"/");
    let address = match is_tunnel {
        true => [b"http://", target].concat(),
        false => target.to_vec(),
    };
    let url = Url::parse(&address, true)
        .map_err(|why| Bad::Malformed(format!("parse {}: {why}", quote(&address))))?;
    let Some(headers) = read_headers(&mut rest, ended, most, "http: request too large")? else {
        return Ok(None);
    };
    if values(&headers, "Host").count() > 1 {
        return Err(Bad::Malformed("too many Host headers".to_owned()));
    }
    let named = values(&headers, "Host").next().unwrap_or_default();
    let host = match url.host.is_empty() {
        true => named.to_vec(),
        false => url.host.clone(),
    };
    let mut head = Head::of(version, headers, Of::Request)?;
    // How HTTP/2 starts.
    if method == "PRI" && version == (2, 0) && url.path == b"*" && head.headers.is_empty() {
        head.length = -1;
        head.closes = true;
    }
    let hosts = remove(&mut head.headers, "Host");
    let request = Request {
        method: method.to_owned(),
        target: target.to_vec(),
        host,
        hosts,
        head,
    };
    Ok(Some((request, whole.len() - rest.len())))
}

/// As [`read_request`], for the response to a request of `method`.
pub(crate) fn read_response(
    held: &[u8],
    ended: bool,
    method: &str,
) -> Result<Option<(Response, usize)>, Bad> {
    let whole = lines(held, ended);
    let mut rest = whole;
    let line = match take_line(&mut rest) {
        Some(line) => line,
        None if ended => return Err(ENDED),
        None => return Ok(None),
    };
    let mut words = line.splitn(2, |&b| b == b' ');
    let (Some(protocol), Some(said)) = (words.next(), words.next()) else {
        return Err(Bad::of("malformed HTTP response", line));
    };
    let blanks = said.iter().take_while(|&&b| b == b' ').count();
    let said = &said[blanks..];
    let code = said.split(|&b| b == b' ').next();
    let code = code.unwrap_or_default();
    let number = std::str::from_utf8(code).ok().filter(|c| c.len() == 3);
    let status = number.and_then(|code| code.parse::<i64>().ok());
    let status = status.filter(|&status| status >= 0);
    let status = status.ok_or_else(|| Bad::of("malformed HTTP status code", code))?;
    let version = read_version(protocol)?;
    let Some(headers) = read_headers(&mut rest, ended, ANY, "message too large")? else {
        return Ok(None);
    };
    let head = Head::of(version, headers, Of::Response { status, method })?;
    let said = said.to_vec();
    let response = Response { status, said, head };
    Ok(Some((response, whole.len() - rest.len())))
}

/// What a head is of, which its body goes by.
#[derive(Clone, Copy)]
enum Of<'a> {
    Request,
    Response { status: i64, method: &'a str },
}

/// Whether a response with this status may have a body.
pub(crate) fn has_body(status: i64) -> bool {
    !matches!(status, 100..=199 | 204 | 304)
}

/// Whether one of the values has the token in its list.
pub(crate) fn lists<'a>(mut values: impl Iterator<Item = &'a [u8]>, token: &str) -> bool {
    values.any(|value| {
        let mut items = value.split(|&b| b == b',');
        items.any(|item| trimmed(item).eq_ignore_ascii_case(token.as_bytes()))
    })
}

/// A header's value may hold no other space than these two.
fn trimmed(value: &[u8]) -> &[u8] {
    value.trim_ascii()
}

/// Takes the headers of one name out.
pub(crate) fn remove(headers: &mut Block, name: &str) -> Vec<Vec<u8>> {
    let (out, kept) = std::mem::take(headers)
        .into_iter()
        .partition(|header| header.0 == name);
    *headers = kept;
    let out: Block = out;
    out.into_iter().map(|header| header.1).collect()
}

fn quoted(values: &[Vec<u8>]) -> String {
    let values: Vec<String> = values.iter().map(|value| quote(value)).collect();
    format!("[{}]", values.join(" "))
}

impl Head {
    fn of(version: (i64, i64), mut headers: Block, of: Of) -> Result<Head, Bad> {
        let has = |token| lists(values(&headers, "Connection"), token);
        let mut closes = match version {
            (0, _) => true,
            (1, 0) => has("close") || !has("keep-alive"),
            _ => has("close"),
        };
        if closes && version != (1, 0) && version.0 > 0 && matches!(of, Of::Response { .. }) {
            remove(&mut headers, "Connection");
        }
        let encodings = remove(&mut headers, "Transfer-Encoding");
        let ignored = version < (1, 1) && version != (0, 0);
        let chunked = match &encodings[..] {
            [] => false,
            _ if ignored => false,
            [one] if one.eq_ignore_ascii_case(b"chunked") => true,
            [one] => {
                let why = format!("unsupported transfer encoding: {}", quote(one));
                return Err(Bad::Encoding(why));
            }
            many => {
                let why = format!("too many transfer encodings: {}", quoted(many));
                return Err(Bad::Encoding(why));
            }
        };
        let declared = declared_length(&mut headers)?;
        let empty = match of {
            Of::Request => false,
            Of::Response { status, method } => method == "HEAD" || !has_body(status),
        };
        if !empty && chunked {
            remove(&mut headers, "Content-Length");
        }
        // -1 is a body that says nothing of how long it is.
        let counted = match (of, declared) {
            _ if empty => 0,
            _ if chunked => -1,
            (_, Some(length)) => length,
            (Of::Request, None) => 0,
            (Of::Response { .. }, None) => -1,
        };
        let length = match of {
            Of::Response { method: "HEAD", .. } => declared.unwrap_or(-1),
            _ => counted,
        };
        if chunked {
            check_trailers(&mut headers)?;
        }
        if counted == -1 && !chunked {
            closes = true;
        }
        let body = match u64::try_from(counted) {
            _ if chunked && !empty => Framing::Chunked,
            Ok(0) => Framing::None,
            Ok(length) => Framing::Exactly(length),
            Err(_) if closes => Framing::UntilEnd,
            Err(_) => Framing::None,
        };
        Ok(Head {
            version,
            headers,
            length,
            chunked,
            closes,
            body,
        })
    }
}

/// The length the headers give the body. One given twice stays once.
fn declared_length(headers: &mut Block) -> Result<Option<i64>, Bad> {
    const NAME: &str = "Content-Length";
    if values(headers, NAME).count() > 1 {
        let lengths = remove(headers, NAME);
        let first = trimmed(&lengths[0]).to_vec();
        if lengths.iter().any(|length| trimmed(length) != first) {
            let what = "http: message cannot contain multiple Content-Length headers; got";
            return Err(Bad::Malformed(format!("{what} {}", quoted(&lengths))));
        }
        headers.push((NAME.to_owned(), first));
    }
    let Some(length) = values(headers, NAME).next().map(trimmed) else {
        return Ok(None);
    };
    if length.is_empty() {
        return Err(Bad::of("invalid empty Content-Length", length));
    }
    let digits = length.iter().all(u8::is_ascii_digit);
    let number = std::str::from_utf8(length).ok().filter(|_| digits);
    let number = number.and_then(|digits| digits.parse().ok());
    number
        .map(Some)
        .ok_or_else(|| Bad::of("bad Content-Length", length))
}

/// Takes the names of the headers to come after the body out. None of them may
/// say how the message comes.
fn check_trailers(headers: &mut Block) -> Result<(), Bad> {
    for names in remove(headers, "Trailer") {
        for name in names.split(|&b| b == b',').map(trimmed) {
            let name = canonical_key(&String::from_utf8_lossy(name));
            if is_framing(&name) {
                return Err(Bad::of("bad trailer key", name.as_bytes()));
            }
        }
    }
    Ok(())
}

/// Whether a header says how the message that has it comes.
pub(crate) fn is_framing(name: &str) -> bool {
    matches!(name, "Transfer-Encoding" | "Trailer" | "Content-Length")
}

/// A body on its way out of its framing.
pub(crate) struct Decoder {
    state: State,
    /// How much more than its data a chunked body has said, so that one that
    /// is nearly all framing ends.
    excess: i64,
    /// The headers after it, or `None` when what is read is chunks alone.
    trailers: Option<Block>,
    /// How many of them there may be.
    most: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Exactly(u64),
    UntilEnd,
    /// At the line that says how long the next chunk is.
    Size,
    Chunk(u64),
    /// At the end of the line after a chunk.
    After,
    Trailer,
    Done,
    /// The chunks are wrong, which each read says again.
    Broken(&'static str),
    /// What comes after them was, which ends the body.
    Failed,
}

/// What a decoder has next.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    /// Nothing until more octets come.
    More,
    Octets(Vec<u8>),
    End,
}

fn wrong(why: &str) -> Error {
    Error::other(why.to_owned())
}

/// A record of TLS that cannot be read, and why.
#[derive(Debug)]
pub(crate) struct BadRecord(pub(crate) String);

/// What an `io.Error` says of it.
impl std::fmt::Display for BadRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a TLS record is not valid: {}", self.0)
    }
}

impl std::error::Error for BadRecord {}

/// What Go says of an error of a body.
pub(crate) fn says(error: &Error) -> String {
    let record = error.get_ref().and_then(|inner| inner.downcast_ref());
    if let Some(BadRecord(why)) = record {
        return format!("local error: tls: {why}");
    }
    match error.kind() {
        ErrorKind::UnexpectedEof => "unexpected EOF".to_owned(),
        ErrorKind::InvalidData => LINE_TOO_LONG.to_owned(),
        _ => error.to_string(),
    }
}

impl Decoder {
    pub(crate) fn new(framing: Framing, most: i64) -> Decoder {
        Decoder {
            state: match framing {
                Framing::None => State::Done,
                Framing::Exactly(length) => State::Exactly(length),
                Framing::Chunked => State::Size,
                Framing::UntilEnd => State::UntilEnd,
            },
            excess: 0,
            trailers: Some(Block::new()),
            most,
        }
    }

    /// One of chunks with no trailer after them.
    pub(crate) fn chunks() -> Decoder {
        Decoder {
            trailers: None,
            ..Decoder::new(Framing::Chunked, ANY)
        }
    }

    /// Whether its end was read.
    pub(crate) fn is_done(&self) -> bool {
        self.state == State::Done
    }

    /// How many octets it is from its end, when it is known.
    pub(crate) fn left(&self) -> Option<u64> {
        match self.state {
            State::Exactly(left) => Some(left),
            State::Done => Some(0),
            _ => None,
        }
    }

    /// The headers that came after the body, once it is read.
    pub(crate) fn trailers(&self) -> &[(String, Vec<u8>)] {
        self.trailers.as_deref().unwrap_or_default()
    }

    /// Up to `max` octets of the body, out of those that have come. `ended` is
    /// whether `held` has the last of them.
    pub(crate) fn next(
        &mut self,
        held: &mut Vec<u8>,
        ended: bool,
        max: usize,
    ) -> Result<Piece, Error> {
        loop {
            let short = |held: &Vec<u8>, count| held.len() < count;
            match self.state {
                State::Done => return Ok(Piece::End),
                State::Failed => return Err(ErrorKind::NotConnected.into()),
                State::Broken(LINE_TOO_LONG) => {
                    // The one a program is told apart (`IoError::of`).
                    let why = "a chunk size line is too long";
                    return Err(Error::new(ErrorKind::InvalidData, why));
                }
                State::Broken(why) => return Err(wrong(why)),
                State::Exactly(0) => self.state = State::Done,
                State::UntilEnd if held.is_empty() && ended => self.state = State::Done,
                State::Exactly(_) | State::Chunk(_) if held.is_empty() && ended => {
                    if let State::Exactly(_) = self.state {
                        // Go fails once and then has read it all.
                        self.state = State::Done;
                    }
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                State::Exactly(_) | State::Chunk(_) | State::UntilEnd if held.is_empty() => {
                    return Ok(Piece::More);
                }
                State::Exactly(left) => {
                    let taken = take(held, left, max);
                    self.state = State::Exactly(left - taken.len() as u64);
                    return Ok(Piece::Octets(taken));
                }
                State::UntilEnd => return Ok(Piece::Octets(take(held, u64::MAX, max))),
                State::Chunk(left) => {
                    let taken = take(held, left, max);
                    self.state = match left - taken.len() as u64 {
                        0 => State::After,
                        left => State::Chunk(left),
                    };
                    return Ok(Piece::Octets(taken));
                }
                State::After if short(held, 2) && ended => {
                    return Err(ErrorKind::UnexpectedEof.into())
                }
                State::After if short(held, 2) => return Ok(Piece::More),
                State::After if held.starts_with(b"\r\n") => {
                    held.drain(..2);
                    self.state = State::Size;
                }
                State::After => self.state = State::Broken("malformed chunked encoding"),
                State::Size => match self.size(held) {
                    Ok(None) if ended => return Err(ErrorKind::UnexpectedEof.into()),
                    Ok(None) => return Ok(Piece::More),
                    Ok(Some(0)) if self.trailers.is_none() => self.state = State::Done,
                    Ok(Some(0)) => self.state = State::Trailer,
                    Ok(Some(length)) => self.state = State::Chunk(length),
                    Err(why) => self.state = State::Broken(why),
                },
                State::Trailer => match read_trailers(held, ended, self.most) {
                    Ok(None) => return Ok(Piece::More),
                    Ok(Some(block)) => {
                        self.trailers = Some(block);
                        self.state = State::Done;
                    }
                    Err(error) => {
                        self.state = State::Failed;
                        return Err(error);
                    }
                },
            }
        }
    }

    /// The length of the next chunk, or `None` when its line is not all there.
    fn size(&mut self, held: &mut Vec<u8>) -> Result<Option<u64>, &'static str> {
        let Some(end) = held.iter().take(LONGEST).position(|&b| b == b'\n') else {
            return match held.len() < LONGEST {
                true => Ok(None),
                false => Err(LINE_TOO_LONG),
            };
        };
        let line: Vec<u8> = held.drain(..=end).collect();
        match line.iter().position(|&b| b == b'\r') {
            None => return Err("chunked line ends with bare LF"),
            Some(at) if at + 2 != line.len() => return Err("invalid CR in chunked line"),
            Some(_) => {}
        }
        let line = &line[..line.len() - 2];
        self.excess += line.len() as i64 + 2;
        let blanks = line.iter().rev().take_while(|&&b| b == b' ' || b == b'\t');
        let line = &line[..line.len() - blanks.count()];
        let digits = line.split(|&b| b == b';').next().unwrap_or_default();
        let length = hexadecimal(digits)?;
        let data = i64::try_from(length).unwrap_or(i64::MAX);
        let allowed = data.saturating_mul(2).saturating_add(16);
        self.excess = self.excess.saturating_sub(allowed).max(0);
        if length > 0 && self.excess > 16 << 10 {
            return Err("chunked encoding contains too much non-data");
        }
        Ok(Some(length))
    }
}

fn take(held: &mut Vec<u8>, left: u64, max: usize) -> Vec<u8> {
    let left = usize::try_from(left).unwrap_or(usize::MAX);
    held.drain(..held.len().min(left).min(max)).collect()
}

fn hexadecimal(digits: &[u8]) -> Result<u64, &'static str> {
    if digits.is_empty() {
        return Err("empty hex number for chunk length");
    }
    digits.iter().enumerate().try_fold(0, |number, (at, &b)| {
        let digit = char::from(b).to_digit(16);
        let digit = digit.ok_or("invalid byte in chunk length")?;
        match at {
            0..=15 => Ok(number << 4 | u64::from(digit)),
            _ => Err("http chunk length too large"),
        }
    })
}

/// The headers after the last chunk, or `None` when they are not all there.
fn read_trailers(held: &mut Vec<u8>, ended: bool, most: i64) -> Result<Option<Block>, Error> {
    let none = || wrong("http: unexpected EOF reading trailer");
    if held.len() < 2 {
        return if ended { Err(none()) } else { Ok(None) };
    }
    if held.starts_with(b"\r\n") {
        held.drain(..2);
        return Ok(Some(Block::new()));
    }
    let seen = &held[..held.len().min(LONGEST)];
    if !seen.windows(4).any(|four| four == b"\r\n\r\n") {
        if held.len() < LONGEST && !ended {
            return Ok(None);
        }
        return Err(wrong("http: suspiciously long trailer after chunked body"));
    }
    let mut rest = &held[..];
    let room = Room {
        octets: ANY,
        headers: most,
    };
    let block = read_block(&mut rest, room).map_err(|bad| match bad {
        BadBlock::Ended => none(),
        BadBlock::TooLarge => wrong("message too large"),
        BadBlock::Malformed(why) => wrong(&why),
    })?;
    let read = held.len() - rest.len();
    held.drain(..read);
    Ok(Some(block))
}

/// One chunk of a body, with its framing. None is one of nothing, which would
/// end the body.
pub(crate) fn chunk(octets: &[u8]) -> Vec<u8> {
    if octets.is_empty() {
        return Vec::new();
    }
    let size = format!("{:x}\r\n", octets.len());
    [size.as_bytes(), octets, b"\r\n"].concat()
}

/// A block's headers as they cross to a program: names and values, by name.
pub(crate) fn flat(headers: &[(String, Vec<u8>)]) -> Result<Vec<String>, Halt> {
    let mut sorted: Vec<&(String, Vec<u8>)> = headers.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut flat = Vec::with_capacity(2 * sorted.len());
    for (name, value) in sorted {
        flat.extend([name.clone(), text(value)?]);
    }
    Ok(flat)
}

/// Text that came in a message.
pub(crate) fn text(octets: &[u8]) -> Result<String, Halt> {
    let refused = |_| Halt::unsupported("a header or a target that is not UTF-8");
    String::from_utf8(octets.to_vec()).map_err(refused)
}

/// How a message says that its body comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    None,
    Chunked,
    /// As it is, which only a program asks for by name.
    Identity,
    Other,
}

impl Encoding {
    pub(crate) fn of(names: &[&str]) -> Encoding {
        match names {
            [] => Encoding::None,
            ["chunked", ..] => Encoding::Chunked,
            ["identity"] => Encoding::Identity,
            _ => Encoding::Other,
        }
    }
}

/// A message on its way out, but for its first lines and its body (Go's
/// `transferWriter`).
pub(crate) struct Outgoing<'a> {
    /// The request's, of a response too.
    pub(crate) method: &'a str,
    /// Names and values, one after another.
    pub(crate) headers: &'a [&'a str],
    pub(crate) trailers: &'a [&'a str],
    /// -1 is a length nobody knows.
    pub(crate) length: i64,
    pub(crate) encoding: Encoding,
    pub(crate) closes: bool,
}

/// Those a message's own fields say.
const OWN: [&str; 3] = ["Content-Length", "Transfer-Encoding", "Trailer"];

impl Outgoing<'_> {
    pub(crate) fn is_chunked(&self) -> bool {
        self.encoding == Encoding::Chunked
    }

    fn sends_length(&self) -> bool {
        match (self.encoding, self.length) {
            (Encoding::Chunked, _) => false,
            (_, 1..) => true,
            (_, ..=-1) => false,
            (encoding, 0) => match self.method {
                "POST" | "PUT" | "PATCH" => true,
                "GET" | "HEAD" => false,
                _ => encoding == Encoding::Identity,
            },
        }
    }

    /// The lines from the message's own fields to its last header.
    pub(crate) fn lines(&self, except: &[&str]) -> Result<String, String> {
        let trailers = match self.is_chunked() {
            true => headers(self.trailers),
            false => Default::default(),
        };
        if let Some(why) = wrong_header(&trailers) {
            return Err(format!("net/http: invalid trailer {why}"));
        }
        let mut out = String::new();
        let sent = headers(self.headers);
        let connection = sent.get("Connection").map_or("", |values| values[0]);
        let mut words = connection.split([' ', ',', '\t']);
        if self.closes && !words.any(|word| word.eq_ignore_ascii_case("close")) {
            out.push_str("Connection: close\r\n");
        }
        if self.sends_length() {
            out.push_str(&format!("Content-Length: {}\r\n", self.length));
        } else if self.is_chunked() {
            out.push_str("Transfer-Encoding: chunked\r\n");
        }
        if let Some(name) = trailers.keys().find(|name| is_framing(name)) {
            return Err(format!("invalid Trailer key {}", quoted_name(name)));
        }
        if !trailers.is_empty() {
            let names: Vec<&str> = trailers.keys().map(String::as_str).collect();
            out.push_str(&format!("Trailer: {}\r\n", names.join(",")));
        }
        let except = [&OWN, except].concat();
        out.push_str(&headers_wire(self.headers.to_vec(), except));
        Ok(out)
    }

    /// What ends a chunked body.
    pub(crate) fn last(&self) -> Vec<u8> {
        let trailers = headers_wire(self.trailers.to_vec(), Vec::new());
        format!("0\r\n{trailers}\r\n").into_bytes()
    }

    /// Settles how the body of a request goes, once it is known whether it has
    /// one, and answers whether its first octet goes ahead of the rest, which
    /// is how Go finds out that a body is there where there is rarely one.
    pub(crate) fn frame(&mut self, has_body: bool) -> bool {
        if self.method.is_empty() {
            self.method = "GET";
        }
        if !has_body {
            self.length = 0;
        } else if self.length == 0 {
            // It said that it has none, which is not so.
            self.length = -1;
        }
        let sends_chunks = self.length < 0 && self.method != "CONNECT";
        let decides = sends_chunks && self.encoding == Encoding::None;
        if decides {
            self.encoding = Encoding::Chunked;
        }
        decides && rarely_has_body(self.method)
    }

    /// The body as it goes out, when all of it is known, so many octets ahead
    /// of the rest.
    pub(crate) fn whole(&self, body: &[u8], first: usize) -> Result<Vec<u8>, String> {
        if self.is_chunked() {
            let (first, rest) = body.split_at(first.min(body.len()));
            return Ok([chunk(first), chunk(rest), self.last()].concat());
        }
        if self.length != -1 && self.length != body.len() as i64 {
            return Err(wrong_length(self.length, body.len()));
        }
        Ok(body.to_vec())
    }
}

/// The first header that no message may have.
fn wrong_header(headers: &Headers) -> Option<String> {
    headers.iter().find_map(|(name, values)| {
        let what = match is_token(name) {
            false => "field name",
            true if !values.iter().all(|value| value.bytes().all(in_value)) => "field value for",
            true => return None,
        };
        Some(format!("{what} {}", quoted_name(name)))
    })
}

pub(crate) fn wrong_length(said: i64, came: usize) -> String {
    format!("http: ContentLength={said} with Body length {came}")
}

fn quoted_name(name: &str) -> String {
    quote(name.as_bytes())
}

/// The methods whose requests have a body only when it holds something.
pub(crate) fn rarely_has_body(method: &str) -> bool {
    const METHODS: [&str; 6] = ["GET", "HEAD", "DELETE", "OPTIONS", "PROPFIND", "SEARCH"];
    METHODS.contains(&method)
}

/// A host as a request names it.
pub(crate) fn host_header(host: &str) -> Result<Result<String, &'static str>, Halt> {
    if !host.is_ascii() {
        return Err(Halt::unsupported("a request to a host outside ASCII"));
    }
    if !is_host(host.as_bytes()) {
        return Ok(Err("http: invalid Host header"));
    }
    // A zone is this machine's alone.
    let end = host.rfind(']').filter(|_| host.starts_with('['));
    let zone = end.and_then(|end| Some((host[..end].rfind('%')?, end)));
    Ok(Ok(match zone {
        Some((zone, end)) => format!("{}{}", &host[..zone], &host[end..]),
        None => host.to_owned(),
    }))
}

/// Whether a `Host` header may be this.
pub(crate) fn is_host(host: &[u8]) -> bool {
    let valid = |b: &u8| b.is_ascii_alphanumeric() || b"!$%&()*+,-.:;=['']_~".contains(b);
    host.iter().all(valid)
}

/// The head of a request for `url`, up to the empty line. `extra` is what the
/// connection adds to it.
pub(crate) fn request_head(
    url: &Url,
    host: &str,
    out: &Outgoing,
    through_proxy: bool,
    extra: &str,
) -> Result<Result<String, String>, Halt> {
    let host = match host_header(host)? {
        Ok(host) => host,
        Err(_) if !through_proxy => String::new(),
        Err(why) => return Ok(Err(why.to_owned())),
    };
    let mut target = text(&url.request_uri())?;
    if through_proxy && !url.scheme.is_empty() && url.opaque.is_empty() {
        target = format!("{}://{host}{target}", text(&url.scheme)?);
    } else if out.method == "CONNECT" && url.path.is_empty() {
        target = match url.opaque.is_empty() {
            true => host.clone(),
            false => text(&url.opaque)?,
        };
    }
    if target.bytes().any(|b| b.is_ascii_control()) {
        let why = "net/http: can't write control character in Request.URL";
        return Ok(Err(why.to_owned()));
    }
    let method = if out.method.is_empty() {
        "GET"
    } else {
        out.method
    };
    let mut head = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n");
    match own_agent(out.headers)[..] {
        // An empty one is how a program sends none.
        [_, ""] => {}
        ref agent => head.push_str(&headers_wire(agent.to_vec(), Vec::new())),
    }
    Ok(out
        .lines(&["Host", "User-Agent"])
        .map(|lines| format!("{head}{lines}{extra}\r\n")))
}

/// The first `User-Agent` of a request, which has one.
fn own_agent<'a>(headers: &[&'a str]) -> Vec<&'a str> {
    let mut named = headers.as_chunks::<2>().0.iter();
    let own = named.find(|header| canonical_key(header[0]) == "User-Agent");
    own.map(|header| header.to_vec()).unwrap_or_default()
}

/// The name that a program sends which gives none: `nomi/0.0.2` when a release
/// runs it, and `nomi` for any other.
fn agent() -> &'static str {
    static AGENT: OnceLock<String> = OnceLock::new();
    AGENT.get_or_init(|| match nomi_cache::version::release() {
        Some(tag) => format!("nomi/{}", tag.trim_start_matches('v')),
        None => "nomi".to_owned(),
    })
}

/// `headers` with [`agent`] when they give no name.
pub(crate) fn with_agent(mut headers: Vec<&str>) -> Vec<&str> {
    if own_agent(&headers).is_empty() {
        headers.extend(["User-Agent", agent()]);
    }
    headers
}

/// Why a client does not send a request, or nothing.
pub(crate) fn unsendable(url: &Url, out: &Outgoing) -> Option<String> {
    let is_http = url.scheme == b"http" || url.scheme == b"https";
    let wrong = || {
        let header = wrong_header(&headers(out.headers));
        let trailer = || wrong_header(&headers(out.trailers));
        header
            .map(|why| format!("net/http: invalid header {why}"))
            .or_else(|| trailer().map(|why| format!("net/http: invalid trailer {why}")))
    };
    if !is_http {
        return Some(format!("{UNKNOWN_SCHEME} {}", quote(&url.scheme)));
    }
    if let Some(why) = wrong() {
        return Some(why);
    }
    if !out.method.is_empty() && !is_token(out.method) {
        return Some(format!(
            "net/http: invalid method {}",
            quoted_name(out.method)
        ));
    }
    let no_host = "http: no Host in request URL";
    url.host.is_empty().then(|| no_host.to_owned())
}

/// How the text about a scheme no client speaks starts.
pub(crate) const UNKNOWN_SCHEME: &str = "unsupported protocol scheme";

/// Whether Go's client asks for a compressed body, which it then decompresses.
pub(crate) fn asks_for_gzip(out: &Outgoing) -> bool {
    let sent = headers(out.headers);
    let given = |name| sent.get(name).is_some_and(|values| !values[0].is_empty());
    out.method != "HEAD" && !given("Accept-Encoding") && !given("Range")
}

/// A request whose body is all there, as its octets.
pub(crate) fn write_request(
    url: &Url,
    host: &str,
    out: &mut Outgoing,
    through_proxy: bool,
    extra: &str,
    body: &[u8],
) -> Result<Result<Vec<u8>, String>, Halt> {
    let first = usize::from(out.frame(!body.is_empty()));
    Ok(match request_head(url, host, out, through_proxy, extra)? {
        Ok(head) => {
            let body = out.whole(body, first);
            body.map(|body| [head.into_bytes(), body].concat())
        }
        Err(why) => Err(why),
    })
}

/// A response whose body is all there, as its octets. `body` is `None` for its
/// head alone.
pub(crate) fn write_response(
    status: i64,
    version: (i64, i64),
    mut out: Outgoing,
    body: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let reason = match status_text(status) {
        "" => format!("status code {status}"),
        reason => reason.to_owned(),
    };
    let (major, minor) = version;
    let mut head = format!("HTTP/{major}.{minor} {status:03} {reason}\r\n").into_bytes();
    let body = match body {
        // A body that is known to be none is written whole.
        None if out.length == 0 => Some(&[][..]),
        body => body,
    };
    // Go looks at what there is of a body that is said to be none.
    let is_wrong = out.length == 0 && body.is_some_and(|body| !body.is_empty());
    if is_wrong {
        out.length = -1;
    }
    let length = out.length;
    let asked = out.encoding;
    let is_new = version >= (1, 1);
    if length == -1 && is_new && asked != Encoding::Chunked {
        out.closes = true;
    }
    let bodiless = out.method == "HEAD";
    if !bodiless && !is_new {
        out.encoding = Encoding::None;
    }
    if out.is_chunked() {
        out.length = -1;
    }
    head.extend(out.lines(&[])?.bytes());
    if length == 0 && asked != Encoding::Chunked && !out.sends_length() && has_body(status) {
        head.extend(b"Content-Length: 0\r\n");
    }
    head.extend(b"\r\n");
    if let Some(body) = body.filter(|_| !bodiless) {
        head.extend(out.whole(body, usize::from(is_wrong))?);
    }
    Ok(head)
}

/// A request as a server received it, for a program to look at (Go's
/// `httputil.DumpRequest`).
pub(crate) fn dump_request(
    url: &Url,
    host: &str,
    out: &Outgoing,
    encodings: &[&str],
    body: Option<&[u8]>,
) -> Result<Vec<u8>, Halt> {
    let method = if out.method.is_empty() {
        "GET"
    } else {
        out.method
    };
    let target = text(&url.request_uri())?;
    let mut dump = format!("{method} {target} HTTP/1.1\r\n");
    if !target.starts_with("http://") && !target.starts_with("https://") && !host.is_empty() {
        dump.push_str(&format!("Host: {host}\r\n"));
    }
    if !encodings.is_empty() {
        dump.push_str(&format!("Transfer-Encoding: {}\r\n", encodings.join(",")));
    }
    let except = vec!["Host", "Transfer-Encoding", "Trailer"];
    dump.push_str(&headers_wire(out.headers.to_vec(), except));
    dump.push_str("\r\n");
    let mut dump = dump.into_bytes();
    if let Some(body) = body {
        match out.is_chunked() {
            true => dump.extend([&chunk(body)[..], b"0\r\n\r\n"].concat()),
            false => dump.extend(body),
        }
    }
    Ok(dump)
}
