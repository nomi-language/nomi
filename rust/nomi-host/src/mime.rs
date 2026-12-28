//! What a message in the format of mail and HTTP is made of, as Go reads it:
//! a block of headers (`net/textproto`), a value with parameters
//! (`mime.ParseMediaType`) and a body in quoted-printable
//! (`mime/quotedprintable`).

use std::collections::BTreeMap;

use nomi_text::quote::quote;

use crate::http::{canonical_key, is_token};
use crate::text;

/// A block of headers in the order they came, by their canonical names. A
/// value need not be UTF-8.
pub(crate) type Block = Vec<(String, Vec<u8>)>;

/// The values of one name.
pub(crate) fn values<'a>(block: &'a Block, name: &'a str) -> impl Iterator<Item = &'a [u8]> {
    let named = block.iter().filter(move |header| header.0 == name);
    named.map(|header| &header.1[..])
}

/// Why a block of headers is not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BadBlock {
    /// The message ends within it.
    Ended,
    TooLarge,
    Malformed(String),
}

impl BadBlock {
    fn line(what: &str, line: &[u8]) -> BadBlock {
        BadBlock::Malformed(format!("malformed MIME header{what}: {}", quote(line)))
    }
}

/// The octets a block may count, and the headers it may have.
#[derive(Clone, Copy)]
pub(crate) struct Room {
    pub(crate) octets: i64,
    pub(crate) headers: i64,
}

/// What an entry counts beside its name and its value.
pub(crate) const ENTRY: i64 = 200;

/// The next line without what ends it, or `None` at the end.
pub(crate) fn take_line<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    if rest.is_empty() {
        return None;
    }
    let end = rest.iter().position(|&b| b == b'\n');
    let (line, after) = rest.split_at(end.map_or(rest.len(), |end| end + 1));
    *rest = after;
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    Some(match end {
        Some(_) => line.strip_suffix(b"\r").unwrap_or(line),
        None => line,
    })
}

fn trim_blanks(line: &[u8]) -> &[u8] {
    let is_blank = |&b: &u8| b == b' ' || b == b'\t';
    let start = line.iter().position(|b| !is_blank(b));
    let end = line.iter().rposition(|b| !is_blank(b));
    match (start, end) {
        (Some(start), Some(end)) => &line[start..=end],
        _ => &[],
    }
}

/// Reads the headers `rest` starts with and the empty line after them.
pub(crate) fn read_block(rest: &mut &[u8], room: Room) -> Result<Block, BadBlock> {
    let mut block = Block::new();
    // Go counts as much for the block itself.
    let mut octets = room.octets - 400;
    if let [b' ' | b'\t', ..] = rest {
        let line = take_line(rest).unwrap_or_default();
        return Err(match line.len() {
            0..=80 => BadBlock::line(" initial line", line),
            _ => BadBlock::TooLarge,
        });
    }
    loop {
        let too_long = |length: usize| octets >= 0 && length as i64 > octets;
        let first = take_line(rest).ok_or(BadBlock::Ended)?;
        if too_long(first.len()) {
            return Err(BadBlock::TooLarge);
        }
        if first.is_empty() {
            return Ok(block);
        }
        if !first.contains(&b':') {
            return Err(BadBlock::line(": missing colon", first));
        }
        let mut line = trim_blanks(first).to_vec();
        while let [b' ' | b'\t', ..] = rest {
            line.push(b' ');
            let Some(more) = take_line(rest) else { break };
            line.extend(trim_blanks(more));
            if too_long(line.len()) {
                return Err(BadBlock::TooLarge);
            }
        }
        let malformed = || BadBlock::line(" line", &line);
        let mut parts = line.splitn(2, |&b| b == b':');
        let name = parts.next().unwrap_or_default();
        let value = parts.next().ok_or_else(malformed)?;
        let name = std::str::from_utf8(name).map_err(|_| malformed())?;
        if !is_token(&name.replace(' ', "-")) {
            return Err(malformed());
        }
        if value.iter().any(|&b| !in_value(b)) {
            // Go names it by the name it goes by.
            let line = [canonical_key(name).as_bytes(), b":", value].concat();
            return Err(BadBlock::line(" line", &line));
        }
        if block.len() as i64 >= room.headers {
            return Err(BadBlock::TooLarge);
        }
        let name = canonical_key(name);
        let blanks = value.iter().take_while(|&&b| b == b' ' || b == b'\t');
        let value = &value[blanks.count()..];
        if !block.iter().any(|header| header.0 == name) {
            octets -= name.len() as i64 + ENTRY;
        }
        octets -= value.len() as i64;
        if octets < 0 {
            return Err(BadBlock::TooLarge);
        }
        block.push((name, value.to_vec()));
    }
}

/// Whether a header's value may have it.
pub(crate) fn in_value(b: u8) -> bool {
    b == b'\t' || b >= b' ' && b != 0x7f
}

/// The parameters of a value.
pub(crate) type Params = BTreeMap<String, Vec<u8>>;

/// The type of a value such as `form-data; name="a"`, in lower case, and its
/// parameters, or `None` when it has some and they are not right.
pub(crate) fn media_type(value: &[u8]) -> Option<(String, Option<Params>)> {
    let end = value.iter().position(|&b| b == b';');
    let (kind, mut rest) = value.split_at(end.unwrap_or(value.len()));
    let kind: String = String::from_utf8_lossy(kind)
        .chars()
        .map(text::to_lower)
        .collect();
    let kind = kind.trim();
    let is_type = match kind.split_once('/') {
        Some((main, sub)) => is_media_token(main) && is_media_token(sub),
        None => is_media_token(kind),
    };
    if !is_type {
        return None;
    }
    let mut params = Params::new();
    // The parts of one that is in several, by its name.
    let mut parts: BTreeMap<String, Params> = BTreeMap::new();
    loop {
        rest = trim_start(rest);
        if rest.is_empty() {
            break;
        }
        let Some((name, value, after)) = parameter(rest) else {
            if trim_start(&rest[1..]).is_empty() && rest[0] == b';' {
                break;
            }
            return Some((kind.to_owned(), None));
        };
        let into = match name.split_once('*') {
            Some((base, _)) => parts.entry(base.to_owned()).or_default(),
            None => &mut params,
        };
        // One given twice has to be the same.
        if into.get(&name).is_some_and(|before| *before != value) {
            return None;
        }
        into.insert(name, value);
        rest = after;
    }
    for (name, parts) in parts {
        if let Some(value) = joined(&name, &parts) {
            params.insert(name, value);
        }
    }
    Some((kind.to_owned(), Some(params)))
}

/// A parameter made of the ones RFC 2231 has in its place.
fn joined(name: &str, parts: &Params) -> Option<Vec<u8>> {
    if let Some(whole) = parts.get(&format!("{name}*")) {
        return encoded(whole);
    }
    let mut value = None;
    for at in 0.. {
        let part = format!("{name}*{at}");
        let next = match (parts.get(&part), parts.get(&format!("{part}*"))) {
            (Some(part), _) => part.clone(),
            (None, Some(part)) if at == 0 => encoded(part).unwrap_or_default(),
            (None, Some(part)) => unescaped(part).unwrap_or_default(),
            (None, None) => break,
        };
        value.get_or_insert_with(Vec::new).extend(next);
    }
    value
}

/// `utf-8'en'%c2%a3` without what it says of itself.
fn encoded(value: &[u8]) -> Option<Vec<u8>> {
    let mut parts = value.splitn(3, |&b| b == b'\'');
    let set = parts.next()?;
    let known = [&b"us-ascii"[..], b"utf-8"];
    if !known.iter().any(|known| known.eq_ignore_ascii_case(set)) {
        return None;
    }
    unescaped(parts.nth(1)?)
}

fn unescaped(value: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(value.len());
    let mut rest = value;
    while let [b, after @ ..] = rest {
        rest = after;
        out.push(match (b, after) {
            (b'%', [high, low, after @ ..]) => {
                rest = after;
                hex(*high)? << 4 | hex(*low)?
            }
            (b'%', _) => return None,
            _ => *b,
        });
    }
    Some(out)
}

fn hex(b: u8) -> Option<u8> {
    char::from(b).to_digit(16).map(|digit| digit as u8)
}

/// One `; name=value` and what is after it.
fn parameter(rest: &[u8]) -> Option<(String, Vec<u8>, &[u8])> {
    let rest = trim_start(rest.strip_prefix(b";")?);
    let (name, rest) = token(rest);
    if name.is_empty() {
        return None;
    }
    let rest = trim_start(trim_start(rest).strip_prefix(b"=")?);
    let (value, after) = match rest {
        [b'"', inner @ ..] => quoted(inner)?,
        _ => {
            let (value, after) = token(rest);
            if value.is_empty() {
                return None;
            }
            (value.to_vec(), after)
        }
    };
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    Some((name, value, after))
}

/// What is before the closing quote, and what is after it. A backslash stands
/// for itself before what needs none, as old browsers write a path.
fn quoted(inner: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut value = Vec::new();
    let mut rest = inner;
    loop {
        rest = match rest {
            [b'"', after @ ..] => return Some((value, after)),
            [b'\\', b, after @ ..] if b"()<>@,;:\\\"/[]?=".contains(b) => {
                value.push(*b);
                after
            }
            [] | [b'\r' | b'\n', ..] => return None,
            [b, after @ ..] => {
                value.push(*b);
                after
            }
        };
    }
}

fn token(rest: &[u8]) -> (&[u8], &[u8]) {
    let end = rest.iter().position(|&b| !in_media_token(b));
    rest.split_at(end.unwrap_or(rest.len()))
}

fn is_media_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(in_media_token)
}

/// `mime`'s tokens have braces, which `net/http`'s have not.
fn in_media_token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`{|}~".contains(&b)
}

fn trim_start(rest: &[u8]) -> &[u8] {
    let text = rest.utf8_chunks().next().map_or("", |chunk| chunk.valid());
    &rest[text.len() - text.trim_start().len()..]
}

/// What a body in quoted-printable stands for.
pub(crate) struct Decoded {
    pub(crate) octets: Vec<u8>,
    /// The mistake it ends at, and how much of the body was read by then.
    pub(crate) failed: Option<(String, usize)>,
}

/// Decodes a body, which may be cut short.
pub(crate) fn from_quoted_printable(body: &[u8], whole_body: bool) -> Decoded {
    /// The longest line Go reads.
    const LONGEST: usize = 4096;
    let mut out = Vec::with_capacity(body.len());
    let mut rest = body;
    let wrong = |octets, rest: &[u8], why: String| Decoded {
        octets,
        failed: Some((why, body.len() - rest.len())),
    };
    while !rest.is_empty() {
        let end = rest.iter().take(LONGEST).position(|&b| b == b'\n');
        let (whole, after) = rest.split_at(end.map_or(rest.len().min(LONGEST), |end| end + 1));
        let mut failed = match end {
            None if whole.len() == LONGEST => Some("bufio: buffer full".to_owned()),
            _ => None,
        };
        let ends = whole_body && after.is_empty() && end.is_none() && failed.is_none();
        rest = after;
        let blank = |b: &u8| matches!(b, b'\n' | b'\r' | b' ' | b'\t');
        let kept = whole.iter().rposition(|b| !blank(b)).map_or(0, |at| at + 1);
        let mut line = whole[..kept].to_vec();
        if line.last() == Some(&b'=') {
            line.pop();
            let blanks = whole[kept..]
                .iter()
                .take_while(|&&b| b == b' ' || b == b'\t');
            let after = &whole[kept + blanks.count()..];
            let breaks = after.starts_with(b"\n") || after.starts_with(b"\r\n");
            if !(breaks || after.is_empty() && !line.is_empty() && ends) {
                let after = quote(after);
                failed = Some(format!("quotedprintable: invalid bytes after =: {after}"));
            }
        } else if whole.ends_with(b"\r\n") {
            line.extend(b"\r\n");
        } else if whole.ends_with(b"\n") {
            line.push(b'\n');
        }
        let mut left = &line[..];
        while let [b, after @ ..] = left {
            left = after;
            out.push(match (b, after) {
                (b'=', [high, low, after @ ..]) => match (hex(*high), hex(*low)) {
                    (Some(high), Some(low)) => {
                        left = after;
                        high << 4 | low
                    }
                    (None, _) if matches!(high, b'\r' | b'\n') => {
                        let why = format!("quotedprintable: invalid hex byte 0x{high:02x}");
                        return wrong(out, rest, why);
                    }
                    _ => b'=',
                },
                (b'=', [b]) if !matches!(b, b'\r' | b'\n') => b'=',
                (b'=', _) => return wrong(out, rest, "unexpected EOF".to_owned()),
                (b'\t' | b'\r' | b'\n' | b' '..=b'~' | 0x80.., _) => *b,
                (b, _) => {
                    let why = format!("quotedprintable: invalid unescaped byte 0x{b:02x} in body");
                    return wrong(out, rest, why);
                }
            });
        }
        if let Some(why) = failed {
            return wrong(out, rest, why);
        }
    }
    let failed = None;
    Decoded {
        octets: out,
        failed,
    }
}
