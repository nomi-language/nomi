//! What the escapes of a string and of a codepoint literal stand for.

use nomi_text::literal::string_literal_body;

/// The code point `\u{hex}` names, or what is wrong with it.
pub fn decode_unicode_escape(hex: &str) -> Result<char, String> {
    let invalid = |why: &str| Err(format!("invalid \\u{{...}} code point: {hex}; {why}"));
    let digits = "a \\u{...} escape takes 1 to 6 hex digits";
    if hex.is_empty() || hex.len() > 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return invalid(digits);
    }
    match u32::from_str_radix(hex, 16) {
        Err(_) => invalid(digits),
        Ok(n) if n > 0x10FFFF => invalid("the largest code point is 10FFFF"),
        Ok(n) => match char::from_u32(n) {
            Some(c) => Ok(c),
            None => invalid("D800 to DFFF are surrogates, not Unicode scalar values"),
        },
    }
}

/// What the one-letter escapes of a codepoint literal stand for.
const CODEPOINT_ESCAPES: [(char, char); 5] = [
    ('n', '\n'),
    ('r', '\r'),
    ('t', '\t'),
    ('\\', '\\'),
    ('\'', '\''),
];

/// The character of a codepoint literal whose text between the quotes is
/// `body`, or what is wrong with it.
pub fn decode_codepoint(body: &str) -> Result<char, String> {
    if body.is_empty() {
        return Err(
            "empty codepoint literal ''; a codepoint literal holds exactly one ASCII character"
                .into(),
        );
    }
    let mut decoded = String::new();
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if c != '\\' {
            if c < ' ' || c == '\u{7F}' {
                return Err(format!(
                    "codepoint literal holds control character U+{:04X} written directly; write it as the escape '{}'",
                    c as u32,
                    encode_codepoint(c)
                ));
            }
            decoded.push(c);
            continue;
        }
        let Some(escape) = rest.chars().next() else {
            return Err("unterminated codepoint literal; close it with '".into());
        };
        rest = &rest[escape.len_utf8()..];
        if escape == 'u' {
            let Some(hex) = rest.strip_prefix('{') else {
                return Err("\\u escape requires braces, e.g. \\u{41}".into());
            };
            let Some((hex, after)) = hex.split_once('}') else {
                return Err("unterminated \\u{...} escape".into());
            };
            decoded.push(decode_unicode_escape(hex)?);
            rest = after;
        } else if let Some(&(_, c)) = CODEPOINT_ESCAPES.iter().find(|(e, _)| *e == escape) {
            decoded.push(c);
        } else if escape == '"' {
            return Err(
                "invalid escape \\\" in codepoint literal; write '\"' without a backslash".into(),
            );
        } else {
            return Err(format!(
                "invalid escape \\{escape} in codepoint literal; the escapes are \\n, \\r, \\t, \\\\, \\' and \\u{{...}}"
            ));
        }
    }
    let as_string = || string_literal_body(decoded.as_bytes());
    if let Some(c) = decoded.chars().find(|c| !c.is_ascii()) {
        return Err(format!(
            "codepoint literal '{body}' is U+{:04X}, not ASCII: a codepoint literal is ASCII only (U+0000–U+007F); write \"{}\" as a string, or use Int.to_codepoint for another scalar value",
            c as u32,
            as_string()
        ));
    }
    let mut chars = decoded.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c),
        _ => Err(format!(
            "codepoint literal '{body}' holds more than one character; write \"{}\" as a string",
            as_string()
        )),
    }
}

/// `c` as a codepoint literal writes it between its quotes.
fn encode_codepoint(c: char) -> String {
    match CODEPOINT_ESCAPES.iter().find(|(_, value)| *value == c) {
        Some((escape, _)) => format!("\\{escape}"),
        None => format!("\\u{{{:X}}}", c as u32),
    }
}
