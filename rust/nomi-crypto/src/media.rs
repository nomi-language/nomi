//! Parameters of a `Content-Type` or `Content-Disposition`, as Go's
//! `mime.ParseMediaType` reads them. A header's value is bytes, and only its
//! names must be text.

use std::collections::BTreeMap;

type Parameters = BTreeMap<Vec<u8>, Vec<u8>>;

/// The parameters of `value`, or `None` when it is not a well formed `wanted`.
pub(crate) fn parameters(value: &[u8], wanted: &str) -> Option<Parameters> {
    let end = value.iter().position(|&byte| byte == b';');
    let (kind, mut rest) = value.split_at(end.unwrap_or(value.len()));
    if lower(kind)?.trim() != wanted {
        return None;
    }
    let mut plain = Parameters::new();
    // The pieces of RFC 2231's `name*`, `name*0` and `name*0*`, by name.
    let mut pieces: BTreeMap<Vec<u8>, Parameters> = BTreeMap::new();
    loop {
        rest = trim_start(rest);
        if rest.is_empty() {
            break;
        }
        let Some((name, value, after)) = parameter(rest) else {
            if rest.strip_prefix(b";").map(trim_start) == Some(&[]) {
                break;
            }
            return None;
        };
        let of = match name.iter().position(|&byte| byte == b'*') {
            Some(star) => pieces.entry(name[..star].to_vec()).or_default(),
            None => &mut plain,
        };
        if of.get(&name).is_some_and(|earlier| *earlier != value) {
            return None;
        }
        of.insert(name, value);
        rest = after;
    }
    for (name, pieces) in pieces {
        if let Some(value) = joined(&name, &pieces) {
            plain.insert(name, value);
        }
    }
    Some(plain)
}

/// A name's value from its pieces, or `None` when they say nothing.
fn joined(name: &[u8], pieces: &Parameters) -> Option<Vec<u8>> {
    let piece = |suffix: String| pieces.get(&[name, suffix.as_bytes()].concat());
    if let Some(whole) = piece("*".into()) {
        return decoded(whole);
    }
    let mut value = Vec::new();
    for index in 0.. {
        if let Some(text) = piece(format!("*{index}")) {
            value.extend_from_slice(text);
        } else if let Some(text) = piece(format!("*{index}*")) {
            // Only the first names a character set.
            let text = if index == 0 {
                decoded(text)
            } else {
                unescaped(text)
            };
            value.extend(text.unwrap_or_default());
        } else {
            return (index > 0).then_some(value);
        }
    }
    None
}

/// `charset'language'text`, for the two character sets Go takes.
fn decoded(value: &[u8]) -> Option<Vec<u8>> {
    let mut parts = value.splitn(3, |&byte| byte == b'\'');
    let charset = lower(parts.next()?)?;
    parts.next()?;
    let text = parts.next()?;
    matches!(&charset[..], "us-ascii" | "utf-8")
        .then(|| unescaped(text))
        .flatten()
}

/// `text` with each `%xx` as its byte, or `None` for a `%` that is not one.
fn unescaped(mut text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    while let Some((&byte, rest)) = text.split_first() {
        text = rest;
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let [high, low, rest @ ..] = rest else {
            return None;
        };
        let digit = |byte: &u8| char::from(*byte).to_digit(16);
        out.push((digit(high)? << 4 | digit(low)?) as u8);
        text = rest;
    }
    Some(out)
}

/// `; name=value` at the start of `text`, and what follows it.
fn parameter(text: &[u8]) -> Option<(Vec<u8>, Vec<u8>, &[u8])> {
    let text = trim_start(text.strip_prefix(b";")?);
    let (name, text) = token(text);
    if name.is_empty() {
        return None;
    }
    let text = trim_start(trim_start(text).strip_prefix(b"=")?);
    let (value, rest) = match text.strip_prefix(b"\"") {
        Some(text) => quoted(text)?,
        None => {
            let (value, rest) = token(text);
            if value.is_empty() {
                return None;
            }
            (value.to_vec(), rest)
        }
    };
    Some((name.to_ascii_lowercase(), value, rest))
}

/// A quoted string past its opening quote. A backslash before a character
/// that needs none is itself, as in a path a browser sends unescaped.
fn quoted(text: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut value = Vec::new();
    let mut at = 0;
    loop {
        match text.get(at)? {
            b'"' => return Some((value, &text[at + 1..])),
            b'\r' | b'\n' => return None,
            b'\\' if text.get(at + 1).is_some_and(|next| SPECIAL.contains(next)) => at += 1,
            _ => {}
        }
        value.push(text[at]);
        at += 1;
    }
}

const SPECIAL: &[u8] = b"()<>@,;:\\\"/[]?=";

fn token(text: &[u8]) -> (&[u8], &[u8]) {
    let is_token = |byte: &u8| byte.is_ascii_graphic() && !SPECIAL.contains(byte);
    let end = text.iter().position(|byte| !is_token(byte));
    text.split_at(end.unwrap_or(text.len()))
}

/// `text` in lower case, or `None` when it is not text. Two letters outside
/// ASCII have a lower case inside it.
fn lower(text: &[u8]) -> Option<String> {
    let lower = |c| match c {
        '\u{130}' => 'i',
        '\u{212a}' => 'k',
        c => c.to_ascii_lowercase(),
    };
    Some(std::str::from_utf8(text).ok()?.chars().map(lower).collect())
}

/// `text` without the white space it starts with, which is Unicode's.
fn trim_start(text: &[u8]) -> &[u8] {
    let whole = match std::str::from_utf8(text) {
        Ok(whole) => whole,
        Err(refusal) => std::str::from_utf8(&text[..refusal.valid_up_to()]).unwrap_or_default(),
    };
    &text[whole.len() - whole.trim_start().len()..]
}
