//! A String written as Nomi source, and read back (rt/stringliteral.go).

use crate::codepoint::{is_letter, is_mark, is_other_symbol, is_print};
use crate::grapheme::graphemes;
use crate::utf8;

/// The single-character escapes: the character after the backslash and the
/// one it stands for. `\u{HEX}` is not one, and `\$` is an escape only before
/// `{`.
const ESCAPES: [(u8, char); 5] = [
    (b'n', '\n'),
    (b'r', '\r'),
    (b't', '\t'),
    (b'\\', '\\'),
    (b'"', '"'),
];

/// What a backslash and `after` stand for, when they are a single-character
/// escape.
pub fn decode_escape(after: u8) -> Option<char> {
    let found = ESCAPES.iter().find(|&&(letter, _)| letter == after)?;
    Some(found.1)
}

/// `s` as a Nomi string literal that reads back as `s`: in quotes, with
/// `\n`, `\r`, `\t`, `\\` and `\"` escaped, `${` written `\${`, and
/// `\u{...}` for a code point that shows nothing. The joiners, selectors and
/// tags inside an emoji pass through, and so does a zero-width joiner or
/// non-joiner between two letters of a script that uses them. It is
/// `String.to_literal` and a String's Debug.
pub fn string_literal(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    write_body(&mut out, s, true);
    out.push('"');
    out
}

/// [`string_literal`] without the quotes and without the `${` rule, for a
/// writer that places the text inside a literal it is building.
pub fn string_literal_body(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    write_body(&mut out, s, false);
    out
}

fn write_body(out: &mut String, s: &[u8], openers: bool) {
    let mut start = 0;
    let mut cluster: Vec<char> = Vec::new();
    for bytes in graphemes(s) {
        cluster.clear();
        cluster.extend(utf8::chars(bytes).map(|(c, _)| c));
        // Go steps over a code point by the width it encodes to, which for
        // the U+FFFD of an invalid byte is 3. After one, `at` is past the
        // code point it stands for until the cluster ends.
        let mut at = start;
        for (k, &c) in cluster.iter().enumerate() {
            let after = at + c.len_utf8();
            if let Some(&(letter, _)) = ESCAPES.iter().find(|&&(_, stands_for)| stands_for == c) {
                out.push('\\');
                out.push(char::from(letter));
            } else if c == '$' && openers && s.get(after) == Some(&b'{') {
                out.push_str("\\$");
            } else if (is_print(c) && !is_variation_selector(c))
                || (k > 0 && part_of_emoji(&cluster, k))
                || (matches!(c, '\u{200C}' | '\u{200D}') && joins_script(s, at, after))
            {
                out.push(c);
            } else {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
            }
            at = after;
        }
        start += bytes.len();
    }
}

/// Whether `cluster[k]`, which shows nothing of its own and is not the first
/// of its cluster, belongs to an emoji: a variation selector after a symbol
/// or before a keycap's U+20E3, a tag after a symbol, or anything else
/// between a symbol and a later code point of the cluster.
fn part_of_emoji(cluster: &[char], k: usize) -> bool {
    let symbol = is_other_symbol(cluster[0]);
    match cluster[k] {
        c if is_variation_selector(c) => symbol || cluster.get(k + 1) == Some(&'\u{20E3}'),
        '\u{E0020}'..='\u{E007F}' => symbol,
        _ => symbol && k + 1 < cluster.len(),
    }
}

/// Whether the joiner at `s[at..after]` is between two non-ASCII letters or
/// marks. It reads the neighbors from `s`, since a cluster ends after the
/// joiner.
///
/// After an invalid byte in the joiner's cluster (`write_body`) the offsets
/// may be past the end of `s`, where the Go code panics. Here nothing is
/// joined there.
fn joins_script(s: &[u8], at: usize, after: usize) -> bool {
    match (s.get(..at), s.get(after..)) {
        (Some(before), Some(after)) => {
            is_script_letter(utf8::decode_last(before)) && is_script_letter(utf8::decode(after).0)
        }
        _ => false,
    }
}

fn is_script_letter(c: char) -> bool {
    !c.is_ascii() && (is_letter(c) || is_mark(c))
}

/// A mark that shows nothing of its own and that `is_print` accepts.
fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// The String a text that [`string_literal`] wrote reads back as, or `None`
/// when `text` is not one. It reads the escapes `string_literal` writes and
/// no others.
pub fn unquote_string_literal(text: &[u8]) -> Option<Vec<u8>> {
    let mut rest = text.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    let mut out = Vec::with_capacity(rest.len());
    while let Some((&b, tail)) = rest.split_first() {
        rest = tail;
        match b {
            b'"' => return None,
            b'\\' => {
                let (c, tail) = unescape(rest)?;
                out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                rest = tail;
            }
            _ => out.push(b),
        }
    }
    Some(out)
}

/// The code point an escape stands for, and the text after it. `s` begins
/// after the backslash.
fn unescape(s: &[u8]) -> Option<(char, &[u8])> {
    let (&after, tail) = s.split_first()?;
    if let Some(c) = decode_escape(after) {
        return Some((c, tail));
    }
    match after {
        b'$' if tail.starts_with(b"{") => Some(('$', tail)),
        b'u' => {
            let tail = tail.strip_prefix(b"{")?;
            let end = tail.iter().position(|&b| b == b'}')?;
            let digits = &tail[..end];
            if !(1..=6).contains(&end) || !digits.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let code = u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
            Some((char::from_u32(code)?, &tail[end + 1..]))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of rt/stringliteral_test.go, each also read back.
    #[test]
    fn escapes_what_would_not_read_back() {
        let cases = [
            ("a\nb", "\"a\\nb\""),
            ("a\tb", "\"a\\tb\""),
            ("a\rb", "\"a\\rb\""),
            ("a\\b", "\"a\\\\b\""),
            ("say \"hi\"", "\"say \\\"hi\\\"\""),
            ("${x}", "\"\\${x}\""),
            ("$5 and {", "\"$5 and {\""),
            ("$", "\"$\""),
            ("\u{0}", "\"\\u{0}\""),
            ("\u{7f}", "\"\\u{7f}\""),
            ("\u{0}\u{1f}\u{7f}", "\"\\u{0}\\u{1f}\\u{7f}\""),
            ("żółw", "\"żółw\""),
            ("🐢", "\"🐢\""),
            ("\\\u{301}", "\"\\\\\u{301}\""),
            ("👩\u{200d}💻", "\"👩\u{200d}💻\""),
            ("👨\u{200d}👩\u{200d}👧", "\"👨\u{200d}👩\u{200d}👧\""),
            ("❤\u{fe0f}", "\"❤\u{fe0f}\""),
            ("☺\u{fe0e}", "\"☺\u{fe0e}\""),
            ("👍🏽", "\"👍🏽\""),
            ("🇵🇱", "\"🇵🇱\""),
            (
                "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
                "\"🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}\"",
            ),
            ("e\u{301}", "\"e\u{301}\""),
            ("a\u{200d}b", "\"a\\u{200d}b\""),
            ("\u{200d}👩", "\"\\u{200d}👩\""),
            ("👩\u{200d}", "\"👩\\u{200d}\""),
            ("1\u{fe0f}\u{20e3}", "\"1\u{fe0f}\u{20e3}\""),
            ("\u{fe0f}", "\"\\u{fe0f}\""),
            ("a\u{fe0f}b", "\"a\\u{fe0f}b\""),
            ("漢\u{e0100}", "\"漢\\u{e0100}\""),
            ("क\u{94d}\u{200d}ष", "\"क\u{94d}\u{200d}ष\""),
            (
                "അവന\u{d4d}\u{200d}റ\u{d46}",
                "\"അവന\u{d4d}\u{200d}റ\u{d46}\"",
            ),
            ("می\u{200c}خواهم", "\"می\u{200c}خواهم\""),
            ("نامه\u{200c}ها", "\"نامه\u{200c}ها\""),
            ("क\u{200c}ष", "\"क\u{200c}ष\""),
            ("a\u{200c}b", "\"a\\u{200c}b\""),
            ("क\u{200d}b", "\"क\\u{200d}b\""),
            ("\u{200d}क", "\"\\u{200d}क\""),
            ("क\u{94d}\u{200d}", "\"क\u{94d}\\u{200d}\""),
            ("ന\u{d4d}\u{200d}", "\"ന\u{d4d}\\u{200d}\""),
            ("क \u{200d}ष", "\"क \\u{200d}ष\""),
            ("क\u{200d} ष", "\"क\\u{200d} ष\""),
            ("ی\u{200c}.خ", "\"ی\\u{200c}.خ\""),
            ("क\u{200d}\u{200d}ष", "\"क\\u{200d}\\u{200d}ष\""),
            ("ی\u{200c}\u{200c}خ", "\"ی\\u{200c}\\u{200c}خ\""),
            ("USD\u{a0}5.00", "\"USD\\u{a0}5.00\""),
            ("3:45\u{202f}PM", "\"3:45\\u{202f}PM\""),
            ("\r\n", "\"\\r\\n\""),
            ("", "\"\""),
        ];
        for (s, want) in cases {
            assert_eq!(string_literal(s.as_bytes()), want, "{s:?}");
            assert_eq!(
                unquote_string_literal(want.as_bytes()).as_deref(),
                Some(s.as_bytes()),
                "{want}"
            );
        }
    }

    #[test]
    fn a_body_leaves_interpolation_openers_to_the_writer() {
        assert_eq!(string_literal_body(b"a\n${b}"), r"a\n${b}");
    }

    #[test]
    fn unquote_refuses_what_string_literal_does_not_write() {
        for text in [
            r#"ok"#,
            r#"""#,
            r#""a"b""#,
            r#""a\""#,
            r#""\q""#,
            r#""\$x""#,
            r#""\u{}""#,
            r#""\u{d800}""#,
            r#""\u{110000}""#,
            r#""\u{d""#,
            r#""\u{+1}""#,
        ] {
            assert_eq!(unquote_string_literal(text.as_bytes()), None, "{text}");
        }
    }

    /// Where the Go code panics: a joiner that ends the cluster of an invalid
    /// byte, with fewer than two bytes after it.
    #[test]
    fn a_joiner_after_an_invalid_byte_stays_escaped() {
        assert_eq!(string_literal(b"\xff\xe2\x80\x8d"), "\"\u{fffd}\\u{200d}\"");
    }
}
