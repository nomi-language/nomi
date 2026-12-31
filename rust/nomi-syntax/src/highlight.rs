//! Source in the colors of a terminal, as the lines under a diagnostic and in a
//! test's report are (internal/termcolor).

use nomi_text::color::{painted, BLUE, CYAN, DIM, GREEN, MAGENTA, YELLOW};

use crate::keyword::is_keyword;
use crate::lexer::lex;
use crate::token::TokenKind;

/// `text`, each of its lines read on its own.
pub fn source(text: &str) -> String {
    let lines: Vec<String> = text.split('\n').map(line).collect();
    lines.join("\n")
}

/// One line. What starts inside a string or a comment of a line above is read
/// as code.
pub fn line(text: &str) -> String {
    let mut out = String::new();
    let mut done = 0;
    for token in lex(text.as_bytes()) {
        let start = (token.pos.col as usize).saturating_sub(1);
        // A string's tokens after its first are in what was colored with it.
        if token.pos.line != 1 || start < done || start >= text.len() {
            continue;
        }
        let end = match is_string(token.kind) {
            true => string_end(text, start),
            false => token.finish().col as usize - 1,
        };
        let (Some(before), Some(of)) = (text.get(done..start), text.get(start..end)) else {
            continue;
        };
        out += before;
        out += &painted(color(token.kind), of);
        done = end;
    }
    out + text.get(done..).unwrap_or_default()
}

/// The code of a token's color, or "" for one that has none.
fn color(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::TypeIdent => CYAN,
        TokenKind::CodepointLit => GREEN,
        TokenKind::Int | TokenKind::Float | TokenKind::Decimal | TokenKind::Percent => YELLOW,
        TokenKind::Comment | TokenKind::DocComment => DIM,
        TokenKind::Ident => BLUE,
        _ if is_keyword(kind) => MAGENTA,
        _ if is_string(kind) => GREEN,
        _ => "",
    }
}

fn is_string(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::StringStart
            | TokenKind::StringPart
            | TokenKind::StringEnd
            | TokenKind::StringLit
            | TokenKind::TripleStringLit
            | TokenKind::TripleStringStart
            | TokenKind::TripleStringPart
            | TokenKind::TripleStringEnd
            | TokenKind::RawStringLit
            | TokenKind::RawTripleStringLit
            | TokenKind::TaggedStringLit
            | TokenKind::TaggedStringStart
            | TokenKind::TaggedTripleStringLit
            | TokenKind::TaggedTripleStringStart
            | TokenKind::RawTaggedStringLit
            | TokenKind::RawTaggedTripleStringLit
    )
}

/// Where the string that starts at `start` ends: after its closing quote, with
/// what it interpolates in it, or with the line.
fn string_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let is_name = |x: &u8| x.is_ascii_alphanumeric() || *x == b'_';
    let tag = bytes[start..].iter().take_while(|x| is_name(x)).count();
    let open = start + tag;
    let Some(&quote) = bytes.get(open) else {
        return text.len();
    };
    let ends = |mark: &str| {
        let from = open + mark.len();
        let end = text.get(from..).and_then(|x| x.find(mark));
        end.map_or(text.len(), |at| from + at + mark.len())
    };
    if quote == b'`' {
        return ends("`");
    }
    if text[open..].starts_with("\"\"\"") {
        return ends("\"\"\"");
    }
    let mut at = open + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each color as its first letter, in brackets.
    fn marked(text: &str) -> String {
        let mut out = line(text);
        for (code, mark) in [
            (BLUE, "[b "),
            (CYAN, "[c "),
            (DIM, "[d "),
            (GREEN, "[g "),
            (MAGENTA, "[m "),
            (YELLOW, "[y "),
            ("\x1b[0m", "]"),
        ] {
            out = out.replace(code, mark);
        }
        out
    }

    #[test]
    fn each_kind_of_token_has_its_color() {
        for (text, want) in [
            ("assert has_four", "[m assert] [b has_four]"),
            ("x: Int = 1.5d", "[b x]: [c Int] = [y 1.5d]"),
            ("25% // why é", "[y 25%] [d // why é]"),
            ("a /// doc é", "[b a] [d /// doc é]"),
            ("f('é')", "[b f]([g 'é'])"),
            (r#"p("é ${x} b", 1)"#, r#"[b p]([g "é ${x} b"], [y 1])"#),
            (r#"Sql"a \" b" + `r`"#, r#"[g Sql"a \" b"] + [g `r`]"#),
            (r#""""a "b" c""" is"#, r#"[g """a "b" c"""] [m is]"#),
            ("\"not closed", "\"not closed"),
            ("", ""),
        ] {
            assert_eq!(marked(text), want, "{text}");
        }
    }

    #[test]
    fn each_line_is_read_on_its_own() {
        assert_eq!(source("a\n\nb"), "\x1b[34ma\x1b[0m\n\n\x1b[34mb\x1b[0m");
    }

    #[test]
    fn no_text_loses_a_byte() {
        let pieces = [
            "\"", "\\", "é", "${", "}", "`", "'", "//", "a", "9", "\"\"\"",
        ];
        for i in 0..pieces.len().pow(4) {
            let at = |n: u32| pieces[i / pieces.len().pow(n) % pieces.len()];
            let text = [at(0), at(1), at(2), at(3)].concat();
            let mut plain = line(&text);
            for code in [BLUE, CYAN, DIM, GREEN, MAGENTA, YELLOW, "\x1b[0m"] {
                plain = plain.replace(code, "");
            }
            assert_eq!(plain, text);
        }
    }
}
