//! The bodies that end with `end`, read from the tokens alone: a file that is
//! being typed in may not parse.

use std::collections::BTreeMap;

use nomi_syntax::keyword::concurrent_head;
use nomi_syntax::token::{Token, TokenKind as T};

/// Each token that opens a body, with the token that closes it. A body that
/// nothing closes yet has none.
pub(crate) struct Bodies(BTreeMap<usize, Option<usize>>);

struct Open {
    at: usize,
    then: bool,
    interface: bool,
}

impl Bodies {
    pub fn new(tokens: &[Token]) -> Bodies {
        let mut spans = BTreeMap::new();
        let mut open: Vec<Open> = Vec::new();
        for at in 0..tokens.len() {
            if tokens[at].kind == T::End {
                if let Some(x) = open.pop() {
                    spans.insert(x.at, Some(at));
                }
                continue;
            }
            let around = open.last();
            if !opens(tokens, at, around) {
                continue;
            }
            spans.insert(at, None);
            open.push(Open {
                at,
                then: tokens[at].kind == T::Then,
                interface: tokens[at].kind == T::Interface,
            });
        }
        Bodies(spans)
    }

    /// The token that opens the innermost body around the token `at`.
    pub fn around(&self, at: usize) -> Option<usize> {
        let holds = |x: &(&usize, &Option<usize>)| x.1.is_none_or(|end| end >= at);
        self.0.range(..at).rev().find(holds).map(|x| *x.0)
    }

    /// The `end` of the body that the token `at` opens.
    pub fn end(&self, at: usize) -> Option<usize> {
        self.0.get(&at).copied().flatten()
    }
}

fn opens(tokens: &[Token], at: usize, around: Option<&Open>) -> bool {
    let token = &tokens[at];
    let line = token.pos.line;
    let next = tokens.get(at + 1);
    let ends_line = next
        .is_none_or(|x| matches!(x.kind, T::Newline | T::Comment | T::Eof) || x.pos.line > line);
    let before = at.checked_sub(1).map(|x| &tokens[x]);
    let starts_line =
        before.is_none_or(|x| x.pos.line < line || matches!(x.kind, T::Pub | T::Opaque));
    match token.kind {
        T::Case | T::Begin => true,
        T::Then => ends_line && before.is_none_or(|x| x.kind != T::Pipe),
        // The `else` of an `if` shares its `end`.
        T::Else => ends_line && !around.is_some_and(|x| x.then),
        T::Arrow => {
            let mut on_line = tokens[..at].iter().rev().take_while(|x| x.pos.line == line);
            ends_line && on_line.any(|x| x.kind == T::Fn)
        }
        T::Struct | T::Enum | T::Interface | T::Impl | T::Test => starts_line,
        // A function that an interface requires has no body.
        T::Fn => {
            starts_line
                && !around.is_some_and(|x| x.interface)
                && next.is_some_and(|x| x.kind == T::Ident)
                && matches!(tokens.get(at + 2), Some(x) if matches!(x.kind, T::LParen | T::Lt))
        }
        T::Import => ends_line,
        T::Ident if starts_line && concurrent_head(tokens, at).is_some() => true,
        T::Ident if starts_line && token.is_word("group") => {
            ends_line || next.is_some_and(|x| matches!(x.kind, T::StringLit | T::StringStart))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nomi_syntax::lexer::lex;

    #[test]
    fn a_body_is_the_innermost_that_no_end_closed() {
        let text = "fn f() -> Int\n  if a then\n    b\n  else\n    c\n  end\n  x\n";
        let tokens = lex(text.as_bytes());
        let bodies = Bodies::new(&tokens);
        let opener = |word: &str| {
            let at = tokens.iter().position(|x| x.text == word).expect("a word");
            bodies.around(at).map(|x| tokens[x].text.to_string())
        };
        assert_eq!(opener("c").as_deref(), Some("then"));
        assert_eq!(opener("x").as_deref(), Some("fn"));
    }
}
