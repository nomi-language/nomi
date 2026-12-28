//! A body written in braces: `fn f() {`. The errors it causes are far from
//! it, so it is looked for in the tokens of a text that has errors.

use super::*;

const MESSAGE: &str =
    "a body is written on the lines after its header and closed by `end`, not in braces";

/// Whether `t`, first on its line, starts a header a body follows.
fn starts_header(t: &Token) -> bool {
    matches!(
        t.kind,
        T::Fn
            | T::Pub
            | T::Test
            | T::If
            | T::Else
            | T::Case
            | T::Struct
            | T::Enum
            | T::Interface
            | T::Impl
            | T::Import
            | T::Begin
            | T::Defer
            | T::Where
            | T::With
            | T::RBrace
            | T::Export
            | T::Opaque
    ) || ["loop", "concurrent", "group"].iter().any(|w| t.is_word(w))
}

/// Whether a header can end with a `kind`, before the brace of its body.
fn ends_header(kind: T) -> bool {
    matches!(
        kind,
        T::Ident
            | T::TypeIdent
            | T::RParen
            | T::RBracket
            | T::Gt
            | T::StringLit
            | T::StringEnd
            | T::Import
            | T::Else
            | T::Begin
            | T::SelfKw
    )
}

/// The error for the first body in braces, and the column its header starts
/// at.
fn find(tokens: &[Token]) -> Option<(ParseError, u32)> {
    let mut line_start = tokens.first()?;
    let mut line = 0;
    for (i, t) in tokens.iter().enumerate() {
        if matches!(
            t.kind,
            T::Newline | T::BlankLine | T::Comment | T::DocComment | T::TestPrompt | T::Eof
        ) {
            continue;
        }
        if line != t.pos.line {
            line = t.pos.line;
            line_start = t;
        }
        if t.kind != T::LBrace || i == 0 || !starts_header(line_start) {
            continue;
        }
        let declares_type = tokens[..i]
            .iter()
            .rev()
            .take_while(|b| b.pos.line == t.pos.line)
            .any(|b| matches!(b.kind, T::Type | T::Subtype));
        let before = &tokens[i - 1];
        if declares_type
            || !ends_header(before.kind)
            || before.touches(t)
            || before.pos.line != t.pos.line
            || !ends_line(&tokens[i + 1..], t.pos.line)
        {
            continue;
        }
        let start = Pos::new(t.pos.line, fix_start(before, t));
        let e = ParseError::new(t.pos, MESSAGE)
            .hint("write the body on the lines below the header and close it with `end`")
            .fix(Fix::replace("Remove the `{`", start, t.pos.right(1), ""));
        return Some((e, line_start.pos.col));
    }
    None
}

/// Whether `line` ends before `rest`.
fn ends_line(rest: &[Token], line: u32) -> bool {
    match rest.iter().find(|t| t.kind != T::Comment) {
        None => true,
        Some(t) => {
            matches!(t.kind, T::Newline | T::BlankLine | T::Eof) || t.pos.line > line
        }
    }
}

/// The column from which to remove `brace`: the end of `before`.
fn fix_start(before: &Token, brace: &Token) -> u32 {
    if matches!(before.kind, T::StringLit | T::StringEnd)
        && before.end.is_none_or(|end| end.line > before.pos.line)
    {
        return brace.pos.col;
    }
    before.finish().col.min(brace.pos.col)
}

/// Whether `e` stands beside a brace error whose header starts at column
/// `start`: it is on a line before it, or inside its header.
fn keeps(e: &ParseError, brace: &ParseError, start: u32) -> bool {
    e.pos.line < brace.pos.line
        || e.pos.line == brace.pos.line && e.pos.col > start && e.pos.col < brace.pos.col
}

/// `failure`, or the error for a body in braces that caused it.
pub(super) fn or_brace_body(tokens: &[Token], failure: Failure) -> Failure {
    match (find(tokens), failure) {
        (Some((brace, start)), Failure::At(e)) if keeps(&e, &brace, start) => Failure::At(e),
        (Some((brace, _)), _) => brace.into(),
        (None, failure) => failure,
    }
}

/// `errors`, with the error for a body in braces before those it caused.
pub(super) fn with_brace_body(tokens: &[Token], mut errors: Vec<ParseError>) -> Vec<ParseError> {
    let Some(first) = errors.first() else {
        return errors;
    };
    match find(tokens) {
        Some((brace, start)) if !keeps(first, &brace, start) => {
            errors.retain(|e| e.pos.line != brace.pos.line);
            errors.insert(0, brace);
            errors
        }
        _ => errors,
    }
}
