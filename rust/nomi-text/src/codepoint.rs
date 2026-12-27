//! `Codepoint` and its classifiers (rt/codepoint.go). A `Codepoint` is a
//! Unicode scalar value, so it is a `char`, and `Codepoint.to_string` is
//! `char::to_string`.
//!
//! The classifiers answer from the tables of Go's `unicode` package, not from
//! `char`'s methods, whose Unicode version is the Rust toolchain's.

use crate::tables;
use crate::utf8;

/// `Int.to_codepoint`: the scalar value `n`, and `None` for a surrogate or a
/// number outside 0 through 0x10FFFF. An `Int` past `i64` is out of range too.
pub fn from_int(n: i64) -> Option<char> {
    u32::try_from(n).ok().and_then(char::from_u32)
}

/// `String.to_codepoints`: the scalar values of `s` in order, U+FFFD for each
/// byte that is no part of a UTF-8 sequence.
pub fn codepoints(s: &[u8]) -> impl Iterator<Item = char> + '_ {
    utf8::chars(s).map(|(c, _)| c)
}

fn within(table: &[(u32, u32)], c: char) -> bool {
    let c = u32::from(c);
    let at = table.partition_point(|&(_, last)| last < c);
    table.get(at).is_some_and(|&(first, _)| first <= c)
}

macro_rules! classifiers {
    ($($(#[$doc:meta])* $name:ident: $table:ident;)*) => {
        $($(#[$doc])* pub fn $name(c: char) -> bool {
            within(tables::$table, c)
        })*
    };
}

classifiers! {
    /// `Codepoint.letter?`: general category L.
    is_letter: LETTER;
    /// `Codepoint.whitespace?`: the White_Space property.
    is_white_space: WHITE_SPACE;
    /// `Codepoint.upper?`: general category Lu.
    is_upper: UPPER;
    /// `Codepoint.lower?`: general category Ll.
    is_lower: LOWER;
    /// `Codepoint.title?`: general category Lt.
    is_title: TITLE;
    /// `Codepoint.mark?`: general category M.
    is_mark: MARK;
    /// `Codepoint.number?`: general category N.
    is_number: NUMBER;
    /// General category Nd (Go's `unicode.IsDigit`).
    is_decimal_digit: DECIMAL_DIGIT;
    /// `Codepoint.punctuation?`: general category P.
    is_punctuation: PUNCTUATION;
    /// `Codepoint.symbol?`: general category S.
    is_symbol: SYMBOL;
    /// `Codepoint.separator?`: general category Z.
    is_separator: SEPARATOR;
    /// `Codepoint.control?`: general category Cc.
    is_control: CONTROL;
}

/// General category So, which most emoji have (Go's `unicode.So`).
pub(crate) fn is_other_symbol(c: char) -> bool {
    within(tables::SYMBOL_OTHER, c)
}

/// Go's `unicode.IsPrint`: a letter, mark, number, punctuation or symbol, or
/// the ASCII space.
pub(crate) fn is_print(c: char) -> bool {
    within(tables::PRINT, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of rt/codepoint_cells_test.go.
    #[test]
    fn codepoints_decode_scalars_and_invalid_utf8() {
        let cases: [(&[u8], &[u32]); 4] = [
            (b"", &[]),
            ("\0é\u{10ffff}".as_bytes(), &[0, 233, 1114111]),
            (
                "e\u{301}👩\u{200d}💻".as_bytes(),
                &[101, 769, 128105, 8205, 128187],
            ),
            (
                b"a\xff\xc0\xaf\xe2\x82",
                &[97, 65533, 65533, 65533, 65533, 65533],
            ),
        ];
        for (s, want) in cases {
            let got: Vec<u32> = codepoints(s).map(u32::from).collect();
            assert_eq!(got, want, "{s:x?}");
        }
    }

    #[test]
    fn from_int_refuses_what_is_no_scalar_value() {
        for n in [0, 0xD7FF, 0xE000, 0x10FFFF] {
            assert_eq!(from_int(n).map(|c| i64::from(u32::from(c))), Some(n));
        }
        for n in [i64::MIN, -1, 0xD800, 0xDFFF, 0x110000, 1 << 32, i64::MAX] {
            assert_eq!(from_int(n), None, "{n:#x}");
        }
    }

    /// The code points rt/codepoint.go's comments name.
    #[test]
    fn title_case_and_other_case_are_not_upper_or_lower() {
        assert!(is_title('ǅ') && !is_upper('ǅ') && !is_lower('ǅ'));
        assert!(!is_upper('Ⅰ') && !is_lower('ª'));
    }
}
