//! Text in quotes as Go's `%q` writes it, which the host functions' error
//! texts have (`strconv.Quote` and `strconv.QuoteRune`).

use crate::codepoint::is_print;
use crate::utf8;

/// `s` in double quotes. A byte that is no part of a UTF-8 sequence is
/// `\x` and its two digits.
pub fn quote(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut at = 0;
    for (c, width) in utf8::chars(s) {
        if c == char::REPLACEMENT_CHARACTER && width == 1 {
            out.push_str(&format!("\\x{:02x}", s[at]));
        } else {
            write_char(&mut out, c, '"');
        }
        at += width;
    }
    out.push('"');
    out
}

/// `c` in single quotes.
pub fn quote_char(c: char) -> String {
    let mut out = String::from("'");
    write_char(&mut out, c, '\'');
    out.push('\'');
    out
}

fn write_char(out: &mut String, c: char, quote: char) {
    let code = u32::from(c);
    match c {
        '\u{7}' => out.push_str("\\a"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\u{b}' => out.push_str("\\v"),
        c if c == quote || c == '\\' => out.extend(['\\', c]),
        c if is_print(c) => out.push(c),
        c if c < ' ' || c == '\u{7f}' => out.push_str(&format!("\\x{code:02x}")),
        c if code < 0x10000 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
        _ => out.push_str(&format!("\\U{code:08x}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_as_go_does() {
        let cases: [(&[u8], &str); 6] = [
            (b"", r#""""#),
            (b"a\"b\\'", r#""a\"b\\'""#),
            (b"\x07\x08\x0c\n\r\t\x0b", r#""\a\b\f\n\r\t\v""#),
            (b"\x00\x7f\xff\xe2\x82", r#""\x00\x7f\xff\xe2\x82""#),
            ("é😀\u{fffd}".as_bytes(), "\"é😀\u{fffd}\""),
            (
                "\u{a0}\u{200e}\u{e0001}".as_bytes(),
                r#""\u00a0\u200e\U000e0001""#,
            ),
        ];
        for (s, want) in cases {
            assert_eq!(quote(s), want, "{s:x?}");
        }
        assert_eq!(quote_char('\''), r"'\''");
        assert_eq!(quote_char('"'), "'\"'");
    }
}
