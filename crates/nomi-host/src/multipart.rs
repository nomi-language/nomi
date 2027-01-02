//! A form sent in parts, read when it is all there or on its way, and written.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};
use nomi_text::quote::quote;

use crate::ask::{begin, Operation, Turn, Wants};
use crate::connection::answer;
use crate::http::multipart_writes;
use crate::http1::flat;
use crate::io_error::{At, Did, IoError};
use crate::mime::{
    from_quoted_printable, media_type, read_block, values, BadBlock, Block, Room, ENTRY,
};
use crate::streams::{locked, Chunks, Reader, Stage};
use crate::value::{Answer, Tried};
use crate::writers::{Then, Writer, Writing};
use crate::{argument, Acting, Context};

/// The octets a form may have beside its files.
const BESIDE_FILES: i64 = 10 << 20;

/// The most parts a form has, and the most headers they have together.
const MOST_PARTS: usize = 1000;
const MOST_HEADERS: i64 = 10_000;

/// The longest line between two parts.
const LONGEST_LINE: usize = 4096;

const TOO_LARGE: &str = "multipart: message too large";

/// `parse_multipart`: a form's parts, as a list of lists one after another. A
/// value is `v`, its name and what it is; a file is `f`, its field, its name, a
/// count, so many names and values of headers, and what it holds. The values
/// come first, and each kind in the order of the names.
pub(crate) fn parse(kind: &str, data: &[u8]) -> Tried<Vec<Bytes>, String> {
    let params = match media_type(kind.as_bytes()) {
        Some((kind, Some(params))) if kind == "multipart/form-data" => params,
        _ => return Tried(Err("request Content-Type isn't multipart/form-data".into())),
    };
    let Some(boundary) = params.get("boundary") else {
        let why = "no multipart boundary param in Content-Type";
        return Tried(Err(why.into()));
    };
    Tried(read_form(data, boundary))
}

type Form = BTreeMap<String, Vec<Vec<Bytes>>>;

fn read_form(data: &[u8], boundary: &[u8]) -> Result<Vec<Bytes>, String> {
    let bytes = |octets: &[u8]| Bytes::from(octets);
    let (mut texts, mut files) = (Form::new(), Form::new());
    let mut parts = Parts::new(boundary);
    parts.give(Some(data));
    parts.give(None);
    let mut room = Room {
        octets: data.len() as i64 + 1 + BESIDE_FILES,
        headers: MOST_HEADERS,
    };
    let mut count = 0;
    while let Next::Is(headers) = parts.next(room).map_err(Bad::text)? {
        count += 1;
        if count > MOST_PARTS {
            return Err(TOO_LARGE.into());
        }
        let mut content = Content::of(&headers, false);
        let mut body = Vec::new();
        while let Next::Is(octets) = content.next(&mut parts) {
            body.extend(octets);
        }
        let failed = match content.over {
            Some(Ending::Cut) => Some(CUT.to_owned()),
            Some(Ending::Malformed(why)) => Some(why),
            _ => None,
        };
        let (name, file) = names(&headers)?;
        if name.is_empty() {
            continue;
        }
        let headers: Vec<_> = shown(&headers, false).collect();
        room.octets -= name.len() as i64 + ENTRY;
        if !file.is_empty() {
            room.octets -= size(&headers) + ENTRY + 100;
            room.headers -= headers.len() as i64;
        }
        if room.octets < 0 {
            return Err(TOO_LARGE.into());
        }
        if let Some(why) = failed {
            return Err(why);
        }
        room.octets -= body.len() as i64;
        if file.is_empty() {
            let part = vec![bytes(b"v"), bytes(name.as_bytes()), bytes(&body)];
            texts.entry(name).or_default().push(part);
            continue;
        }
        let count = headers.len().to_string();
        let mut part = vec![
            bytes(b"f"),
            bytes(name.as_bytes()),
            bytes(file.as_bytes()),
            bytes(count.as_bytes()),
        ];
        let mut headers = headers;
        // The values of one name keep their order.
        headers.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, value) in headers {
            part.extend([bytes(name.as_bytes()), bytes(value.as_bytes())]);
        }
        part.push(bytes(&body));
        files.entry(name).or_default().push(part);
    }
    let all = texts.into_values().chain(files.into_values());
    Ok(all.flatten().flatten().collect())
}

/// What a file's headers count against the limit.
fn size(headers: &[&(String, String)]) -> i64 {
    let mut size = 400;
    let mut names = Vec::new();
    for (name, value) in headers {
        if !names.contains(&name) {
            names.push(name);
            size += name.len() as i64 + ENTRY;
        }
        size += value.len() as i64;
    }
    size
}

/// The field of a form that a part is, and the file it names, without the
/// directories before it, or why a program cannot have them: what an escape in
/// one stands for need not be UTF-8.
fn names(headers: &Block) -> Result<(String, String), String> {
    let disposition = values(headers, "Content-Disposition").next();
    let Some((kind, Some(mut params))) = media_type(disposition.unwrap_or_default().as_bytes())
    else {
        return Ok(Default::default());
    };
    let field = params.remove("name").filter(|_| kind == "form-data");
    let text = |octets: Option<Vec<u8>>| {
        let text = String::from_utf8(octets.unwrap_or_default());
        text.map_err(|_| "the form is not UTF-8".to_owned())
    };
    let file = text(params.remove("filename"))?;
    let base = match file.trim_end_matches('/') {
        // It is slashes alone, or nothing.
        "" => &file[..file.len().min(1)],
        named => named.rsplit('/').next().unwrap_or(named),
    };
    Ok((text(field)?, base.to_owned()))
}

const ENCODING: &str = "Content-Transfer-Encoding";

fn is_quoted(headers: &Block) -> bool {
    let encoding = values(headers, ENCODING).next().unwrap_or_default();
    encoding.eq_ignore_ascii_case("quoted-printable")
}

/// The headers of a part as a program sees them. One whose body is decoded
/// does not say how that was encoded.
fn shown(headers: &Block, raw: bool) -> impl Iterator<Item = &(String, String)> {
    let hides = !raw && is_quoted(headers);
    headers
        .iter()
        .filter(move |header| !hides || header.0 != ENCODING)
}

/// What comes next of something that is read in pieces.
enum Next<T> {
    Is(T),
    End,
    /// That is not known before there are more octets.
    More,
}

/// Why there is no next part.
enum Bad {
    /// The message ends before its last boundary.
    Ended,
    Said(String),
}

impl Bad {
    fn text(self) -> String {
        match self {
            Bad::Ended => "multipart: NextPart: EOF".into(),
            Bad::Said(why) => why,
        }
    }
}

impl From<String> for Bad {
    fn from(why: String) -> Bad {
        Bad::Said(why)
    }
}

/// The parts of a message, one after another, of which some may be to come.
struct Parts {
    held: Vec<u8>,
    /// Where what is not read yet starts.
    at: usize,
    /// Whether no more comes, and why when it is not the end.
    ended: bool,
    failed: Option<String>,
    /// The line that starts a part, and with two dashes more the one that
    /// ends them all.
    line: Vec<u8>,
    /// What the message ends its lines with.
    end: &'static [u8],
    first: bool,
    /// Whether the line between a part and the next boundary is read.
    separated: bool,
}

impl Parts {
    fn new(boundary: &[u8]) -> Parts {
        Parts {
            held: Vec::new(),
            at: 0,
            ended: false,
            failed: None,
            line: [b"--", boundary].concat(),
            end: b"\r\n",
            first: true,
            separated: false,
        }
    }

    fn rest(&self) -> &[u8] {
        &self.held[self.at..]
    }

    /// Takes more of the message, or its end.
    fn give(&mut self, octets: Option<&[u8]>) {
        self.held.drain(..self.at);
        self.at = 0;
        match octets {
            Some(octets) => self.held.extend(octets),
            None => self.ended = true,
        }
    }

    /// The headers of the next part.
    fn next(&mut self, room: Room) -> Result<Next<Block>, Bad> {
        let next = self.look(room);
        if !matches!(next, Ok(Next::More)) {
            self.separated = false;
        }
        next
    }

    fn look(&mut self, room: Room) -> Result<Next<Block>, Bad> {
        if self.line == b"--" {
            return Err(Bad::Said("multipart: boundary is empty".into()));
        }
        loop {
            let rest = &self.held[self.at..];
            let end = rest.iter().take(LONGEST_LINE).position(|&b| b == b'\n');
            let length = match end {
                Some(end) => end + 1,
                None if rest.len() >= LONGEST_LINE => {
                    return Err(Bad::Said("multipart: NextPart: bufio: buffer full".into()));
                }
                None if !self.ended => return Ok(Next::More),
                None => rest.len(),
            };
            let line = &rest[..length];
            let after = line.strip_prefix(&self.line[..]);
            let is_last = after.is_some_and(|after| self.is_last(after));
            if end.is_none() && (!is_last || self.failed.is_some()) {
                return Err(match &self.failed {
                    None => Bad::Ended,
                    Some(why) => Bad::Said(format!("multipart: NextPart: {why}")),
                });
            }
            if let Some(after) = after.map(skip_blanks) {
                // The first says what the lines end with.
                if self.first && after == b"\n" {
                    self.end = b"\n";
                }
                if after == self.end {
                    return Ok(self.headers(length, room)?);
                }
            }
            if is_last {
                self.at += length;
                return Ok(Next::End);
            }
            if self.separated {
                let line = quote(line);
                let why = format!("multipart: expecting a new Part; got line {line}");
                return Err(why.into());
            }
            // What is before the first part is none.
            if !self.first {
                if line != self.end {
                    let line = quote(line);
                    let why = format!("multipart: unexpected line in Next(): {line}");
                    return Err(why.into());
                }
                self.separated = true;
            }
            self.at += length;
        }
    }

    fn is_last(&self, after: &[u8]) -> bool {
        let after = after.strip_prefix(b"--").map(skip_blanks);
        after.is_some_and(|after| after.is_empty() || after == self.end)
    }

    /// The headers after a boundary line of this length, which is read when
    /// they are.
    fn headers(&mut self, line: usize, room: Room) -> Result<Next<Block>, String> {
        let all = &self.rest()[line..];
        // The end of a line that is still coming is not known.
        let known = match self.ended {
            true => all.len(),
            false => all
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |end| end + 1),
        };
        let mut left = &all[..known];
        let read = read_block(&mut left, room);
        let is_open = !self.ended && (matches!(read, Err(BadBlock::Ended)) || left.is_empty());
        if is_open && read.is_err() {
            return match all.len() as i64 > room.octets {
                true => Err(TOO_LARGE.into()),
                false => Ok(Next::More),
            };
        }
        let length = line + known - left.len();
        self.at += length;
        self.first = false;
        match read {
            Ok(headers) => Ok(Next::Is(headers)),
            Err(BadBlock::Ended) => match &self.failed {
                None => Ok(Next::End),
                Some(why) => Err(why.clone()),
            },
            Err(BadBlock::TooLarge) => Err(TOO_LARGE.into()),
            Err(BadBlock::Malformed(why)) => Err(why),
        }
    }

    /// The next octets of a part as they were sent, and what is after them.
    /// `fresh` says that nothing was read of the part.
    fn piece(&mut self, fresh: bool) -> (Vec<u8>, After) {
        let (length, after) = self.scan(fresh);
        let octets = self.rest()[..length].to_vec();
        self.at += length;
        (octets, after)
    }

    /// How many octets are the part's, and what comes after them.
    fn scan(&self, fresh: bool) -> (usize, After) {
        let rest = self.rest();
        let cut = match self.ended {
            true => After::Cut,
            false => After::More,
        };
        let ends = |after: &[u8]| match after {
            [] => self.ended.then_some(true),
            [b'-'] => self.ended.then_some(false),
            [b' ' | b'\t' | b'\r' | b'\n', ..] | [b'-', b'-', ..] => Some(true),
            _ => Some(false),
        };
        if fresh {
            if let Some(after) = rest.strip_prefix(&self.line[..]) {
                return match ends(after) {
                    Some(true) => (0, After::Over),
                    Some(false) => (self.line.len(), After::More),
                    None => (0, After::More),
                };
            }
            if self.line.starts_with(rest) {
                return (0, cut);
            }
        }
        let separator = [self.end, &self.line].concat();
        if let Some(at) = crate::bytes::find(rest, &separator) {
            let end = at + separator.len();
            return match ends(&rest[end..]) {
                Some(true) => (at, After::Over),
                Some(false) => (end, After::More),
                None => (at, After::More),
            };
        }
        if separator.starts_with(rest) {
            return (0, cut);
        }
        // The start of a separator is no part of it either.
        let last = rest.iter().rposition(|&b| b == separator[0]);
        match last.filter(|&at| separator.starts_with(&rest[at..])) {
            Some(at) => (at, After::More),
            None => (rest.len(), cut),
        }
    }
}

/// What is after a piece of a part.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    /// More of it, which may be to come.
    More,
    /// The boundary that ends it.
    Over,
    /// The end of the message.
    Cut,
}

/// How a part ended.
#[derive(Clone)]
enum Ending {
    Whole,
    Cut,
    /// Its encoding is wrong.
    Malformed(String),
}

/// What a part holds.
struct Content {
    fresh: bool,
    /// What is not decoded yet of one in `quoted-printable`.
    quoted: Option<Vec<u8>>,
    over: Option<Ending>,
}

impl Content {
    fn of(headers: &Block, raw: bool) -> Content {
        Content {
            fresh: true,
            quoted: (!raw && is_quoted(headers)).then(Vec::new),
            over: None,
        }
    }

    /// The next octets of it, decoded.
    fn next(&mut self, parts: &mut Parts) -> Next<Vec<u8>> {
        while self.over.is_none() {
            let (mut octets, after) = parts.piece(self.fresh);
            if octets.is_empty() && after == After::More {
                return Next::More;
            }
            self.fresh &= octets.is_empty();
            self.over = match after {
                After::More => None,
                After::Over => Some(Ending::Whole),
                After::Cut => Some(Ending::Cut),
            };
            if let Some(held) = &mut self.quoted {
                held.extend(octets);
                // A line is decoded when it is whole, or too long.
                let lines = held.iter().rposition(|&b| b == b'\n');
                let lines = lines.map_or(0, |end| end + 1);
                let known = match after == After::More && held.len() - lines < LONGEST_LINE {
                    true => lines,
                    false => held.len(),
                };
                let (decoded, wrong) = from_quoted_printable(&held[..known], after == After::Over);
                held.drain(..known);
                octets = decoded;
                // It goes on after the piece that the mistake is in.
                self.over = wrong.map(Ending::Malformed).or(self.over.take());
            }
            if !octets.is_empty() {
                return Next::Is(octets);
            }
        }
        Next::End
    }
}

fn skip_blanks(line: &[u8]) -> &[u8] {
    let blanks = line.iter().take_while(|&&b| b == b' ' || b == b'\t');
    &line[blanks.count()..]
}

const PART: &str = "<part>";

/// What a body that is cut short says, and so does an octet in it that is.
const CUT: &str = "unexpected EOF";

/// A message whose parts a program reads as they come.
struct Coming {
    from: Chunks,
    parts: Parts,
    /// Whether no part is decoded.
    raw: bool,
    /// What the last part holds.
    content: Option<Shared<Mutex<Content>>>,
    /// Why there is no more of it, when that is not its end.
    broken: Option<IoError>,
}

impl Coming {
    /// Reads on as far as it can, or answers what that waits for.
    fn read(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Option<Wants>, Halt> {
        let most = match LONGEST_LINE.saturating_sub(self.parts.rest().len()) {
            0 => LONGEST_LINE,
            most => most,
        };
        match self.from.next(cx, most, answer)? {
            Turn::Wait(wants) => return Ok(Some(wants)),
            Turn::Done(Ok(octets)) => self.parts.give(octets.as_deref()),
            Turn::Done(Err(error)) => {
                self.parts.failed = Some(error.clone().says()?);
                self.parts.give(None);
                self.broken = Some(error);
            }
        }
        Ok(None)
    }

    /// The headers of the next part, once what is left of the last is read.
    fn next(&mut self) -> Result<Next<Block>, Bad> {
        if let Some(content) = &self.content {
            let mut content = locked(content);
            loop {
                match content.next(&mut self.parts) {
                    Next::Is(_) => {}
                    Next::End => break,
                    Next::More => return Ok(Next::More),
                }
            }
        }
        self.parts.next(Room {
            octets: BESIDE_FILES,
            headers: MOST_HEADERS,
        })
    }
}

/// `http/host`'s `Handle` of a message in parts.
struct Multipart(Shared<Mutex<Coming>>);

impl Opaque for Multipart {
    fn type_name(&self) -> &str {
        "http/host.Handle"
    }
}

/// `http/host`'s `Handle` of one part.
struct Part {
    headers: Block,
    /// The field that it is, and the file it names.
    names: (String, String),
    raw: bool,
    from: Shared<Mutex<Coming>>,
    content: Shared<Mutex<Content>>,
}

impl Opaque for Part {
    fn type_name(&self) -> &str {
        "http/host.Handle"
    }
}

/// `next_part`.
struct NextPart(Shared<Mutex<Coming>>);

impl Operation for NextPart {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        let mut coming = locked(&self.0);
        let mut reads = answer.is_some();
        loop {
            if reads {
                if let Some(wants) = coming.read(cx, answer.take())? {
                    return Ok(Turn::Wait(wants));
                }
            }
            let next = match coming.next() {
                Ok(Next::More) => {
                    reads = true;
                    continue;
                }
                Ok(Next::End) => Ok(None),
                // The two are told apart where a whole form is read alone.
                Err(Bad::Ended) => Ok(None),
                Err(Bad::Said(why)) => Err(why),
                Ok(Next::Is(headers)) => names(&headers).map(|names| {
                    let raw = coming.raw;
                    let content = Shared::new(Mutex::new(Content::of(&headers, raw)));
                    coming.content = Some(content.clone());
                    Some(Shared::new(Part {
                        headers,
                        names,
                        raw,
                        from: self.0.clone(),
                        content,
                    }))
                }),
            };
            return Ok(Turn::Done(Tried(next).answer()));
        }
    }
}

/// What a part holds as a program reads it.
struct Reads(Shared<Part>);

impl Stage for Reads {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        let mut coming = locked(&self.0.from);
        let mut reads = answer.is_some();
        loop {
            if reads {
                if let Some(wants) = coming.read(cx, answer.take())? {
                    return Ok(Turn::Wait(wants));
                }
            }
            let mut content = locked(&self.0.content);
            let over = match content.next(&mut coming.parts) {
                Next::Is(octets) => return Ok(Turn::Done(Ok(Some(octets)))),
                Next::End => content.over.clone(),
                Next::More => {
                    reads = true;
                    continue;
                }
            };
            return Ok(Turn::Done(match over {
                None | Some(Ending::Whole) => Ok(None),
                Some(Ending::Cut) => {
                    let cut = IoError::at(At::Truncated, PART);
                    Err(coming.broken.clone().unwrap_or(cut))
                }
                Some(Ending::Malformed(why)) if why == CUT => Err(IoError::at(At::Truncated, PART)),
                Some(Ending::Malformed(_)) => Err(IoError::Corrupt {
                    path: PART.into(),
                    reason: "the part's encoding is malformed".into(),
                }),
            }));
        }
    }
}

/// `multipart_write`: the writes of a form, one after another.
struct Writes {
    to: Shared<Writer>,
    left: VecDeque<Vec<u8>>,
    writing: Option<Writing>,
}

impl Operation for Writes {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        let failed = |error: IoError| {
            let why = error.says()?;
            Ok(Turn::Done(Tried::<(), _>(Err(why.trim())).answer()))
        };
        loop {
            let mut writing = match self.writing.take() {
                Some(writing) => writing,
                None => {
                    let Some(octets) = self.left.pop_front() else {
                        return Ok(Turn::Done(Tried::<_, ()>(Ok(())).answer()));
                    };
                    Writing::of(self.to.clone(), octets, Then::Nothing)
                }
            };
            match writing.step(cx, answer.take())? {
                Turn::Wait(wants) => {
                    self.writing = Some(writing);
                    return Ok(Turn::Wait(wants));
                }
                Turn::Done(Ok(())) => {}
                Turn::Done(Err(error)) => return failed(error),
            }
        }
    }
}

/// Why this is no boundary, if it is none.
fn bad_boundary(boundary: &str) -> Option<&'static str> {
    if !(1..=70).contains(&boundary.len()) {
        return Some("mime: invalid boundary length");
    }
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(&b);
    let is_one = boundary.bytes().all(allowed) && !boundary.ends_with(' ');
    (!is_one).then_some("mime: invalid boundary character")
}

fn part(a: &[Value]) -> Result<Shared<Part>, Halt> {
    argument(a, 0)
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.multipart_reader" => |_, a| {
            let boundary: &str = argument(a, 1)?;
            let coming = Coming {
                from: Chunks::of(argument(a, 0)?),
                parts: Parts::new(boundary.as_bytes()),
                raw: argument(a, 2)?,
                content: None,
                broken: None,
            };
            answer(Shared::new(Multipart(Shared::new(Mutex::new(coming)))))
        },
        "http/host.next_part" => |cx, a| {
            let from: Shared<Multipart> = argument(a, 0)?;
            begin(cx, NextPart(from.0.clone()))
        },
        "http/host.part_headers" => |_, a| {
            let part = part(a)?;
            let headers: Vec<_> = shown(&part.headers, part.raw).cloned().collect();
            answer(flat(&headers))
        },
        "http/host.part_reader" => |_, a| answer(Reader::through(PART, Reads(part(a)?))),
        "http/host.part_form_name" => |_, a| answer(&*part(a)?.names.0),
        "http/host.part_file_name" => |_, a| answer(&*part(a)?.names.1),
        "http/host.multipart_write" => |cx, a| {
            let (boundary, items): (&str, Vec<&[u8]>) = (argument(a, 1)?, argument(a, 2)?);
            if let Some(why) = bad_boundary(boundary) {
                return answer(Tried::<(), _>(Err(why)));
            }
            let writes = Writes {
                to: argument(a, 0)?,
                left: multipart_writes(boundary, &items)?.into(),
                writing: None,
            };
            begin(cx, writes)
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    const FORM: &str = "before\r\n--b\r\nContent-Disposition: form-data; name=a\r\n\
        Content-Transfer-Encoding: quoted-printable\r\n\r\n=41 =\r\nb\r\n--b\r\n\
        Content-Disposition: form-data; name=f; filename=\"d/e.txt\"\r\n\r\n1\r\n--bc\r\n--b--\r\n";

    /// Octets that come one at a time.
    struct Slowly(Vec<u8>);

    impl std::io::Read for Slowly {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() || into.is_empty() {
                return Ok(0);
            }
            into[0] = self.0.remove(0);
            Ok(1)
        }
    }

    impl crate::streams::Input for Slowly {}

    /// What a program sees of a form: each part's headers, names and body.
    fn seen(reader: Shared<Reader>, raw: bool) -> Vec<String> {
        let mut cx = Caller::default();
        let arguments = [reader.answer(), "b".answer(), raw.answer()];
        let form = cx.call("http/host.multipart_reader", &arguments);
        let mut seen = Vec::new();
        loop {
            let next = cx.must("http/host.next_part", std::slice::from_ref(&form));
            let Some(part) = next.as_variant().and_then(|next| next.payload()) else {
                return seen;
            };
            let part = std::slice::from_ref(part);
            for name in ["part_headers", "part_form_name", "part_file_name"] {
                seen.push(shown(&cx.call(&format!("http/host.{name}"), part)));
            }
            let body = cx.call("http/host.part_reader", part);
            seen.push(shown(&cx.call("io.Reader.read_all_text", &[body])));
        }
    }

    #[test]
    fn a_form_is_the_same_however_its_octets_come() {
        let whole = seen(Reader::held("", FORM.as_bytes()), false);
        let disposition = "Content-Disposition";
        assert_eq!(
            whole,
            [
                format!("[\"{disposition}\", \"form-data; name=a\"]"),
                "\"a\"".into(),
                "\"\"".into(),
                "Ok(\"A b\")".into(),
                format!("[\"{disposition}\", \"form-data; name=f; filename=\\\"d/e.txt\\\"\"]"),
                "\"f\"".into(),
                "\"e.txt\"".into(),
                "Ok(\"1\\r\\n--bc\")".into(),
            ]
        );
        let slowly = Reader::over("", Box::new(Slowly(FORM.into())));
        assert_eq!(seen(slowly, false), whole);
        let raw = seen(Reader::held("", FORM.as_bytes()), true);
        assert!(raw[0].contains("quoted-printable"), "{}", raw[0]);
        assert_eq!(raw[3], "Ok(\"=41 =\\r\\nb\")");
    }

    #[test]
    fn a_part_cut_short_or_wrong_is_an_error() {
        for (body, error) in [
            ("--b\r\n\r\nabc", "Truncated"),
            (
                "--b\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=\r=\r\n--b--",
                "Truncated",
            ),
            (
                "--b\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\0\r\n--b--",
                "Corrupt",
            ),
        ] {
            let seen = seen(Reader::held("", body.as_bytes()), false);
            assert!(
                seen[3].starts_with("Err(") && seen[3].contains(error),
                "{}",
                seen[3]
            );
        }
    }

    #[test]
    fn a_form_is_written_and_read_back() {
        let mut cx = Caller::default();
        let to = Writer::memory();
        let item = |text: &str| Bytes::from(text.as_bytes());
        let items = vec![item("r"), item("name: x\r\n"), item("d")];
        let mut write = |boundary: &str, items: Vec<Bytes>| {
            let arguments = [to.clone().answer(), boundary.answer(), items.answer()];
            shown(&cx.call("http/host.multipart_write", &arguments))
        };
        assert_eq!(write("", vec![]), "Err(\"mime: invalid boundary length\")");
        assert_eq!(
            write("b ", vec![]),
            "Err(\"mime: invalid boundary character\")"
        );
        assert!(write("b", items).starts_with("Ok("));
        let written = to.collected();
        assert!(written.ends_with(b"\r\n--b--\r\n"), "{written:?}");
        let read = seen(Reader::held("", &written), true);
        assert_eq!(read[3], "Ok(\"d\")");
    }
}
