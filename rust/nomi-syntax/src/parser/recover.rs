//! Reading past an error: where the next statement or declaration starts.

use super::*;
use crate::keyword::{concurrent_head, is_visibility_modifier};

/// What an unclosed construct needs to close.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Brace,
    Paren,
    Bracket,
    /// A body after `then`, which `else` does not close.
    Then,
    /// Any other body, closed by `end`.
    Body,
}

impl Open {
    fn is_body(self) -> bool {
        matches!(self, Open::Then | Open::Body)
    }

    /// The bracket `kind` opens.
    fn by(kind: T) -> Option<Open> {
        match kind {
            T::LBrace => Some(Open::Brace),
            T::LParen => Some(Open::Paren),
            T::LBracket => Some(Open::Bracket),
            _ => None,
        }
    }

    /// The bracket `kind` closes.
    fn closed_by(kind: T) -> Option<Open> {
        match kind {
            T::RBrace => Some(Open::Brace),
            T::RParen => Some(Open::Paren),
            T::RBracket => Some(Open::Bracket),
            _ => None,
        }
    }
}

/// Whether `kind` is a word that starts a declaration.
fn starts_decl(kind: T) -> bool {
    matches!(
        kind,
        T::Fn
            | T::Type
            | T::Struct
            | T::Enum
            | T::TypeAlias
            | T::Subtype
            | T::Interface
            | T::Import
            | T::Extern
            | T::Export
            | T::Once
            | T::Test
    )
}

impl Parser<'_> {
    /// Passes over tokens up to the next declaration.
    pub(super) fn synchronize(&mut self) {
        while !self.at_end() && !self.at_decl() {
            self.pos += 1;
        }
    }

    fn at_decl(&self) -> bool {
        starts_decl(self.kind())
            || self.at_group_start()
            || is_visibility_modifier(self.peek(), self.peek_at(1))
    }

    /// Whether a declaration starts here at the first column, which ends a
    /// body whose `end` is missing.
    pub(super) fn at_column_one_decl(&self) -> bool {
        self.peek().pos.col == 1 && self.at_decl()
    }

    /// Passes over the rest of a statement whose tokens start at `from` and
    /// which could not be read, and answers a node that stands for it.
    pub(super) fn pass_over(&mut self, from: usize, failure: Failure) -> Node {
        self.recoveries += 1;
        let message = failure.to_string();
        let at = self.tokens.get(from).or(self.tokens.last());
        self.recovered
            .push(failure.at(at.map_or(Pos::default(), |t| t.pos)));

        // What the statement had opened where its error was.
        let mut open: Vec<Open> = Vec::new();
        for i in from..self.pos.min(self.tokens.len()) {
            let kind = self.tokens[i].kind;
            if let Some(b) = Open::by(kind) {
                open.push(b);
            } else if let Some(b) = Open::closed_by(kind) {
                open.pop_if(|top| *top == b);
            } else if kind == T::End {
                open.pop_if(|top| top.is_body());
            } else {
                open.extend(self.body_opened_at(i, &open));
            }
        }
        // How many of those are still open. A line's end closes a bracket
        // among them, since the error may be its missing closer.
        let mut carried = open.len();
        if self.pos == from && !self.at_end() {
            self.pos += 1;
        }
        while !self.at_end() {
            let kind = self.kind();
            if let Some(b) = Open::by(kind) {
                open.push(b);
            } else if kind == T::End || Open::closed_by(kind).is_some() {
                let top = open.last().copied();
                let in_body = top.is_some_and(Open::is_body);
                if kind == T::End && !in_body {
                    break;
                }
                if kind != T::End {
                    if in_body {
                        self.pos += 1;
                        continue;
                    }
                    if top != Open::closed_by(kind) {
                        break;
                    }
                }
                open.pop();
                carried = carried.min(open.len());
            } else if matches!(kind, T::Newline | T::Semicolon) {
                while carried > 0
                    && carried == open.len()
                    && open.pop_if(|top| !top.is_body()).is_some()
                {
                    carried -= 1;
                }
                if open.is_empty() {
                    self.pos += 1;
                    break;
                }
            } else {
                if open.is_empty() && (starts_decl(kind) || matches!(kind, T::Pub | T::Else)) {
                    break;
                }
                open.extend(self.body_opened_at(self.pos, &open));
            }
            self.pos += 1;
        }
        let mut span = self.token_span(from, self.pos);
        if let Some(next) = self.tokens.get(self.pos) {
            span.end = span.end.max(next.pos);
        }
        let node = ErrorNode {
            message: message.into(),
            end: span.end,
        };
        self.node(node, span.start)
    }

    /// The body token `i` opens, inside `open`.
    fn body_opened_at(&self, i: usize, open: &[Open]) -> Option<Open> {
        let t = &self.tokens[i];
        let next = self.tokens.get(i + 1);
        let ends_line = next.is_none_or(|n| {
            matches!(n.kind, T::Newline | T::Comment | T::Eof) || n.pos.line > t.pos.line
        });
        let opens = match t.kind {
            T::Case | T::Begin | T::Struct | T::Enum | T::Interface | T::Impl | T::Test => true,
            T::Then if ends_line => return Some(Open::Then),
            T::Else => ends_line && open.last() != Some(&Open::Then),
            T::Arrow => {
                let line = self.tokens[..i].iter().rev();
                ends_line
                    && line
                        .take_while(|b| b.pos.line == t.pos.line)
                        .any(|b| b.kind == T::Fn)
            }
            T::Ident => concurrent_head(self.tokens, i).is_some(),
            T::Fn => {
                self.kind_is(i + 1, T::Ident)
                    && (self.kind_is(i + 2, T::LParen) || self.kind_is(i + 2, T::Lt))
            }
            _ => false,
        };
        opens.then_some(Open::Body)
    }

    /// From the start of token `from` to the end of the one before `to`.
    pub(super) fn token_span(&self, from: usize, to: usize) -> Span {
        let from = from.min(self.tokens.len().saturating_sub(1));
        let to = to.max(from + 1).min(self.tokens.len());
        match self.tokens.get(from..to) {
            Some([first, .., last]) => Span {
                start: first.pos,
                end: body::plain_end(last),
            },
            Some([only]) => Span {
                start: only.pos,
                end: body::plain_end(only),
            },
            _ => Span::default(),
        }
    }
}
