//! Base64 as Go's `encoding/base64` reads and writes it with padding, over
//! any alphabet: PEM's is the standard one, and bcrypt has its own.

pub(crate) const STANDARD: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `src` decoded, or the offset it stops being base64 at. Line ends are
/// skipped wherever they are, and bits past the last whole byte are ignored.
pub(crate) fn decode(alphabet: &[u8; 64], src: &[u8]) -> Result<Vec<u8>, usize> {
    let line_end = |at: usize| matches!(src.get(at), Some(b'\n' | b'\r'));
    let mut out = Vec::with_capacity(src.len() / 4 * 3);
    let mut at = 0;
    while at < src.len() {
        let mut held = 0u32;
        let mut digits = 0;
        while digits < 4 {
            let Some(&byte) = src.get(at) else {
                if digits == 0 {
                    return Ok(out);
                }
                return Err(at - digits);
            };
            at += 1;
            if let Some(value) = alphabet.iter().position(|&c| c == byte) {
                held = held << 6 | value as u32;
                digits += 1;
                continue;
            }
            if matches!(byte, b'\n' | b'\r') {
                continue;
            }
            if byte != b'=' || digits < 2 {
                return Err(at - 1);
            }
            if digits == 2 {
                // The second of two is still to come.
                while line_end(at) {
                    at += 1;
                }
                match src.get(at) {
                    None => return Err(src.len()),
                    Some(b'=') => at += 1,
                    Some(_) => return Err(at - 1),
                }
            }
            while line_end(at) {
                at += 1;
            }
            if at < src.len() {
                return Err(at);
            }
            held <<= 6 * (4 - digits) as u32;
            out.extend_from_slice(&held.to_be_bytes()[1..digits]);
            return Ok(out);
        }
        out.extend_from_slice(&held.to_be_bytes()[1..]);
    }
    Ok(out)
}

/// `src` encoded, with padding when `padded`.
pub(crate) fn encode(alphabet: &[u8; 64], src: &[u8], padded: bool) -> String {
    let mut out = String::with_capacity(src.len().div_ceil(3) * 4);
    for chunk in src.chunks(3) {
        let mut held = [0u8; 4];
        held[1..=chunk.len()].copy_from_slice(chunk);
        let held = u32::from_be_bytes(held);
        for digit in 0..4 {
            if digit <= chunk.len() {
                let value = held >> (18 - 6 * digit) & 63;
                out.push(char::from(alphabet[value as usize]));
            } else if padded {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_as_go_does() {
        let cases: [(&str, Result<&str, usize>); 12] = [
            ("", Ok("")),
            ("YWJj", Ok("abc")),
            ("YWI=", Ok("ab")),
            ("Y\nQ=\r=\n", Ok("a")),
            ("YR==", Ok("a")),
            ("YWJ", Err(0)),
            ("YWJjY", Err(4)),
            ("YQ=", Err(3)),
            ("YQ=x", Err(2)),
            ("YWI=x", Err(4)),
            ("Y===", Err(1)),
            ("YW*j", Err(2)),
        ];
        for (src, want) in cases {
            let want = want.map(|text| text.as_bytes().to_vec());
            assert_eq!(decode(STANDARD, src.as_bytes()), want, "{src:?}");
        }
    }

    #[test]
    fn encodes() {
        assert_eq!(encode(STANDARD, b"a", true), "YQ==");
        assert_eq!(encode(STANDARD, b"ab", true), "YWI=");
        assert_eq!(encode(STANDARD, b"ab", false), "YWI");
        assert_eq!(encode(STANDARD, b"abc", true), "YWJj");
    }
}
