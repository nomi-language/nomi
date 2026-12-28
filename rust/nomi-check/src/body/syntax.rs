//! What an expression's text says of the type it takes.
//!
//! A call checks its arguments in an order, and passes some of them the type
//! its own place asks for. Which ones is a question about how each is
//! written, and nothing here looks at a type.

use nomi_syntax::ast::{Lambda, ListLit, MapLit, Node, NodeKind, StructLit, TypeExpr};
use nomi_syntax::ast::{StringPart, TypeKind as Written};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::names::is_discard;
use crate::print::spelled;

use super::block::{tail, ungrouped};

/// Where an expression's text starts. A node's own place may be further in,
/// as a binary expression's is at its operator.
pub(crate) fn starts_at(node: &Node) -> Pos {
    match &node.kind {
        NodeKind::Call(x) => starts_at(&x.func),
        NodeKind::Unwrap(x) => starts_at(&x.expr),
        NodeKind::Binary(x) => starts_at(&x.left),
        NodeKind::Is(x) => starts_at(&x.value),
        NodeKind::Ascription(x) => starts_at(&x.value),
        NodeKind::FieldAccess(x) => starts_at(&x.object),
        _ => node.head.pos,
    }
}

/// The expressions right below `node` that are evaluated whenever it is. A
/// branch, a lambda's body and the right side of an `and` are not.
pub(crate) fn operands(node: &Node) -> Vec<&Node> {
    match &node.kind {
        NodeKind::Ascription(x) => vec![&x.value],
        NodeKind::Assertion(x) => x.expr.as_deref().into_iter().collect(),
        NodeKind::Binary(x) => match (x.op.0, &x.right.kind) {
            ("and" | "or", _) => vec![&x.left],
            ("|>", NodeKind::Call(_)) => [vec![&*x.left], operands(&x.right)].concat(),
            ("|>", _) => vec![&x.left],
            _ => vec![&x.left, &x.right],
        },
        NodeKind::Binding(x) => vec![&x.value],
        NodeKind::Break(x) => x.value.as_deref().into_iter().collect(),
        NodeKind::Call(x) => {
            let args = x.args.iter().map(argument);
            std::iter::once(&*x.func).chain(args).collect()
        }
        NodeKind::Case(x) => x.value.as_deref().into_iter().collect(),
        NodeKind::Continue(x) => x.value.as_deref().into_iter().collect(),
        NodeKind::Dbg(x) => x.expr.as_deref().into_iter().collect(),
        NodeKind::Defer(x) => vec![&x.call],
        NodeKind::ExprStmt(x) => vec![&x.expr],
        NodeKind::FieldAccess(x) => vec![&x.object],
        NodeKind::GroupedExpr(x) => vec![&x.expr],
        NodeKind::If(x) => x.cond.as_deref().into_iter().collect(),
        NodeKind::Is(x) => vec![&x.value],
        NodeKind::ListLit(x) => {
            let spreads = x.spreads.iter().map(|x| &*x.head);
            x.items.iter().chain(spreads).collect()
        }
        NodeKind::MapLit(x) => {
            let entries = x.entries.iter().flat_map(|x| [&*x.key, &*x.value]);
            let spreads = x.spreads.iter().map(|x| &*x.head);
            entries.chain(spreads).collect()
        }
        NodeKind::NamedArg(x) => vec![&x.value],
        NodeKind::PatternBinding(x) => vec![&x.value],
        NodeKind::PatternDestructure(x) => vec![&x.value],
        NodeKind::RangeLit(x) => [&x.start, &x.end]
            .into_iter()
            .flatten()
            .map(|x| &**x)
            .collect(),
        NodeKind::Return(x) => x.value.as_deref().into_iter().collect(),
        NodeKind::StringInterp(x) => slots_of(&x.parts),
        NodeKind::StructLit(x) => {
            let fields = x.fields.iter().chain(&x.positional).map(|x| &*x.value);
            fields.chain(x.spread.as_deref()).collect()
        }
        NodeKind::TaggedString(x) => slots_of(&x.parts),
        NodeKind::TryOp(x) => x.expr.as_deref().into_iter().collect(),
        NodeKind::TupleLit(x) => x.items.iter().collect(),
        NodeKind::Unary(x) => vec![&x.right],
        NodeKind::Unwrap(x) => vec![&x.expr],
        NodeKind::With(x) => vec![&x.value],
        _ => Vec::new(),
    }
}

/// The patterns right below `node`, a pattern.
pub(super) fn patterns_in(node: &Node) -> Vec<&Node> {
    match &node.kind {
        NodeKind::AsPattern(x) => vec![&x.pattern],
        NodeKind::OrPattern(x) => x.alternatives.iter().collect(),
        NodeKind::EnumPattern(x) => x.payload.as_deref().into_iter().collect(),
        NodeKind::StructPattern(x) => {
            let parts = x.fields.iter();
            parts.filter_map(|x| x.pattern.as_deref()).collect()
        }
        NodeKind::TuplePattern(x) => x.patterns.iter().collect(),
        NodeKind::ListPattern(x) => {
            let rest = x.tail_spread.as_deref();
            x.heads.iter().chain(rest).chain(&x.tails).collect()
        }
        NodeKind::MapPattern(x) => x.entries.iter().map(|x| &*x.pattern).collect(),
        NodeKind::Binary(x) => vec![&x.right],
        _ => Vec::new(),
    }
}

/// A name that a pattern binds.
pub(crate) struct Bound<'a> {
    pub name: &'a str,
    pub pos: Pos,
    /// Whether it stands where a value to compare with could, as a field's
    /// name and the one after an `as` do not.
    pub alone: bool,
}

/// The names `pattern` binds, but for `_`. The first alternative of an `or`
/// stands for the others.
pub(super) fn names_in(pattern: &Node) -> Vec<Bound<'_>> {
    names_among(pattern, false)
}

/// [`names_in`], and with `every` those of all alternatives.
pub(crate) fn names_among(pattern: &Node, every: bool) -> Vec<Bound<'_>> {
    let mut out = Vec::new();
    add_names(pattern, every, &mut out);
    out.retain(|x| !is_discard(x.name));
    out
}

fn add_names<'a>(pattern: &'a Node, every: bool, out: &mut Vec<Bound<'a>>) {
    let pos = pattern.head.pos;
    let mut add = |name, pos, alone| out.push(Bound { name, pos, alone });
    match &pattern.kind {
        NodeKind::IdentPattern(x) => add(&x.name, pos, true),
        NodeKind::EnumPattern(x) if x.payload.is_none() && !x.binding.is_empty() => {
            add(&x.binding, Pos::new(pos.line, x.binding_col), true);
        }
        NodeKind::OrPattern(x) if !every => {
            if let Some(first) = x.alternatives.first() {
                add_names(first, every, out);
            }
        }
        NodeKind::StructPattern(x) => {
            for part in &x.fields {
                match &part.pattern {
                    Some(pattern) => add_names(pattern, every, out),
                    None => out.push(Bound {
                        name: &part.binding,
                        pos: part.binding_pos,
                        alone: false,
                    }),
                }
            }
        }
        _ => patterns_in(pattern)
            .iter()
            .for_each(|x| add_names(x, every, out)),
    }
    if let NodeKind::AsPattern(x) = &pattern.kind {
        out.push(Bound {
            name: &x.name,
            pos: x.name_pos,
            alone: false,
        });
    }
}

/// `a.b.C` as text.
pub(super) fn path_text(node: &Node) -> Option<String> {
    match &node.kind {
        NodeKind::Ident(x) => Some(x.name.to_string()),
        NodeKind::TypeIdent(x) => Some(x.name.to_string()),
        NodeKind::FieldAccess(x) => {
            let before = path_text(&x.object)?;
            Some(format!("{before}.{}", x.field.kind.name))
        }
        _ => None,
    }
}

/// `pattern` as a message shows it.
pub(super) fn pattern_text(pattern: &Node) -> String {
    let list = |all: &[Node]| {
        let all: Vec<String> = all.iter().map(pattern_text).collect();
        all.join(", ")
    };
    let headed = |head: Option<&TypeExpr>| head.map(spelled).unwrap_or_default();
    match &pattern.kind {
        NodeKind::IdentPattern(x) => x.name.to_string(),
        NodeKind::AsPattern(x) => format!("{} as {}", pattern_text(&x.pattern), x.name),
        NodeKind::OrPattern(x) => {
            let each = x.alternatives.iter().map(|x| match &x.kind {
                NodeKind::AsPattern(_) => format!("({})", pattern_text(x)),
                _ => pattern_text(x),
            });
            each.collect::<Vec<_>>().join(" or ")
        }
        NodeKind::IntLit(x) => x.lexeme.to_string(),
        NodeKind::FloatLit(x) => x.lexeme.to_string(),
        NodeKind::DecimalLit(x) => x.lexeme.to_string(),
        NodeKind::PercentLit(x) => x.lexeme.to_string(),
        NodeKind::CodepointLit(x) => format!("'{}'", x.lexeme),
        NodeKind::StringLit(x) if x.raw => format!("`{}`", x.value),
        NodeKind::StringLit(x) => format!("{:?}", x.value),
        NodeKind::Binary(x) => {
            let (left, right) = (pattern_text(&x.left), pattern_text(&x.right));
            format!("{left} {} {right}", x.op.0)
        }
        NodeKind::EnumPattern(x) => {
            let head = spelled(&x.variant);
            match x.payload.as_deref() {
                Some(payload) => match &payload.kind {
                    NodeKind::TuplePattern(x) if x.flat => format!("{head}({})", list(&x.patterns)),
                    _ => format!("{head}({})", pattern_text(payload)),
                },
                None if !x.binding.is_empty() => format!("{head}({})", x.binding),
                None => head,
            }
        }
        NodeKind::StructPattern(x) => {
            let fields = x.fields.iter().map(|x| match &x.pattern {
                Some(pattern) => format!("{}: {}", x.name, pattern_text(pattern)),
                None if x.binding.is_empty() || x.binding == x.name => format!("{}:", x.name),
                None => format!("{}: {}", x.name, x.binding),
            });
            let mut fields: Vec<String> = fields.collect();
            if x.rest {
                fields.push("..".to_string());
            }
            format!(
                "{}{{{}}}",
                headed(x.type_name.as_deref()),
                fields.join(", ")
            )
        }
        NodeKind::TuplePattern(x) => format!("({})", list(&x.patterns)),
        NodeKind::ListPattern(x) => {
            let mut items: Vec<String> = x.heads.iter().map(pattern_text).collect();
            if let Some(rest) = &x.tail_spread {
                let name = if x.bare_rest {
                    String::new()
                } else {
                    pattern_text(rest)
                };
                items.push(format!("..{name}"));
            }
            items.extend(x.tails.iter().map(pattern_text));
            format!("{}[{}]", headed(x.type_name.as_deref()), items.join(", "))
        }
        NodeKind::MapPattern(x) => format!("{}{{..}}", headed(x.type_name.as_deref())),
        _ => "_".to_string(),
    }
}

/// The expressions in an interpolated string.
fn slots_of(parts: &[StringPart]) -> Vec<&Node> {
    let slot = |x| match x {
        &StringPart::Text(_) => None,
        StringPart::Expr(x) => Some(&*x.expr),
    };
    parts.iter().filter_map(slot).collect()
}

/// The value of an argument, past its name.
pub(super) fn argument(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::NamedArg(x) => &x.value,
        _ => node,
    }
}

pub(super) fn is_lambda(node: &Node) -> bool {
    matches!(ungrouped(argument(node)).kind, NodeKind::Lambda(_))
}

/// Whether `node` is a lambda without parameters.
pub(super) fn takes_nothing(node: &Node) -> bool {
    matches!(&argument(node).kind, NodeKind::Lambda(x) if x.params.is_empty())
}

/// The operators an interface of std stands for.
pub(super) fn is_arithmetic(op: &str) -> bool {
    matches!(
        op,
        "+" | "-" | "*" | "/" | "&&&" | "|||" | "^^^" | "<<<" | ">>>"
    )
}

/// Whether `node` is one number, with or without a `-`.
pub(super) fn is_number_literal(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Unary(x) => x.op.0 == "-" && is_number_literal(ungrouped(&x.right)),
        NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_) => true,
        _ => false,
    }
}

/// Whether `node` is a number literal, or arithmetic on them alone.
pub(super) fn is_number(node: &Node) -> bool {
    match &node.kind {
        NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_) => true,
        NodeKind::GroupedExpr(x) => is_number(&x.expr),
        NodeKind::Unary(x) => x.op.0 == "-" && is_number(&x.right),
        NodeKind::Binary(x) => is_arithmetic(x.op.0) && is_number(&x.left) && is_number(&x.right),
        _ => false,
    }
}

/// Whether a number is written in `node` where it takes the type its place
/// asks for.
pub(super) fn holds_number(node: &Node) -> bool {
    if is_number(node) {
        return true;
    }
    match &ungrouped(node).kind {
        NodeKind::NamedArg(x) => holds_number(&x.value),
        NodeKind::ListLit(x) => x.type_name.is_none() && x.items.iter().any(holds_number),
        NodeKind::TupleLit(x) => x.items.iter().any(holds_number),
        NodeKind::MapLit(x) => {
            let mut entries = x.entries.iter();
            x.type_name.is_none() && entries.any(|x| holds_number(&x.key) || holds_number(&x.value))
        }
        NodeKind::Call(x) => x.args.iter().any(holds_number),
        _ => false,
    }
}

/// Whether `node` is a literal whose value its text says, which a subtype's
/// rule is checked for.
pub(super) fn is_literal(node: &Node) -> bool {
    match &ungrouped(node).kind {
        NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_)
        | NodeKind::StringLit(_)
        | NodeKind::CodepointLit(_) => true,
        NodeKind::TaggedString(x) => !x.parts.iter().any(|x| matches!(x, StringPart::Expr(_))),
        NodeKind::Unary(x) => {
            x.op.0 == "-"
                && matches!(
                    x.right.kind,
                    NodeKind::IntLit(_)
                        | NodeKind::FloatLit(_)
                        | NodeKind::DecimalLit(_)
                        | NodeKind::PercentLit(_)
                )
        }
        NodeKind::TypeIdent(x) => matches!(&*x.name, "True" | "False"),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Unnamed {
    Struct,
    Collection,
}

/// Whether a literal that does not name its type is written in `node`,
/// outside any lambda.
pub(super) fn holds_unnamed(node: &Node, what: Unnamed) -> bool {
    let mut found = false;
    walk(node.view(), &mut |_, shape| {
        if cast::<Lambda>(shape).is_some() {
            return false;
        }
        found |= match what {
            Unnamed::Struct => cast::<StructLit>(shape).is_some_and(|x| x.type_name.is_none()),
            Unnamed::Collection => {
                cast::<ListLit>(shape).is_some_and(|x| x.type_name.is_none())
                    || cast::<MapLit>(shape).is_some_and(|x| x.type_name.is_none())
            }
        };
        !found
    });
    found
}

/// Whether a literal's head is `List`, `Vector`, `Set` or `Map`.
pub(super) fn is_collection_name(head: &TypeExpr) -> bool {
    match &head.kind {
        Written::SimpleType(x) => matches!(&*x.name, "List" | "Vector" | "Set" | "Map"),
        _ => false,
    }
}

fn starts_upper(name: &str) -> bool {
    name.starts_with(|x: char| x.is_ascii_uppercase())
}

/// Whether `node` says too little by itself, so that what its place asks for
/// has to be known first.
pub(super) fn needs_type(node: &Node) -> bool {
    let any = |items: &[Node]| items.iter().any(needs_type);
    match &node.kind {
        NodeKind::DotVariant(_) | NodeKind::TypeIdent(_) => true,
        NodeKind::FieldAccess(x) => {
            matches!(x.object.kind, NodeKind::TypeIdent(_)) && starts_upper(&x.field.kind.name)
        }
        NodeKind::NamedArg(x) => needs_type(&x.value),
        NodeKind::GroupedExpr(x) => needs_type(&x.expr),
        NodeKind::Lambda(x) => takes_params(x),
        NodeKind::Call(x) => matches!(x.func.kind, NodeKind::DotVariant(_)) || any(&x.args),
        NodeKind::ListLit(x) => match &x.type_name {
            None => true,
            Some(head) => is_collection_name(head) && (x.items.is_empty() || any(&x.items)),
        },
        NodeKind::TupleLit(x) => any(&x.items),
        NodeKind::StructLit(x) => match &x.type_name {
            Some(head) => matches!(head.kind, Written::DotVariantType(_)),
            None => x.spread.is_none(),
        },
        NodeKind::If(x) => {
            tail_needs_type(&x.then.kind) || x.otherwise.as_deref().is_some_and(needs_type)
        }
        NodeKind::Block(x) => tail_needs_type(x),
        NodeKind::Case(x) => x.branches.iter().any(|x| needs_type(&x.kind.body)),
        NodeKind::MapLit(x) => {
            x.type_name.is_none()
                && (x.entries.is_empty()
                    || x.spreads.iter().any(|x| needs_type(&x.head))
                    || x.entries
                        .iter()
                        .any(|x| needs_type(&x.key) || needs_type(&x.value)))
        }
        _ => false,
    }
}

/// Whether a lambda leaves the type of a parameter to its place.
pub(super) fn takes_params(x: &Lambda) -> bool {
    x.params
        .iter()
        .any(|x| x.destructure.is_none() && x.type_annotation.is_none() && x.default.is_none())
}

pub(super) fn tail_needs_type(block: &nomi_syntax::ast::Block) -> bool {
    match block.stmts.last().map(|x| &x.kind) {
        Some(NodeKind::ExprStmt(_)) => tail(block).is_some_and(needs_type),
        _ => false,
    }
}
