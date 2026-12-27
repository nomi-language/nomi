//! std's `html/host`: text escaped for a page and read back from one
//! (rt/html.go, and Go's `html`).

use crate::text_tables::ENTITIES;

/// What stands for a URL whose scheme a page may not link to.
const UNSAFE_URL: &str = "about:invalid#unsafe-url";

/// The characters 0x80 to 0x9F name in a numeric reference: Windows-1252's.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '\u{2dc}', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            '\'' => out.push_str("&#39;"),
            '\0' => out.push(char::REPLACEMENT_CHARACTER),
            _ => out.push(c),
        }
    }
    out
}

/// A URL that is relative or of a scheme a page may link to.
pub(crate) fn filter_url(url: &str) -> &str {
    let Some((scheme, _)) = url.split_once(':') else {
        return url;
    };
    if scheme.contains(['/', '?', '#']) {
        return url;
    }
    match &crate::text::lowercase(scheme)[..] {
        "http" | "https" | "mailto" | "tel" => url,
        _ => UNSAFE_URL,
    }
}

/// Reads the character references of a page's text.
pub(crate) fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let read = match rest.strip_prefix("&#") {
            Some(number) => numeric_reference(number).map(|(c, length)| {
                out.push(c);
                2 + length
            }),
            None => named(&rest[1..]).map(|(text, length)| {
                out.push_str(text);
                1 + length
            }),
        };
        // What is no reference stays as it is.
        let read = read.unwrap_or_else(|| {
            out.push('&');
            1
        });
        rest = &rest[read..];
    }
    out + rest
}

/// The character a number after `&#` names, and how long the number is, with
/// the semicolon after it.
fn numeric_reference(text: &str) -> Option<(char, usize)> {
    let (prefix, radix) = if text.starts_with(['x', 'X']) {
        (1, 16)
    } else {
        (0, 10)
    };
    let digits = &text[prefix..];
    let end = digits.find(|c: char| !c.is_digit(radix));
    let digits = &digits[..end.unwrap_or(digits.len())];
    let length = prefix + digits.len();
    let length = length + usize::from(text[length..].starts_with(';'));
    // Go reads `&#1` as a number only with its semicolon.
    if digits.is_empty() || length < 2 {
        return None;
    }
    // Go counts in an int32 that wraps.
    let code = digits.chars().filter_map(|c| c.to_digit(radix));
    let code = code.fold(0, |code: u32, digit| {
        code.wrapping_mul(radix).wrapping_add(digit)
    });
    let c = match code {
        0 => char::REPLACEMENT_CHARACTER,
        0x80..=0x9f => WINDOWS_1252[code as usize - 0x80],
        _ => char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER),
    };
    Some((c, length))
}

/// The text the longest name at the front of `text` stands for, and the
/// name's length. Only the oldest names may go without a semicolon.
fn named(text: &str) -> Option<(&'static str, usize)> {
    const LONGEST_WITHOUT: usize = 6;
    let letters = text.find(|c: char| !c.is_ascii_alphanumeric());
    let letters = letters.unwrap_or(text.len());
    let whole = letters + usize::from(text[letters..].starts_with(';'));
    let shorter = (2..=(whole.saturating_sub(1)).min(LONGEST_WITHOUT)).rev();
    std::iter::once(whole).chain(shorter).find_map(|length| {
        let at = ENTITIES.binary_search_by_key(&&text[..length], |row| row.0);
        Some((ENTITIES[at.ok()?].1, length))
    })
}

/// What `&name;` stands for, when the whole of it is read.
pub(crate) fn named_reference(name: &str) -> Option<String> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let read = unescape(&format!("&{name};"));
    let unread = read
        .strip_suffix(';')
        .is_some_and(|read| read.ends_with(|c: char| c.is_ascii_alphanumeric()));
    (!unread).then_some(read)
}
