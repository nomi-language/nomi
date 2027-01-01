//! Whether a text that is typed a line at a time is whole yet.

use crate::keyword::{concurrent_head, default_body_follows, is_visibility_modifier};
use crate::lexer::{can_end_statement, lex, UNTERMINATED_RAW, UNTERMINATED_TRIPLE};
use crate::token::{Token, TokenKind as T};

/// Whether `source` needs no other line: no bracket, body or string is open,
/// and its last token can end a statement.
pub fn is_complete(source: &str) -> bool {
    let tokens = lex(source.as_bytes());
    let depth = tokens.iter().fold(0i64, |depth, t| match t.kind {
        T::LParen | T::LBracket | T::LBrace => depth + 1,
        T::RParen | T::RBracket | T::RBrace => depth - 1,
        _ => depth,
    });
    if depth > 0 || has_open_body(&tokens) {
        return false;
    }
    let is_said = |t: &&Token| {
        !matches!(
            t.kind,
            T::Eof | T::Newline | T::Comment | T::TestPrompt | T::BlankLine
        )
    };
    match tokens.iter().rev().find(is_said) {
        None => true,
        // Another malformed token is reported now.
        Some(t) if t.kind == T::Illegal => {
            ![UNTERMINATED_RAW, UNTERMINATED_TRIPLE].contains(&t.problem())
        }
        Some(t) => can_end_statement(t.kind),
    }
}

/// What opened a body that an `end` closes.
#[derive(Clone, Copy, PartialEq)]
enum Opener {
    Then,
    Interface,
    Other,
}

/// Whether the tokens open a body that they do not close.
fn has_open_body(tokens: &[Token]) -> bool {
    let mut open: Vec<Opener> = Vec::new();
    let kind = |i: usize| tokens.get(i).map(|t| t.kind);
    for (i, t) in tokens.iter().enumerate() {
        let line = t.pos.line;
        let next = tokens.get(i + 1);
        let ends_line = next.is_none_or(|n| {
            matches!(n.kind, T::Newline | T::Comment | T::Eof) || n.pos.line > line
        });
        let before = i.checked_sub(1).map(|i| &tokens[i]);
        let starts_line = before.is_none_or(|b| {
            b.pos.line < line || is_visibility_modifier(b, t) || b.kind == T::Opaque
        });
        match t.kind {
            T::End => {
                open.pop();
            }
            T::Case | T::Begin => open.push(Opener::Other),
            T::Then if ends_line && before.is_none_or(|b| b.kind != T::Pipe) => {
                open.push(Opener::Then);
            }
            T::Else if ends_line && open.last() != Some(&Opener::Then) => {
                open.push(Opener::Other);
            }
            T::Arrow if ends_line => {
                let mut same = tokens[..i].iter().rev().take_while(|x| x.pos.line == line);
                if same.any(|x| x.kind == T::Fn) {
                    open.push(Opener::Other);
                }
            }
            T::Interface if starts_line => open.push(Opener::Interface),
            T::Struct | T::Enum | T::Impl | T::Test if starts_line => open.push(Opener::Other),
            T::Fn => {
                let is_named = kind(i + 1) == Some(T::Ident);
                let is_named = is_named && matches!(kind(i + 2), Some(T::LParen | T::Lt));
                let has_body = match open.last() {
                    Some(Opener::Interface) => {
                        before.is_none_or(|b| !b.is_word("host")) && has_default_body(&tokens[i..])
                    }
                    _ => starts_line,
                };
                if is_named && has_body {
                    open.push(Opener::Other);
                }
            }
            T::Import if ends_line => open.push(Opener::Other),
            T::Ident if starts_line => {
                let is_group = t.is_word("group");
                let is_named = next.is_some_and(|n| {
                    n.pos.line == line && matches!(n.kind, T::StringLit | T::StringStart)
                });
                if concurrent_head(tokens, i).is_some() || is_group && (ends_line || is_named) {
                    open.push(Opener::Other);
                }
            }
            _ => {}
        }
    }
    !open.is_empty()
}

/// Whether the function of an interface that starts `tokens` has a body, as far
/// as it is typed.
fn has_default_body(tokens: &[Token]) -> bool {
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            T::LParen | T::LBracket | T::LBrace => depth += 1,
            T::RParen | T::RBracket | T::RBrace => depth -= 1,
            // A body with nothing in it, on the header's line.
            T::End if depth == 0 => return true,
            T::Newline | T::Comment if depth == 0 => {
                let rest = &tokens[i..];
                let is_end = |t: &&Token| matches!(t.kind, T::Newline | T::BlankLine);
                let next = rest.iter().find(|t| !is_end(t));
                // The header goes on with its `where`.
                if next.is_none_or(|t| t.kind != T::Where) {
                    return default_body_follows(rest);
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::is_complete;

    #[test]
    fn a_text_is_whole_once_all_it_opened_is_closed() {
        for whole in [
            "",
            "x = 1",
            "if a then b else c",
            "fn f() -> Int\n  1\nend",
            "interface I\n  fn f(self) -> Int\nend",
            "interface I\n  fn f(self) -> Int\n  fn g(self) -> Int\n    1\n  end\nend",
            "interface I\n  fn f(self) -> Int // one\n    1\n  end\n\n  fn g(self) -> Int\nend",
            "interface I\n  open fn f<T>(\n    x: T\n  ) -> Int\n  where T: Display\n    1\n  end\nend",
            "interface I\n  host fn f(self) -> Int\n  fn g(self) end\nend",
            "f(1,\n2)",
            "\"open",
            "x // note",
        ] {
            assert!(is_complete(whole), "{whole:?}");
        }
        for open in [
            "x =",
            "f(1,",
            "fn f() -> Int",
            "if a then",
            "if a then\n  1\nelse",
            "xs |> Iter.map(fn x ->",
            "struct P",
            "interface I\n  fn f(self) -> Int",
            "interface I\n  fn f(self) -> Int\n    1\n  end",
            "interface I\n  fn f(self) -> Int\n    if a then\n      1\n    end\n  end",
            "interface I\n  open fn f(x: T) -> Int\n  where T: Display\n    1\n  end",
            "import",
            "x = \"\"\"",
            "concurrent",
            "a +",
        ] {
            assert!(!is_complete(open), "{open:?}");
        }
    }
}
