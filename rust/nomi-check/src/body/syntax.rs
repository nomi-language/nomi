//! What an expression's text says of the type it takes.
//!
//! A call checks its arguments in an order, and passes some of them the type
//! its own place asks for. Which ones is a question about how each is
//! written, and nothing here looks at a type.

use nomi_syntax::ast::{Lambda, ListLit, MapLit, Node, NodeKind, StructLit, TypeExpr};
use nomi_syntax::ast::{StringPart, TypeKind as Written};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use super::block::{tail, ungrouped};

/// Where an expression's text starts. A node's own place may be further in,
/// as a binary expression's is at its operator.
pub(super) fn starts_at(node: &Node) -> Pos {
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
pub(super) fn operands(node: &Node) -> Vec<&Node> {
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
