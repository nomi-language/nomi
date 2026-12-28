//! PEM as Go's `encoding/pem` reads and writes it.

use crate::base64;

const BEGIN: &[u8] = b"-----BEGIN ";
const END: &[u8] = b"\n-----END ";
const DASHES: &[u8] = b"-----";

/// A block, whose bytes are DER.
pub(crate) struct Block {
    pub(crate) kind: Vec<u8>,
    /// Whether it has a `DEK-Info` header, which says how it is encrypted.
    pub(crate) encrypted: bool,
    pub(crate) has_headers: bool,
    pub(crate) bytes: Vec<u8>,
}

/// The first line of `data` without the spaces and tabs that end it, what
/// follows the line, and how many bytes the line took.
fn line(data: &[u8]) -> (&[u8], &[u8], usize) {
    let (mut line, taken) = match data.iter().position(|&byte| byte == b'\n') {
        None => (data, data.len()),
        Some(at) => (
            data[..at].strip_suffix(b"\r").unwrap_or(&data[..at]),
            at + 1,
        ),
    };
    while let [rest @ .., b' ' | b'\t'] = line {
        line = rest;
    }
    (line, &data[taken..], taken)
}

fn find(data: &[u8], text: &[u8]) -> Option<usize> {
    data.windows(text.len()).position(|window| window == text)
}

fn find_last(data: &[u8], text: &[u8]) -> Option<usize> {
    data.windows(text.len()).rposition(|window| window == text)
}

/// The next block in `data`, and what follows it.
///
/// Positions are signed, since a block may end on the line it begins on. A
/// piece of text that looks like a block and is not one is skipped to the end
/// its last line names.
pub(crate) fn decode(data: &[u8]) -> Option<(Block, &[u8])> {
    let mut rest = data;
    let mut skip = 0isize;
    loop {
        rest = rest.get(usize::try_from(skip).ok()?..)?;
        let mut end = find(rest, END)? as isize;
        skip = end + END.len() as isize;
        let Some(begin) = find_last(&rest[..end as usize], BEGIN) else {
            continue;
        };
        if begin > 0 && rest[begin - 1] != b'\n' {
            continue;
        }
        let from = begin + BEGIN.len();
        let (kind, after, taken) = line(&rest[from..]);
        rest = after;
        end -= (from + taken) as isize;
        skip -= (from + taken) as isize;
        let Some(kind) = kind.strip_suffix(DASHES) else {
            continue;
        };
        let mut headers = 0;
        let mut encrypted = false;
        loop {
            if rest.is_empty() {
                return None;
            }
            let (text, after, taken) = line(rest);
            let Some(colon) = text.iter().position(|&byte| byte == b':') else {
                break;
            };
            headers += 1;
            encrypted |= String::from_utf8_lossy(&text[..colon]).trim() == "DEK-Info";
            rest = after;
            end -= taken as isize;
            skip -= taken as isize;
        }
        if headers > 0 && end < 0 {
            continue;
        }
        let trailer = usize::try_from(skip).ok().and_then(|at| rest.get(at..))?;
        let Some(after) = trailer
            .strip_prefix(kind)
            .and_then(|trailer| trailer.strip_prefix(DASHES))
        else {
            continue;
        };
        if !line(after).0.is_empty() {
            continue;
        }
        let text: Vec<u8> = rest[..end.max(0) as usize]
            .iter()
            .copied()
            .filter(|byte| !matches!(byte, b' ' | b'\t'))
            .collect();
        let Ok(bytes) = base64::decode(base64::STANDARD, &text) else {
            continue;
        };
        let block = Block {
            kind: kind.to_vec(),
            encrypted,
            has_headers: headers > 0,
            bytes,
        };
        let (_, after, _) = line(&rest[(end + END.len() as isize - 1) as usize..]);
        return Some((block, after));
    }
}

/// `bytes` in a block of `kind`, in lines of 64 characters.
pub(crate) fn encode(kind: &str, bytes: &[u8]) -> String {
    let mut out = format!("-----BEGIN {kind}-----\n");
    // 48 bytes are 64 characters.
    for chunk in bytes.chunks(48) {
        out.push_str(&base64::encode(base64::STANDARD, chunk, true));
        out.push('\n');
    }
    out.push_str(&format!("-----END {kind}-----\n"));
    out
}
