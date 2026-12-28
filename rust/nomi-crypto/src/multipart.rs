//! `std::http::host.parse_multipart`: a multipart/form-data body, read as
//! Go's `mime/multipart` and `net/textproto` read it, limits and refusals
//! included. It is exact but for two bodies nobody sends: Go reads through a
//! buffer of 4096 bytes, which a boundary of that length does not fit, and it
//! loses its place after a part that has no name and is badly encoded.

use std::collections::BTreeMap;

use nomi_text::quote::quote;

use crate::media;

const TOO_LARGE: &str = "multipart: message too large";
const UNEXPECTED_END: &str = "unexpected EOF";
/// How long a line may be where Go reads one from its buffer.
const BUFFER: usize = 4096;
const MAX_PARTS: usize = 1000;

/// `host.parse_multipart`: the fields and files of `data`, a body whose
/// content type is `content_type`, as one flat list. A field is `v`, its name
/// and its value. A file is `f`, its field, its name, the number of its
/// headers, each one's name and value, and its content. Fields come first,
/// and each group is in the order of its names.
pub fn parse_multipart(content_type: &str, data: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let parameters = media::parameters(content_type.as_bytes(), "multipart/form-data")
        .ok_or("request Content-Type isn't multipart/form-data")?;
    let boundary = parameters
        .get(&b"boundary"[..])
        .ok_or("no multipart boundary param in Content-Type")?;
    let mut fields: BTreeMap<Vec<u8>, Vec<Vec<u8>>> = BTreeMap::new();
    let mut files: BTreeMap<Vec<u8>, Vec<File>> = BTreeMap::new();
    let mut parts = Parts::new(data, boundary);
    // What Go counts against its limit: the text it holds, and a guess at
    // what holding it costs.
    let mut memory = data.len() as i64 + 1 + (10 << 20);
    let mut headers_left = 10_000;
    let mut count = 0;
    while let Some(part) = parts.next(memory, headers_left)? {
        count += 1;
        if count > MAX_PARTS {
            return Err(TOO_LARGE.into());
        }
        let disposition = part
            .headers
            .first("Content-Disposition")
            .and_then(|value| media::parameters(value, "form-data"))
            .unwrap_or_default();
        let name = match disposition.get(&b"name"[..]) {
            Some(name) if !name.is_empty() => name.clone(),
            _ => continue,
        };
        memory -= name.len() as i64 + 200;
        if memory < 0 {
            return Err(TOO_LARGE.into());
        }
        let file = disposition.get(&b"filename"[..]);
        let file = file.filter(|file| !file.is_empty());
        if file.is_some() {
            memory -= part.headers.cost() + 300;
            if memory < 0 {
                return Err(TOO_LARGE.into());
            }
            headers_left -= part.headers.count() as i64;
        } else if part.content.len() as i64 > memory {
            return Err(TOO_LARGE.into());
        }
        if let Some(refusal) = part.refusal {
            return Err(refusal);
        }
        memory -= part.content.len() as i64;
        match file {
            None => fields.entry(name).or_default().push(part.content),
            Some(file) => files.entry(name).or_default().push(File {
                name: base(file).to_vec(),
                headers: part.headers,
                content: part.content,
            }),
        }
    }
    let mut out = Vec::new();
    for (name, values) in fields {
        for value in values {
            out.extend([b"v".to_vec(), name.clone(), value]);
        }
    }
    for (field, files) in files {
        for file in files {
            out.extend([b"f".to_vec(), field.clone(), file.name]);
            out.push(file.headers.count().to_string().into_bytes());
            for (name, values) in file.headers.0 {
                for value in values {
                    out.extend([name.clone(), value]);
                }
            }
            out.push(file.content);
        }
    }
    Ok(out)
}

struct File {
    name: Vec<u8>,
    headers: Headers,
    content: Vec<u8>,
}

/// The last element of a path, as Go's `filepath.Base` has it.
fn base(path: &[u8]) -> &[u8] {
    let Some(last) = path.iter().rposition(|&byte| byte != b'/') else {
        return b"/";
    };
    let path = &path[..=last];
    let start = path.iter().rposition(|&byte| byte == b'/');
    &path[start.map_or(0, |at| at + 1)..]
}

#[derive(Default)]
struct Headers(BTreeMap<Vec<u8>, Vec<Vec<u8>>>);

impl Headers {
    fn first(&self, name: &str) -> Option<&Vec<u8>> {
        self.0.get(name.as_bytes())?.first()
    }

    fn count(&self) -> usize {
        self.0.values().map(Vec::len).sum()
    }

    fn cost(&self) -> i64 {
        let one = |(name, values): (&Vec<u8>, &Vec<Vec<u8>>)| {
            name.len() + 200 + values.iter().map(Vec::len).sum::<usize>()
        };
        400 + self.0.iter().map(one).sum::<usize>() as i64
    }
}

struct Part {
    headers: Headers,
    content: Vec<u8>,
    /// Why the content stops where it does, when not at its end.
    refusal: Option<String>,
}

struct Parts<'a> {
    rest: &'a [u8],
    /// `--` and the boundary.
    dashes: Vec<u8>,
    /// How lines end, which the first boundary tells.
    line_end: &'static [u8],
    started: bool,
}

enum Stop {
    /// The data ended among a part's headers, which ends the form.
    End,
    Refused(String),
}

impl<'a> Parts<'a> {
    fn new(data: &'a [u8], boundary: &[u8]) -> Parts<'a> {
        Parts {
            rest: data,
            dashes: [b"--", boundary].concat(),
            line_end: b"\r\n",
            started: false,
        }
    }

    fn next(&mut self, memory: i64, headers_left: i64) -> Result<Option<Part>, String> {
        if self.dashes == b"--" {
            return Err("multipart: boundary is empty".into());
        }
        let mut expected = false;
        loop {
            let (line, ended) = buffered_line(&mut self.rest)
                .map_err(|refusal| format!("multipart: NextPart: {refusal}"))?;
            if ended {
                return match self.is_last(line) {
                    true => Ok(None),
                    false => Err("multipart: NextPart: EOF".into()),
                };
            }
            if self.is_boundary(line) {
                self.started = true;
                return match self.part(memory, headers_left) {
                    Ok(part) => Ok(Some(part)),
                    Err(Stop::End) => Ok(None),
                    Err(Stop::Refused(refusal)) => Err(refusal),
                };
            }
            if self.is_last(line) {
                return Ok(None);
            }
            if expected {
                return Err(format!(
                    "multipart: expecting a new Part; got line {}",
                    quote(line)
                ));
            }
            if !self.started {
                continue;
            }
            if line == self.line_end {
                expected = true;
                continue;
            }
            return Err(format!(
                "multipart: unexpected line in Next(): {}",
                quote(line)
            ));
        }
    }

    /// Whether `line` is the boundary, and what follows it when it is.
    fn after_boundary<'b>(&self, line: &'b [u8]) -> Option<&'b [u8]> {
        line.strip_prefix(&self.dashes[..])
    }

    fn is_last(&self, line: &[u8]) -> bool {
        self.after_boundary(line)
            .and_then(|line| line.strip_prefix(b"--"))
            .map(trim_start)
            .is_some_and(|rest| rest.is_empty() || rest == self.line_end)
    }

    fn is_boundary(&mut self, line: &[u8]) -> bool {
        let Some(rest) = self.after_boundary(line).map(trim_start) else {
            return false;
        };
        if !self.started && rest == b"\n" {
            self.line_end = b"\n";
        }
        rest == self.line_end
    }

    fn part(&mut self, memory: i64, headers_left: i64) -> Result<Part, Stop> {
        let mut headers = read_headers(&mut self.rest, memory, headers_left)?;
        let (length, whole) = self.content();
        let (content, rest) = self.rest.split_at(length);
        self.rest = rest;
        let encoding = "Content-Transfer-Encoding";
        let is_quoted = headers
            .first(encoding)
            .is_some_and(|value| value.eq_ignore_ascii_case(b"quoted-printable"));
        let (content, refusal) = if is_quoted {
            headers.0.remove(encoding.as_bytes());
            unquote_printable(content, whole)
        } else {
            let refusal = (!whole).then(|| UNEXPECTED_END.into());
            (content.to_vec(), refusal)
        };
        Ok(Part {
            headers,
            content,
            refusal,
        })
    }

    /// The length of the part's content, and whether a boundary ends it.
    fn content(&self) -> (usize, bool) {
        let data = self.rest;
        // The boundary's line end belongs to it, but a part without content
        // may have only the one that ends its headers.
        let mut at = 0;
        if data.starts_with(&self.dashes) {
            if ends_boundary(&data[self.dashes.len()..]) {
                return (0, true);
            }
            at = self.dashes.len();
        } else if self.dashes.starts_with(data) {
            return (0, false);
        }
        let boundary = [self.line_end, &self.dashes].concat();
        while let Some(found) = find(&data[at..], &boundary) {
            let after = at + found + boundary.len();
            if ends_boundary(&data[after..]) {
                return (at + found, true);
            }
            at = after;
        }
        // Data that stops inside what may be a boundary stops before it.
        let start = data[at..].iter().rposition(|byte| *byte == boundary[0]);
        let start = start.map(|start| at + start);
        let cut = start.filter(|&start| boundary.starts_with(&data[start..]));
        (cut.unwrap_or(data.len()), false)
    }
}

/// Whether what follows the boundary's text makes it one.
fn ends_boundary(after: &[u8]) -> bool {
    matches!(
        after,
        [] | [b' ' | b'\t' | b'\r' | b'\n', ..] | [b'-', b'-', ..]
    )
}

fn find(data: &[u8], text: &[u8]) -> Option<usize> {
    data.windows(text.len()).position(|window| window == text)
}

fn trim_start(mut text: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = text {
        text = rest;
    }
    text
}

fn trim(text: &[u8]) -> &[u8] {
    let mut text = trim_start(text);
    while let [rest @ .., b' ' | b'\t'] = text {
        text = rest;
    }
    text
}

/// Takes a line with its end off `data`, and answers whether the data ended
/// before the line did. Go keeps the line in its buffer, and refuses a longer
/// one.
fn buffered_line<'a>(data: &mut &'a [u8]) -> Result<(&'a [u8], bool), String> {
    let window = &data[..data.len().min(BUFFER)];
    let (length, ended) = match window.iter().position(|&byte| byte == b'\n') {
        Some(at) => (at + 1, false),
        None if data.len() < BUFFER => (data.len(), true),
        None => return Err("bufio: buffer full".into()),
    };
    let (line, rest) = data.split_at(length);
    *data = rest;
    Ok((line, ended))
}

/// Takes a line of a header off `data` and drops its end, or answers `None`
/// at the end of the data.
fn header_line<'a>(data: &mut &'a [u8], limit: i64) -> Result<Option<&'a [u8]>, Stop> {
    if data.is_empty() {
        return Ok(None);
    }
    let end = data.iter().position(|&byte| byte == b'\n');
    let (mut line, rest) = data.split_at(end.map_or(data.len(), |at| at + 1));
    *data = rest;
    if let Some(text) = line.strip_suffix(b"\n") {
        line = text.strip_suffix(b"\r").unwrap_or(text);
    }
    if line.len() as i64 > limit {
        return Err(Stop::Refused(TOO_LARGE.into()));
    }
    Ok(Some(line))
}

/// Go's `textproto` reading a header, with what it counts against its limits.
fn read_headers(data: &mut &[u8], memory: i64, mut left: i64) -> Result<Headers, Stop> {
    let refuse = |text: &str, line: &[u8]| {
        let line = quote(line);
        Err(Stop::Refused(format!(
            "malformed MIME header {text}: {line}"
        )))
    };
    let mut headers = Headers::default();
    let mut memory = memory - 400;
    if let [b' ' | b'\t', ..] = data {
        let line = header_line(data, 80)?.unwrap_or_default();
        return refuse("initial line", line);
    }
    loop {
        let line = header_line(data, memory)?.ok_or(Stop::End)?;
        if line.is_empty() {
            return Ok(headers);
        }
        if !line.contains(&b':') {
            let line = quote(line);
            return Err(Stop::Refused(format!(
                "malformed MIME header: missing colon: {line}"
            )));
        }
        // A line that starts with white space goes on with the one before.
        let mut line = trim(line).to_vec();
        let limit = memory - line.len() as i64;
        while let [b' ' | b'\t', ..] = data {
            *data = trim_start(data);
            line.push(b' ');
            let room = limit - line.len() as i64;
            if room <= 0 {
                return Err(Stop::Refused(TOO_LARGE.into()));
            }
            match header_line(data, room) {
                Ok(Some(more)) => line.extend_from_slice(trim(more)),
                _ => break,
            }
        }
        let colon = line.iter().position(|&byte| byte == b':');
        let (name, value) = line.split_at(colon.unwrap_or(0));
        let value = &value[1.min(value.len())..];
        let Some(name) = canonical(name) else {
            return refuse("line", &line);
        };
        if !value
            .iter()
            .all(|byte| matches!(byte, b'\t' | b' '..=b'~' | 0x80..))
        {
            return refuse("line", &line);
        }
        left -= 1;
        if left < 0 {
            return Err(Stop::Refused(TOO_LARGE.into()));
        }
        let value = trim_start(value);
        if !headers.0.contains_key(&name) {
            memory -= name.len() as i64 + 200;
        }
        memory -= value.len() as i64;
        if memory < 0 {
            return Err(Stop::Refused(TOO_LARGE.into()));
        }
        headers.0.entry(name).or_default().push(value.to_vec());
    }
}

/// A header's name with a capital at the start of each word. One with a space
/// in it is taken as it is, and one with anything else a name does not have
/// is refused.
fn canonical(name: &[u8]) -> Option<Vec<u8>> {
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(byte);
    if name.is_empty() || !name.iter().all(|byte| is_name(byte) || *byte == b' ') {
        return None;
    }
    if name.contains(&b' ') {
        return Some(name.to_vec());
    }
    let mut start = true;
    Some(
        name.iter()
            .map(|byte| {
                let byte = match start {
                    true => byte.to_ascii_uppercase(),
                    false => byte.to_ascii_lowercase(),
                };
                start = byte == b'-';
                byte
            })
            .collect(),
    )
}

/// Quoted-printable text decoded as Go's `mime/quotedprintable` decodes it,
/// and why it stops when it does not decode. `whole` says that a boundary
/// ended it.
fn unquote_printable(mut data: &[u8], whole: bool) -> (Vec<u8>, Option<String>) {
    let mut out = Vec::with_capacity(data.len());
    loop {
        let window = &data[..data.len().min(BUFFER)];
        // What the reader answers once the line is decoded.
        let mut stop = None;
        let length = match window.iter().position(|&byte| byte == b'\n') {
            Some(at) => at + 1,
            None if data.len() > BUFFER => {
                stop = Some(Some("bufio: buffer full".to_string()));
                BUFFER
            }
            None => {
                stop = Some((!whole).then(|| UNEXPECTED_END.into()));
                data.len()
            }
        };
        let (line, rest) = data.split_at(length);
        data = rest;
        let text = trim_line_end(line);
        let mut decoded = text.to_vec();
        if let Some(text) = text.strip_suffix(b"=") {
            let after = trim_start(&line[text.len() + 1..]);
            let at_end = after.is_empty() && !text.is_empty() && stop == Some(None);
            if !after.starts_with(b"\n") && !after.starts_with(b"\r\n") && !at_end {
                let after = quote(after);
                stop = Some(Some(format!(
                    "quotedprintable: invalid bytes after =: {after}"
                )));
            }
            decoded.pop();
        } else if line.ends_with(b"\r\n") {
            decoded.extend_from_slice(b"\r\n");
        } else if line.ends_with(b"\n") {
            decoded.push(b'\n');
        }
        if let Err(refusal) = unquote_line(&decoded, &mut out) {
            return (out, Some(refusal));
        }
        if let Some(stop) = stop {
            return (out, stop);
        }
    }
}

fn trim_line_end(mut line: &[u8]) -> &[u8] {
    while let [rest @ .., b'\n' | b'\r' | b' ' | b'\t'] = line {
        line = rest;
    }
    line
}

fn unquote_line(mut line: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
    while let Some((&byte, rest)) = line.split_first() {
        line = rest;
        match byte {
            b'=' => match hex_byte(rest) {
                Ok(byte) => {
                    out.push(byte);
                    line = &rest[2..];
                }
                // An equals sign that starts no escape is itself.
                Err(_) if !matches!(rest, [] | [b'\r' | b'\n', ..]) => out.push(byte),
                Err(refusal) => return Err(refusal),
            },
            b'\t' | b'\r' | b'\n' | b' '..=b'~' | 0x80.. => out.push(byte),
            _ => {
                return Err(format!(
                    "quotedprintable: invalid unescaped byte 0x{byte:02x} in body"
                ))
            }
        }
    }
    Ok(())
}

fn hex_byte(text: &[u8]) -> Result<u8, String> {
    let [high, low, ..] = text else {
        return Err(UNEXPECTED_END.into());
    };
    let digit = |byte: u8| {
        char::from(byte)
            .to_digit(16)
            .ok_or_else(|| format!("quotedprintable: invalid hex byte 0x{byte:02x}"))
    };
    Ok((digit(*high)? << 4 | digit(*low)?) as u8)
}
