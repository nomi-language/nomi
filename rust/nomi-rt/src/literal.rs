//! How a String is written as Nomi source.

use crate::Halt;

/// `text` as the literal that reads back as it, `rt.StringLiteral`'s form.
///
/// The rules for what prints and how clusters join come with nomi-text.
/// Until then only text that needs none of them has a literal here.
pub fn string_literal(text: &str) -> Result<String, Halt> {
    let plain = |b: u8| (b' '..=b'~').contains(&b) && b != b'"' && b != b'\\';
    if !text.bytes().all(plain) {
        return Err(Halt::unsupported("string literal"));
    }
    // `${` would interpolate.
    Ok(format!("\"{}\"", text.replace("${", "\\${")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_text_has_a_literal() {
        assert_eq!(string_literal("a b$c{~"), Ok("\"a b$c{~\"".into()));
        assert_eq!(string_literal("$${x}"), Ok("\"$\\${x}\"".into()));
        for text in ["\"", "\\", "\n", "é", "\u{7f}"] {
            assert_eq!(
                string_literal(text),
                Err(Halt::unsupported("string literal"))
            );
        }
    }
}
