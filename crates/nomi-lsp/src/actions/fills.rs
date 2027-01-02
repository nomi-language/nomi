//! What the checker says is missing: functions of an `impl`, fields of a
//! literal, arms of a `case`. Each one that is written has a `todo`, which fits
//! any type and which the server lists until it is replaced.

use nomi_check::coverage::Coverage;
use nomi_check::diagnostic::{Problem, Severity};
use nomi_syntax::ast::{Case, Head, ImplBlock, StructLit, TypeExpr, TypeKind};
use nomi_syntax::lexer::lex;
use nomi_syntax::shape::{cast, walk, Field, Shape};
use nomi_syntax::token::{Pos, Token, TokenKind};

use super::branches::fill;
use super::{Action, Doc, Shown, QUICK_FIX};

/// One node that lacks something, with the diagnostics that say so.
struct Lacking<'s, 'r> {
    what: Missing,
    of: Vec<&'s Shown<'r>>,
    /// The names that the problems give, in the order of the diagnostics.
    names: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Missing {
    Functions,
    Fields,
    Arms,
}

/// The diagnostics of one node share a fix, which writes all that it lacks.
pub fn fills<'r>(doc: &Doc<'r>, shown: &[Shown<'r>]) -> Vec<Action<'r>> {
    let program = &doc.view.program;
    let errors = doc
        .problems()
        .filter(|x| x.problem.severity() == Severity::Error);
    let errors: Vec<_> = errors
        .filter_map(|x| {
            let (what, names) = match &x.problem {
                Problem::Nonconforming(_) if x.problem.code() == "missing-impl-function" => {
                    (Missing::Functions, Vec::new())
                }
                Problem::MissingField { name, .. } => {
                    (Missing::Fields, vec![program.text(*name).to_string()])
                }
                Problem::Coverage(Coverage::Missing { place, values, .. })
                    if *place == "case" && !values.is_empty() =>
                {
                    (
                        Missing::Arms,
                        values.iter().map(|x| x.to_string()).collect(),
                    )
                }
                _ => return None,
            };
            Some((x.pos, x.problem.message(program), what, names))
        })
        .collect();
    let mut all: Vec<Lacking> = Vec::new();
    for shown in shown {
        let Some((_, _, what, names)) = errors.iter().find(|x| shown.is_of(x.0, &x.1)) else {
            continue;
        };
        let is_it = |x: &&mut Lacking| x.what == *what && x.of[0].start == shown.start;
        match all.iter_mut().find(is_it) {
            Some(of) => {
                of.of.push(shown);
                of.names.extend(names.iter().cloned());
            }
            None => all.push(Lacking {
                what: *what,
                of: vec![shown],
                names: names.clone(),
            }),
        }
    }
    let fix = |x: Lacking<'_, 'r>| {
        let (title, text) = match x.what {
            Missing::Functions => functions(doc, x.of[0])?,
            Missing::Fields => fields(doc, x.of[0], &x.names)?,
            Missing::Arms => arms(doc, x.of[0], &x.names)?,
        };
        let mut out = doc.change(title, QUICK_FIX, text)?;
        out.of = x.of.iter().map(|x| x.json).collect();
        Some(out)
    };
    all.into_iter().filter_map(fix).collect()
}

/// The first node of the document that is where `shown` starts, or else in it.
/// `place` says where one is, and passes over the others.
fn node_of<'r, T: Shape>(
    doc: &Doc<'r>,
    shown: &Shown,
    place: impl Fn(&'r Head, &'r T) -> Option<Pos>,
) -> Option<(&'r Head, &'r T)> {
    let (mut exact, mut inside) = (None, None);
    walk(doc.nodes.view(), &mut |head, shape| {
        if let (Some(head), Some(of)) = (head, cast::<T>(shape)) {
            let pos = place(head, of);
            if exact.is_none() && pos == Some(shown.start) {
                exact = Some((head, of));
            } else if inside.is_none() && pos.is_some_and(|x| shown.covers(x)) {
                inside = Some((head, of));
            }
        }
        exact.is_none()
    });
    exact.or(inside)
}

fn functions(doc: &Doc, shown: &Shown) -> Option<(String, String)> {
    let is_of = |head: &Head, x: &ImplBlock| x.interface.is_some().then_some(head.pos);
    let (head, block) = node_of::<ImplBlock>(doc, shown, is_of)?;
    let body = |signature: &str| doc.placeholder(head.pos, signature).to_string();
    let all = fill(doc).functions(block, &body);
    let title = match &all[..] {
        [] => return None,
        [(name, _)] => format!("Implement missing function '{name}'"),
        _ => "Implement missing functions".into(),
    };
    let end = end_at(doc, doc.lines.offset(block.end))?;
    let texts: Vec<&str> = all.iter().map(|x| &*x.1).collect();
    let mut lines = texts.join("\n\n") + "\n";
    // A blank line goes before what follows another item.
    let has_items = !block.items.is_empty() || !block.end_trivia.is_empty();
    if has_items && !doc.is_within_line(end) {
        lines.insert(0, '\n');
    }
    Some((
        title,
        before_end(doc, end, doc.lines.offset(head.pos), lines),
    ))
}

/// The byte where the `end` at `at` starts.
fn end_at(doc: &Doc, at: usize) -> Option<usize> {
    let after = doc.text.get(at..)?.strip_prefix("end")?;
    let is_longer = after.starts_with(|x: char| x.is_ascii_alphanumeric() || x == '_');
    (!is_longer).then_some(at)
}

/// The text with `lines` before the `end` at the byte `end`, whose block
/// starts at the byte `start`. An `end` on the block's first line goes to a
/// line of its own.
fn before_end(doc: &Doc, end: usize, start: usize, lines: String) -> String {
    if !doc.is_within_line(end) {
        let at = doc.line_start(end);
        return doc.with(at..at, &lines);
    }
    let at = doc.text[..end].trim_end_matches([' ', '\t']).len();
    doc.with(at..at, &format!("\n{lines}{}", doc.indent(start)))
}

fn fields(doc: &Doc, shown: &Shown, names: &[String]) -> Option<(String, String)> {
    let by_literal = node_of::<StructLit>(doc, shown, |head, _| Some(head.pos));
    // A diagnostic may be at the name, after the `#` of `#.Rect{}`.
    let by_name = || {
        node_of::<StructLit>(doc, shown, |_, x| {
            let name = x.type_name.as_deref()?;
            let is_later = matches!(
                name.kind,
                TypeKind::DotVariantType(_) | TypeKind::QualifiedType(_)
            );
            is_later.then_some(name.head.pos)
        })
    };
    let (head, literal) = by_literal.or_else(by_name)?;
    if literal.spread.is_some() {
        return None;
    }
    let values = &doc.view.program.values;
    let variant = literal.type_name.as_deref().map_or("", variant_name);
    let ty = values.get(&(doc.file, head.id));
    let mut missing = ty.map_or(Vec::new(), |x| fill(doc).fields(*x, variant));
    missing.retain(|x| !literal.fields.iter().any(|y| *y.name == **x));
    if missing.is_empty() {
        missing = names.to_vec();
    }
    let title = match &missing[..] {
        [] => return None,
        [name] => format!("Add missing field '{name}'"),
        _ => "Add missing fields".into(),
    };
    let tokens = lex(doc.text.as_bytes());
    let (open, close) = braces(&tokens, head.pos)?;
    let offset = |x: &Token| doc.lines.offset(x.pos);
    let (start, end) = (offset(&tokens[open]), offset(&tokens[close]));
    let todo = doc.placeholder(head.pos, "");
    let entries: Vec<String> = missing.iter().map(|x| format!("{x}: {todo}")).collect();
    if tokens[open].pos.line == tokens[close].pos.line {
        let own = doc.text[start + 1..end].trim();
        let own = own.strip_suffix(',').unwrap_or(own).trim();
        let own = own.to_string() + if own.is_empty() { "" } else { ", " };
        let text = own + &entries.join(", ");
        return Some((title, doc.with(start + 1..end, &text)));
    }
    let first = { literal.fields.first() }.filter(|x| x.pos.line > tokens[open].pos.line);
    let indent = match first {
        Some(x) => " ".repeat(x.pos.col as usize - 1),
        None => format!("{}    ", doc.indent(start)),
    };
    let mut lines: String = entries.iter().map(|x| format!("{indent}{x},\n")).collect();
    let mut at = doc.line_start(end);
    if doc.is_within_line(end) {
        lines = format!("\n{lines}{}", doc.indent(start));
        at = doc.text[..end].trim_end_matches([' ', '\t']).len();
    }
    // The item above gets the comma that one on its own line has.
    let is_item = |x: &&Token| {
        use TokenKind::{BlankLine, Comment, DocComment, Newline};
        !matches!(x.kind, Newline | BlankLine | Comment | DocComment)
    };
    let last = tokens[open + 1..close].iter().rfind(is_item);
    let comma = last.filter(|x| x.kind != TokenKind::Comma);
    let comma = comma
        .map(|x| doc.lines.offset(x.finish()))
        .filter(|x| *x <= at);
    let text = match comma {
        Some(x) => [
            &doc.text[..x],
            ",",
            &doc.text[x..at],
            &lines,
            &doc.text[at..],
        ]
        .concat(),
        None => doc.with(at..at, &lines),
    };
    Some((title, text))
}

/// The variant that the name of a literal is of: `.Rect`, `Rect`,
/// `Shape.Rect`.
fn variant_name(of: &TypeExpr) -> &str {
    match &of.kind {
        TypeKind::DotVariantType(x) => &x.name,
        TypeKind::SimpleType(x) => x.name.rsplit('.').next().unwrap_or(&x.name),
        TypeKind::QualifiedType(x) => variant_name(&x.member),
        _ => "",
    }
}

/// The first `{` from `pos` on and the `}` that closes it.
fn braces(tokens: &[Token], pos: Pos) -> Option<(usize, usize)> {
    use TokenKind::{LBrace, LBracket, LParen, RBrace, RBracket, RParen};
    let is_open = |x: &Token| x.pos >= pos && x.kind == LBrace;
    let open = tokens.iter().position(is_open)?;
    let mut depth = 0;
    for (i, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            LBrace | LParen | LBracket => depth += 1,
            RBrace | RParen | RBracket => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return (token.kind == RBrace).then_some((open, i));
        }
    }
    None
}

fn arms(doc: &Doc, shown: &Shown, names: &[String]) -> Option<(String, String)> {
    let is_of = |head: &Head, x: &Case| x.value.is_some().then_some(head.pos);
    let (head, case) = node_of::<Case>(doc, shown, is_of)?;
    let value = case.value.as_ref()?;
    let ty = doc.view.program.values.get(&(doc.file, value.head.id))?;
    let patterns = fill(doc).patterns(*ty);
    let pattern = |name: &String| {
        let found = patterns.iter().find(|x| x.0 == *name);
        found.map(|x| &*x.1)
    };
    let patterns: Vec<&str> = names.iter().map(pattern).collect::<Option<_>>()?;
    let title = match patterns[..] {
        [one] => {
            let first = one.split_whitespace().next().unwrap_or(one);
            format!("Add missing arm {first}")
        }
        _ => "Add missing arms".into(),
    };
    let end = doc.lines.offset(head.span.end).checked_sub("end".len())?;
    let end = end_at(doc, end).filter(|_| head.span.is_known())?;
    let start = doc.lines.offset(head.pos);
    let indent = match case.branches.first() {
        Some(x) => " ".repeat((x.head.pos.col as usize).saturating_sub(1)),
        None => format!("{}    ", doc.indent(start)),
    };
    let arm = |x: &&str| format!("{indent}{x} -> {}\n", doc.placeholder(head.pos, x));
    let lines: String = patterns.iter().map(arm).collect();
    Some((title, before_end(doc, end, start, lines)))
}
