//! The words of messages several parsing functions share.

use super::*;
use crate::keyword::keyword;
use crate::lexer::text_is_value;

/// `t` as a message names it.
pub(super) fn shown(t: &Token) -> String {
    let what = match t.kind {
        T::Eof => "the end of the file",
        T::Newline => "a line break",
        T::BlankLine => "a blank line",
        T::Comment | T::DocComment | T::TestPrompt => "a comment",
        T::StringLit
        | T::StringStart
        | T::StringPart
        | T::StringEnd
        | T::TripleStringLit
        | T::TripleStringStart
        | T::TripleStringPart
        | T::TripleStringEnd
        | T::RawStringLit
        | T::RawTripleStringLit
        | T::TaggedStringLit
        | T::TaggedStringStart
        | T::TaggedTripleStringLit
        | T::TaggedTripleStringStart
        | T::RawTaggedStringLit
        | T::RawTaggedTripleStringLit => "a string",
        T::CodepointLit => return format!("`'{}'`", t.text),
        T::Illegal => match t.problem().split_once(';') {
            Some((what, _)) if what.starts_with("unterminated ") => return format!("an {what}"),
            _ if t.text.is_empty() || t.text == t.problem() => "malformed text",
            _ => "",
        },
        _ => "",
    };
    if !what.is_empty() {
        what.to_string()
    } else if t.text.is_empty() {
        t.kind.name().to_lowercase()
    } else {
        format!("`{}`", t.text)
    }
}

/// The error for a token that has no place in `whereabouts`, with `shape`
/// after it, which says what does.
pub(super) fn unexpected_in<X>(t: &Token, whereabouts: &str, shape: &str) -> Parsed<X> {
    refused(
        t,
        format!("unexpected {} in {whereabouts}{shape}", shown(t)),
    )
}

/// The error `message` at `t`, or the lexer's own for an illegal token.
pub(super) fn refused<X>(t: &Token, message: impl Into<String>) -> Parsed<X> {
    if t.kind == T::Illegal && !t.problem().is_empty() {
        return Err(problem(t).into());
    }
    fail(t.pos, message)
}

/// The lexer's own error for an illegal token.
pub(super) fn problem(t: &Token) -> ParseError {
    ParseError::new(t.pos, t.problem()).code(t.code())
}

/// Whether `kind` is an operator that stands between two operands only.
pub(super) fn is_binary_only(kind: T) -> bool {
    matches!(
        kind,
        T::EqEq
            | T::BangEq
            | T::Lt
            | T::Gt
            | T::LtEq
            | T::GtEq
            | T::And
            | T::Or
            | T::Is
            | T::In
            | T::Plus
            | T::Star
            | T::Slash
            | T::BitAnd
            | T::BitOr
            | T::BitXor
            | T::Shl
    )
}

/// Whether an operand can end with a `kind`.
pub(super) fn ends_operand(kind: T) -> bool {
    matches!(
        kind,
        T::Int
            | T::Float
            | T::Decimal
            | T::Percent
            | T::CodepointLit
            | T::StringLit
            | T::StringEnd
            | T::TripleStringLit
            | T::TripleStringEnd
            | T::RawStringLit
            | T::RawTripleStringLit
            | T::TaggedStringLit
            | T::TaggedTripleStringLit
            | T::RawTaggedStringLit
            | T::RawTaggedTripleStringLit
            | T::Ident
            | T::TypeIdent
            | T::SelfKw
            | T::RParen
            | T::RBracket
            | T::RBrace
    )
}

pub(super) fn remainder(t: &Token) -> ParseError {
    ParseError::new(t.pos, "`%` is not an operator: write `Int.remainder(a, b)`, or `Int.modulo(a, b)` for a result that takes the divisor's sign")
        .hint("a Float's and a Decimal's are `Float.remainder(a, b)` and `Decimal.remainder(a, b)`")
}

/// The error for a reserved word where `role` takes a name.
pub(super) fn keyword_as_name(t: &Token, role: &str) -> Parsed<()> {
    // A string whose value is a reserved word is refused as one.
    let is_name = matches!(t.kind, T::Ident | T::TypeIdent);
    match keyword(&t.text).filter(|_| !is_name) {
        None => Ok(()),
        Some(k) => fail(
            t.pos,
            format!(
                "`{}` is a keyword ({}), so it can't name {role}; name it something else, such as `{}`",
                t.text, k.purpose, k.instead
            ),
        ),
    }
}

impl<'t> Parser<'t> {
    /// The error for `t`, the next token, where an expression starts.
    pub(super) fn unexpected<X>(&self, t: &Token) -> Parsed<X> {
        if t.kind == T::PercentSign {
            return Err(remainder(t).into());
        }
        if !is_binary_only(t.kind) {
            return fail(t.pos, format!("unexpected {}", shown(t)));
        }
        let op = &t.text;
        if self
            .previous_significant(self.pos)
            .is_some_and(|b| b.pos.line < t.pos.line && ends_operand(b.kind))
        {
            return Err(ParseError::new(
                t.pos,
                format!(
                    "`{op}` cannot start a line: the line break ended the expression before it"
                ),
            )
            .hint(format!("put `{op}` at the end of the previous line, so the expression continues onto this one"))
            .into());
        }
        fail(t.pos, format!("`{op}` needs an operand before it"))
    }

    /// The last token before `i` that is no comment and no line's end.
    pub(super) fn previous_significant(&self, i: usize) -> Option<&'t Token<'t>> {
        self.tokens[..i.min(self.tokens.len())].iter().rfind(|t| {
            !matches!(
                t.kind,
                T::Newline | T::BlankLine | T::Comment | T::DocComment | T::TestPrompt
            )
        })
    }

    /// The source text of the tokens from `from` up to `to`, or `fallback`
    /// when it is over several lines or holds an escape.
    pub(super) fn tokens_text(&self, from: usize, to: usize, fallback: &str) -> String {
        let mut out = String::new();
        let mut end_col = 0;
        let to = to.min(self.tokens.len());
        for t in self.tokens.get(from..to).unwrap_or(&[]) {
            let end = match t.end {
                Some(end) => end,
                None if text_is_value(t.kind) => return fallback.into(),
                None => t.pos.right(t.text.len()),
            };
            if t.pos.line != self.tokens[from].pos.line || end.line > t.pos.line {
                return fallback.into();
            }
            if end_col > 0 {
                out.extend((end_col..t.pos.col).map(|_| ' '));
            }
            let width = (end.col - t.pos.col) as usize;
            if width == t.text.len() {
                out.push_str(&t.text);
            } else if t.kind == T::StringLit && width == t.text.len() + 2 {
                out.push('"');
                out.push_str(&t.text);
                out.push('"');
            } else {
                return fallback.into();
            }
            end_col = end.col;
        }
        if out.is_empty() {
            return fallback.into();
        }
        out
    }
}
