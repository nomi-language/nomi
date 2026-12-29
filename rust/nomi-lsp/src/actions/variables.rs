//! A value moved to a binding of its own, and a binding moved to where it is
//! read.
//!
//! Both evaluate an expression at another place, so neither is offered where
//! that could change what runs, or when: out of a lambda, an arm, a branch or
//! the right of an `and`, across a call when the expression has one, and out of
//! a place that says what the expression is.

use std::collections::HashSet;

use nomi_check::program::Means;
use nomi_query::{definition, meaning_at, names_at, uses_of};
use nomi_syntax::ast::{
    Assertion, Binary, Binding, Block, Break, Call, Case, ConcurrentBlock, Continue, Dbg, ExprStmt,
    FieldAccess, GroupedExpr, Ident, If, Lambda, ListLit, MapLit, NamedArg, Node, NodeKind,
    PatternBinding, PatternDestructure, RangeLit, Return, StringInterp, StructLit, Subtests,
    TaggedString, TryOp, TupleLit, Unary, With,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::shape::{cast, Shape};
use nomi_syntax::token::{Pos, TokenKind};

use super::branches::binding_at_name;
use super::code::{is_pipe, needs_place, Code};
use super::pipes::holds_freely;
use super::Offer;

/// The selected expression, or the call at the cursor, as a variable of the
/// line above its statement.
pub fn extracted(code: &Code) -> Vec<Offer> {
    let doc = code.doc;
    let offer = || {
        let at = extractable(code)?;
        let shape = code.parts[at].shape;
        let (statement, block) = code.statement(at)?;
        let is_in_binding = code.parent::<Binding>(at).is_some();
        if is_in_binding || statement == at || needs_place(shape) {
            return None;
        }
        if !can_move(code, at, statement, block, has_effect(code, at)) {
            return None;
        }
        // Nothing but the next line would read the value of a statement.
        let of = code.is::<ExprStmt>(statement);
        let is_whole = of.is_some_and(|x| code.is_at(&x.expr, at));
        if is_whole && !block.stmts.last().is_some_and(|x| code.is_at(x, statement)) {
            return None;
        }
        let value = code.span(at)?;
        let start = code.span(statement)?.start;
        if doc.is_within_line(start) {
            return None;
        }
        let name = fresh(code, &name_for(shape), code.parts[statement].head.pos);
        let text = [
            &doc.text[..start],
            &name,
            " = ",
            &doc.text[value.clone()],
            "\n",
            doc.indent(start),
            &doc.text[start..value.start],
            &name,
            &doc.text[value.end..],
        ];
        Some(Offer {
            title: format!("Extract variable '{name}'"),
            text: text.concat(),
        })
    };
    offer().into_iter().collect()
}

/// The nodes that a binding can have as its value.
const VALUES: [&str; 21] = [
    "Ident",
    "IntLit",
    "FloatLit",
    "DecimalLit",
    "PercentLit",
    "CodepointLit",
    "StringLit",
    "StringInterp",
    "TaggedString",
    "ListLit",
    "MapLit",
    "TupleLit",
    "Unary",
    "Binary",
    "GroupedExpr",
    "Call",
    "FieldAccess",
    "StructLit",
    "RangeLit",
    "If",
    "Case",
];

/// The expression whose text is just what is selected, or the innermost call
/// at the cursor.
fn extractable(code: &Code) -> Option<usize> {
    if code.range.is_empty() {
        return code.innermost(|x| code.is::<Call>(x).is_some() && !code.is_stage(x));
    }
    let text = &code.doc.text[code.range.clone()];
    let white = [' ', '\t', '\r', '\n'];
    let start = code.range.end - text.trim_start_matches(white).len();
    let end = code.range.start + text.trim_end_matches(white).len();
    (0..code.parts.len()).find(|&x| {
        let is_value = VALUES.contains(&code.parts[x].shape.name()) || code.is::<TryOp>(x).is_some();
        is_value && code.span(x).is_some_and(|x| x == (start..end))
    })
}

/// Whether the expression `at` can be evaluated before `statement`, one of
/// `block`, and nothing runs that did not, or in another order. `has_effect`
/// is of the expression that is evaluated there.
fn can_move(code: &Code, at: usize, statement: usize, block: &Block, has_effect: bool) -> bool {
    // The one expression of a lambda has no line above it.
    if !block.end.is_known() || code.is_stage(at) {
        return false;
    }
    let mut from = at;
    let mut path = HashSet::new();
    for parent in code.around(at) {
        if from == statement {
            break;
        }
        if !evaluates(code, parent, from) {
            return false;
        }
        path.insert(parent);
        from = parent;
    }
    if !has_effect {
        return true;
    }
    let Some(start) = code.span(at).map(|x| x.start) else {
        return false;
    };
    let own = code.below(at);
    let mut others = code.below(statement).filter(|x| !own.contains(x));
    !others.any(|x| {
        let is_before = || code.span(x).is_none_or(|x| x.start < start);
        !path.contains(&x) && is_effect(code, x) && is_before()
    })
}

/// Whether the node `parent` evaluates the node `child` whenever it is
/// evaluated, and once.
fn evaluates(code: &Code, parent: usize, child: usize) -> bool {
    let is_it = |x: &Node| code.is_at(x, child);
    if let Some(x) = code.is::<Binary>(parent) {
        return !(matches!(x.op.0, "and" | "or") && is_it(&x.right));
    }
    if let Some(x) = code.is::<Case>(parent) {
        return x.value.as_deref().is_some_and(is_it);
    }
    if let Some(x) = code.is::<If>(parent) {
        return x.cond.as_deref().is_some_and(is_it);
    }
    if let Some(x) = code.is::<PatternBinding>(parent) {
        return is_it(&x.value);
    }
    if let Some(x) = code.is::<PatternDestructure>(parent) {
        return is_it(&x.value);
    }
    if let Some(x) = code.is::<Subtests>(parent) {
        return x.rows.as_deref().is_some_and(is_it);
    }
    code.is::<Call>(parent).is_some()
        || code.is::<NamedArg>(parent).is_some()
        || code.is::<GroupedExpr>(parent).is_some()
        || code.is::<Unary>(parent).is_some()
        || code.is::<FieldAccess>(parent).is_some()
        || code.is::<ListLit>(parent).is_some()
        || code.is::<TupleLit>(parent).is_some()
        || code.is::<MapLit>(parent).is_some()
        || code.is::<StructLit>(parent).is_some()
        || code.is::<StringInterp>(parent).is_some()
        || code.is::<TaggedString>(parent).is_some()
        || code.is::<RangeLit>(parent).is_some()
        || code.is::<TryOp>(parent).is_some()
        || code.is::<Dbg>(parent).is_some()
        || code.is::<Return>(parent).is_some()
        || code.is::<ExprStmt>(parent).is_some()
        || code.is::<Binding>(parent).is_some()
        || code.is::<Assertion>(parent).is_some()
        || code.is::<With>(parent).is_some()
}

/// Whether evaluating the node `at` can do more than give a value: call,
/// print, fail or leave.
fn is_effect(code: &Code, at: usize) -> bool {
    code.is::<Call>(at).is_some()
        || code.is::<Dbg>(at).is_some()
        || code.is::<Assertion>(at).is_some()
        || code.is::<Return>(at).is_some()
        || code.is::<Break>(at).is_some()
        || code.is::<Continue>(at).is_some()
        || code.is::<ConcurrentBlock>(at).is_some()
        || code.is::<TryOp>(at).is_some()
        || code.is::<Binary>(at).is_some_and(is_pipe)
}

fn has_effect(code: &Code, at: usize) -> bool {
    code.below(at).any(|x| is_effect(code, x))
}

/// The name for a variable with this value: of the function or of the field
/// that gives it.
fn name_for(value: &dyn Shape) -> String {
    if let Some(x) = cast::<GroupedExpr>(value) {
        return name_for(x.expr.kind.inner());
    }
    if let Some(expr) = cast::<TryOp>(value).and_then(|x| x.expr.as_ref()) {
        return name_for(expr.kind.inner());
    }
    let called = |x: &dyn Shape| cast::<Call>(x).and_then(|x| last_name(&x.func.kind));
    let name = if let Some(x) = cast::<FieldAccess>(value) {
        Some(x.field.kind.name.to_string())
    } else if let Some(x) = cast::<Binary>(value).filter(|x| is_pipe(x)) {
        called(x.right.kind.inner())
    } else {
        called(value)
    };
    let name = name.unwrap_or_default();
    let name = name.trim_end_matches(['?', '!']);
    let name = match name.strip_prefix("to_") {
        Some(rest) if !rest.is_empty() => rest,
        _ => name,
    };
    match is_name(name) && !name.starts_with('_') {
        true => name.into(),
        false => "value".into(),
    }
}

fn last_name(callee: &NodeKind) -> Option<String> {
    match callee {
        NodeKind::Ident(x) => Some(x.name.to_string()),
        NodeKind::FieldAccess(x) => Some(x.field.kind.name.to_string()),
        _ => None,
    }
}

/// Whether `text` is a name, and no keyword.
pub fn is_name(text: &str) -> bool {
    let tokens = lex(text.as_bytes());
    let first = tokens.first();
    first.is_some_and(|x| x.kind == TokenKind::Ident && x.text == *text)
}

/// `base`, or it with the first number that makes it a name that `pos` does
/// not see and the declaration does not have.
fn fresh(code: &Code, base: &str, pos: Pos) -> String {
    let doc = code.doc;
    let program = &doc.view.program;
    let mut taken: HashSet<&str> = { names_at(program, doc.file, pos).into_iter() }
        .map(|x| program.text(x.name))
        .collect();
    for at in 0..code.parts.len() {
        if let Some(x) = code.is::<Ident>(at).filter(|_| !is_field_name(code, at)) {
            taken.insert(&x.name);
        }
        if let Some(x) = code.is::<Binding>(at) {
            taken.insert(&x.name);
        }
    }
    let numbered = (2..).map(|x| format!("{base}{x}"));
    let mut names = std::iter::once(base.to_string()).chain(numbered);
    names.find(|x| !taken.contains(&**x)).unwrap_or_default()
}

/// Whether the name `at` is after a `.`.
fn is_field_name(code: &Code, at: usize) -> bool {
    let of = code.parent::<FieldAccess>(at);
    of.is_some_and(|x| x.field.head.id == code.parts[at].head.id)
}

/// The value of the binding whose name, or whose one read, the cursor is at,
/// in place of that read.
pub fn inlined(code: &Code) -> Vec<Offer> {
    let doc = code.doc;
    let offer = || {
        let (at, binding) = binding_at_name(code).or_else(|| binding_read(code))?;
        let block = code.parent::<Block>(at)?;
        let value = &*binding.value;
        let is_lambda = cast::<Lambda>(value.kind.inner()).is_some();
        if binding.type_annotation.is_some() || needs_place(value.kind.inner()) || is_lambda {
            return None;
        }
        let program = &doc.view.program;
        let local = local_at(code, code.parts[at].head.pos)?;
        let [(file, read)] = uses_of(program, local)[..] else {
            return None;
        };
        // `size:` is a label too.
        if file != doc.file || program.labels.contains_key(&(file, read)) {
            return None;
        }
        let is_read = |x: &usize| {
            let own = code.is::<Ident>(*x);
            own.is_some_and(|y| y.name == binding.name) && code.parts[*x].head.pos == read
        };
        let read_at = (0..code.parts.len()).rev().find(is_read)?;
        let value_at = code.index(value)?;
        if !means_the_same(code, value_at, read) {
            return None;
        }
        if has_effect(code, value_at) {
            let (statement, around) = code.statement(read_at)?;
            let mut statements = block.stmts.iter();
            statements.find(|x| code.is_at(x, at))?;
            let is_next = statements.next().is_some_and(|x| code.is_at(x, statement));
            if !is_next || !can_move(code, read_at, statement, around, true) {
                return None;
            }
        }
        let (own, value_span) = (code.span(at)?, code.span(value_at)?);
        let after = doc.text[own.end..].find('\n')? + own.end;
        if doc.is_within_line(own.start) || !doc.text[own.end..after].trim().is_empty() {
            return None;
        }
        let read = doc.lines.offset(read);
        if read <= after {
            return None;
        }
        let mut text = doc.text[value_span].to_string();
        if needs_parens(code, value, read_at) {
            text = format!("({text})");
        }
        let all = [
            &doc.text[..doc.line_start(own.start)],
            &doc.text[after + 1..read],
            &text,
            &doc.text[read + binding.name.len()..],
        ];
        Some(Offer {
            title: format!("Inline variable '{}'", binding.name),
            text: all.concat(),
        })
    };
    offer().into_iter().collect()
}

/// The local that the name at `pos` stands for.
fn local_at(code: &Code, pos: Pos) -> Option<Means> {
    let view = code.doc.view;
    let named = meaning_at(&view.program, &view.sources, code.doc.file, pos)?;
    matches!(named.means, Means::Local(_)).then_some(named.means)
}

/// The binding that the name at the cursor reads.
fn binding_read<'r>(code: &Code<'_, 'r>) -> Option<(usize, &'r Binding)> {
    let cursor = code.doc.lines.at(code.range.start);
    let holds = |x: &usize| {
        let pos = code.parts[*x].head.pos;
        code.is::<Ident>(*x).is_some_and(|x| {
            let end = pos.right(x.name.len());
            pos.line == cursor.line && pos <= cursor && cursor <= end
        })
    };
    let read = (0..code.parts.len()).rev().find(holds)?;
    let local = local_at(code, code.parts[read].head.pos)?;
    let (_, pos) = definition(&code.doc.view.program, local)?;
    let mut all = (0..code.parts.len()).filter_map(|x| Some((x, code.is::<Binding>(x)?)));
    all.find(|x| code.parts[x.0].head.pos == pos)
}

/// Whether each name in the value `at` stands at `pos` for what it stands for
/// where the value is.
fn means_the_same(code: &Code, at: usize, pos: Pos) -> bool {
    let doc = code.doc;
    let program = &doc.view.program;
    let there = names_at(program, doc.file, pos);
    code.below(at).all(|x| {
        let own = code.is::<Ident>(x).filter(|_| !is_field_name(code, x));
        let place = (doc.file, code.parts[x].head.pos);
        let (Some(own), Some(means)) = (own, program.uses.get(&place).map(|x| x.means)) else {
            return true;
        };
        match there.iter().find(|x| program.text(x.name) == &*own.name) {
            Some(x) => {
                let is_there = || definition(program, x.means) == definition(program, means);
                x.means == means || is_there()
            }
            // What no scope has, as a file, nothing can hide.
            None => !matches!(means, Means::Local(_)),
        }
    })
}

/// Whether `value` needs parentheses to be one operand at `read`.
fn needs_parens(code: &Code, value: &Node, read: usize) -> bool {
    let is_open = matches!(
        value.kind,
        NodeKind::Binary(_)
            | NodeKind::Unary(_)
            | NodeKind::If(_)
            | NodeKind::Case(_)
            | NodeKind::RangeLit(_)
            | NodeKind::TryOp(_)
            | NodeKind::Dbg(_)
    );
    if !is_open {
        return false;
    }
    if let Some(call) = code.parent::<Call>(read) {
        return code.is_at(&call.func, read);
    }
    if let Some(of) = code.parent::<Binary>(read) {
        let is_piped = matches!(&value.kind, NodeKind::Binary(x) if is_pipe(x));
        return !(is_pipe(of) && code.is_at(&of.left, read) && is_piped);
    }
    !holds_freely(code, read)
}
