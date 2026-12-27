//! UTF-8 decoding as Go's `unicode/utf8` does it: a byte that begins no valid
//! sequence is U+FFFD of width 1.

const INVALID: (char, usize) = (char::REPLACEMENT_CHARACTER, 1);

/// The first code point of `s` and its width in bytes, and U+FFFD of width 0
/// when `s` is empty (`utf8.DecodeRune`).
pub(crate) fn decode(s: &[u8]) -> (char, usize) {
    let Some(&lead) = s.first() else {
        return (char::REPLACEMENT_CHARACTER, 0);
    };
    // The range of the second byte is what rules out overlong forms,
    // surrogates and code points past U+10FFFF.
    let (width, bits, second) = match lead {
        0..=0x7F => return (char::from(lead), 1),
        0xC2..=0xDF => (2, lead & 0x1F, 0x80..=0xBF),
        0xE0 => (3, 0, 0xA0..=0xBF),
        0xED => (3, 0x0D, 0x80..=0x9F),
        0xE1..=0xEF => (3, lead & 0x0F, 0x80..=0xBF),
        0xF0 => (4, 0, 0x90..=0xBF),
        0xF1..=0xF3 => (4, lead & 0x07, 0x80..=0xBF),
        0xF4 => (4, 4, 0x80..=0x8F),
        _ => return INVALID,
    };
    let Some(tail) = s.get(1..width) else {
        return INVALID;
    };
    if !second.contains(&tail[0]) || tail[1..].iter().any(|b| b & 0xC0 != 0x80) {
        return INVALID;
    }
    let code = tail
        .iter()
        .fold(u32::from(bits), |code, b| code << 6 | u32::from(b & 0x3F));
    char::from_u32(code).map_or(INVALID, |c| (c, width))
}

/// The last code point of `s`, U+FFFD when `s` is empty or ends in no valid
/// sequence (`utf8.DecodeLastRune`).
pub(crate) fn decode_last(s: &[u8]) -> char {
    for width in 1..=s.len().min(4) {
        let end = &s[s.len() - width..];
        if end[0] & 0xC0 != 0x80 {
            let (c, decoded) = decode(end);
            return if decoded == width {
                c
            } else {
                char::REPLACEMENT_CHARACTER
            };
        }
    }
    char::REPLACEMENT_CHARACTER
}

/// The code points of `s` in order, each with its width in bytes.
pub(crate) fn chars(mut s: &[u8]) -> impl Iterator<Item = (char, usize)> + '_ {
    std::iter::from_fn(move || {
        if s.is_empty() {
            return None;
        }
        let (c, width) = decode(s);
        s = &s[width..];
        Some((c, width))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every two-, three- and four-byte string over the bytes at the edges of
    /// UTF-8's ranges decodes as `from_utf8` says it does.
    #[test]
    fn decodes_what_from_utf8_accepts() {
        let edges = [
            0x00, 0x7F, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0, 0xC1, 0xC2, 0xDF, 0xE0, 0xE1,
            0xEC, 0xED, 0xEE, 0xEF, 0xF0, 0xF1, 0xF3, 0xF4, 0xF5, 0xFF,
        ];
        let check = |s: &[u8]| {
            let want = (1..=s.len())
                .find_map(|n| {
                    let c = std::str::from_utf8(&s[..n]).ok()?.chars().next()?;
                    Some((c, n))
                })
                .unwrap_or(INVALID);
            assert_eq!(decode(s), want, "{s:x?}");
            let want = (1..=s.len())
                .find_map(|n| {
                    std::str::from_utf8(&s[s.len() - n..])
                        .ok()?
                        .chars()
                        .next_back()
                })
                .unwrap_or(char::REPLACEMENT_CHARACTER);
            assert_eq!(decode_last(s), want, "last of {s:x?}");
        };
        let mut checked = 0;
        for a in edges {
            for b in edges {
                check(&[a, b]);
                for c in edges {
                    check(&[a, b, c]);
                    for d in edges {
                        check(&[a, b, c, d]);
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 24usize.pow(4));
        assert_eq!(decode(b""), (char::REPLACEMENT_CHARACTER, 0));
        assert_eq!(decode_last(b""), char::REPLACEMENT_CHARACTER);
    }
}
