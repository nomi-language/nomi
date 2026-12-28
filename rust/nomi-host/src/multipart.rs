//! A form sent in parts, as Go's `mime/multipart` reads one that is all there.

use std::collections::BTreeMap;

use nomi_rt::Bytes;
use nomi_text::quote::quote;

use crate::mime::{
    from_quoted_printable, media_type, read_block, values, BadBlock, Block, Room, ENTRY,
};
use crate::value::Tried;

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
    Tried(read_form(Parts::new(data, boundary)))
}

type Form = BTreeMap<Vec<u8>, Vec<Vec<Bytes>>>;

fn read_form(mut parts: Parts) -> Result<Vec<Bytes>, String> {
    let bytes = |octets: &[u8]| Bytes::from(octets);
    let (mut texts, mut files) = (Form::new(), Form::new());
    let mut room = Room {
        octets: parts.rest.len() as i64 + 1 + BESIDE_FILES,
        headers: MOST_HEADERS,
    };
    let mut count = 0;
    while let Some(headers) = parts.next(room)? {
        count += 1;
        if count > MOST_PARTS {
            return Err(TOO_LARGE.into());
        }
        let (body, failed) = parts.body(&headers);
        let (name, file) = names(&headers);
        if name.is_empty() {
            continue;
        }
        let decoded = headers.iter().filter(|header| header.0 != ENCODING);
        let headers: Vec<_> = match is_quoted(&headers) {
            true => decoded.collect(),
            false => headers.iter().collect(),
        };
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
            let part = vec![bytes(b"v"), bytes(&name), bytes(&body)];
            texts.entry(name).or_default().push(part);
            continue;
        }
        let count = headers.len().to_string();
        let mut part = vec![
            bytes(b"f"),
            bytes(&name),
            bytes(&file),
            bytes(count.as_bytes()),
        ];
        let mut headers = headers;
        // The values of one name keep their order.
        headers.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, value) in headers {
            part.extend([bytes(name.as_bytes()), bytes(value)]);
        }
        part.push(bytes(&body));
        files.entry(name).or_default().push(part);
    }
    let all = texts.into_values().chain(files.into_values());
    Ok(all.flatten().flatten().collect())
}

/// What Go counts for a file's headers.
fn size(headers: &[&(String, Vec<u8>)]) -> i64 {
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
/// directories before it.
fn names(headers: &Block) -> (Vec<u8>, Vec<u8>) {
    let disposition = values(headers, "Content-Disposition").next();
    let Some((kind, Some(mut params))) = media_type(disposition.unwrap_or_default()) else {
        return Default::default();
    };
    let field = params.remove("name").filter(|_| kind == "form-data");
    let file = params.remove("filename").unwrap_or_default();
    let base = match file.iter().rposition(|&b| b != b'/') {
        // It is slashes alone, or nothing.
        None => &file[..file.len().min(1)],
        Some(end) => {
            let start = file[..end].iter().rposition(|&b| b == b'/');
            &file[start.map_or(0, |at| at + 1)..=end]
        }
    };
    (field.unwrap_or_default(), base.to_vec())
}

const ENCODING: &str = "Content-Transfer-Encoding";

fn is_quoted(headers: &Block) -> bool {
    let encoding = values(headers, ENCODING).next().unwrap_or_default();
    encoding.eq_ignore_ascii_case(b"quoted-printable")
}

/// The parts of a message, one after another.
struct Parts<'a> {
    rest: &'a [u8],
    /// The line that starts a part, and with two dashes more the one that
    /// ends them all.
    line: Vec<u8>,
    /// What the message ends its lines with.
    end: &'static [u8],
    first: bool,
}

impl<'a> Parts<'a> {
    fn new(rest: &'a [u8], boundary: &[u8]) -> Parts<'a> {
        Parts {
            rest,
            line: [b"--", boundary].concat(),
            end: b"\r\n",
            first: true,
        }
    }

    /// The headers of the next part, or `None` after the last.
    fn next(&mut self, room: Room) -> Result<Option<Block>, String> {
        if self.line == b"--" {
            return Err("multipart: boundary is empty".into());
        }
        let mut separated = false;
        loop {
            let end = self
                .rest
                .iter()
                .take(LONGEST_LINE)
                .position(|&b| b == b'\n');
            let length = match end {
                Some(end) => end + 1,
                None if self.rest.len() >= LONGEST_LINE => {
                    return Err("multipart: NextPart: bufio: buffer full".into());
                }
                None => self.rest.len(),
            };
            let (line, after) = self.rest.split_at(length);
            self.rest = after;
            let after = line.strip_prefix(&self.line[..]);
            if end.is_none() && !after.is_some_and(|after| self.is_last(after)) {
                return Err("multipart: NextPart: EOF".into());
            }
            if after.is_some_and(|after| self.starts_part(after)) {
                self.first = false;
                return match read_block(&mut self.rest, room) {
                    Ok(headers) => Ok(Some(headers)),
                    Err(BadBlock::Ended) => Ok(None),
                    Err(BadBlock::TooLarge) => Err(TOO_LARGE.into()),
                    Err(BadBlock::Malformed(why)) => Err(why),
                };
            }
            if after.is_some_and(|after| self.is_last(after)) {
                return Ok(None);
            }
            if separated {
                let line = quote(line);
                return Err(format!("multipart: expecting a new Part; got line {line}"));
            }
            // What is before the first part is none.
            if self.first {
                continue;
            }
            if line != self.end {
                let line = quote(line);
                return Err(format!("multipart: unexpected line in Next(): {line}"));
            }
            separated = true;
        }
    }

    /// Whether a line with this after the boundary starts a part. The first
    /// says what the lines end with.
    fn starts_part(&mut self, after: &[u8]) -> bool {
        let after = skip_blanks(after);
        if self.first && after == b"\n" {
            self.end = b"\n";
        }
        after == self.end
    }

    fn is_last(&self, after: &[u8]) -> bool {
        let after = after.strip_prefix(b"--").map(skip_blanks);
        after.is_some_and(|after| after.is_empty() || after == self.end)
    }

    /// What the part with these headers holds, and why it holds no more when
    /// it is cut short.
    fn body(&mut self, headers: &Block) -> (Vec<u8>, Option<String>) {
        let data = self.rest;
        let raw = self.raw_body();
        let short = (!raw.whole).then(|| "unexpected EOF".to_owned());
        if !is_quoted(headers) {
            return (raw.body.to_vec(), short);
        }
        let decoded = from_quoted_printable(raw.body, raw.whole);
        let Some((why, read)) = decoded.failed else {
            return (decoded.octets, short);
        };
        // Go goes on after the piece it reads the mistake in.
        if let Some(&end) = raw.pieces.iter().find(|&&end| end >= read) {
            self.rest = &data[end..];
        }
        (decoded.octets, Some(why))
    }

    fn raw_body(&mut self) -> Raw<'a> {
        let data = self.rest;
        let separator = [self.end, &self.line].concat();
        let mut from = 0;
        let mut pieces = Vec::new();
        if data.starts_with(&self.line) {
            if ends_part(&data[self.line.len()..]) {
                return Raw {
                    body: &[],
                    whole: true,
                    pieces,
                };
            }
            from = self.line.len();
            pieces.push(from);
        }
        while let Some(at) = crate::bytes::find(&data[from..], &separator) {
            let at = from + at;
            from = at + separator.len();
            if ends_part(&data[from..]) {
                self.rest = &data[at..];
                return Raw {
                    body: &data[..at],
                    whole: true,
                    pieces,
                };
            }
            pieces.push(from);
        }
        self.rest = &[];
        // The start of a separator is no part of it either.
        let last = data.iter().rposition(|&b| b == separator[0]);
        let cut = last.filter(|&at| separator.starts_with(&data[at..]));
        Raw {
            body: &data[..cut.unwrap_or(data.len())],
            whole: false,
            pieces,
        }
    }
}

/// What a part holds as it was sent.
struct Raw<'a> {
    body: &'a [u8],
    /// Whether a boundary ends it.
    whole: bool,
    /// Where each thing in it that looks like the start of a boundary ends.
    pieces: Vec<usize>,
}

/// Whether a boundary with this after it is one.
fn ends_part(after: &[u8]) -> bool {
    matches!(
        after,
        [] | [b' ' | b'\t' | b'\r' | b'\n', ..] | [b'-', b'-', ..]
    )
}

fn skip_blanks(line: &[u8]) -> &[u8] {
    let blanks = line.iter().take_while(|&&b| b == b' ' || b == b'\t');
    &line[blanks.count()..]
}
