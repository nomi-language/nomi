//! What the adapter reads of the syntax: where a node is, a declaration by
//! its id, and a written type as a path shows it.

use std::collections::HashMap;

use nomi_build::input::{Point, Span};
use nomi_syntax::ast::{Block, Head, Node, NodeId, Syntax, TypeExpr, TypeKind};
use nomi_syntax::shape::{cast, walk, Field, Shape};
use nomi_syntax::token::Pos;

/// A node, and what every node has.
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub head: &'a Head,
    pub shape: &'a dyn Shape,
}

impl<'a> At<'a> {
    pub fn is<T: Shape>(self) -> Option<&'a T> {
        cast(self.shape)
    }
}

/// The nodes of a file by their ids.
pub type Nodes<'a> = HashMap<NodeId, At<'a>>;

/// Every node of `tree`, or with `outside` those that are in no block.
pub fn nodes(tree: &[Node], outside: bool) -> Nodes<'_> {
    let mut out = Nodes::new();
    for node in tree {
        walk(node.view(), &mut |head, shape| {
            if let Some(head) = head {
                out.entry(head.id).or_insert(At { head, shape });
            }
            !(outside && cast::<Block>(shape).is_some())
        });
    }
    out
}

pub fn point(pos: Pos) -> Option<Point> {
    pos.is_known().then_some(Point {
        line: pos.line as i32,
        col: pos.col as i32,
        made: false,
    })
}

/// Where a node is.
pub struct Place {
    pub pos: Point,
    pub start: Option<Point>,
    pub span: Option<Span>,
}

pub fn place(head: &Head) -> Place {
    let known = head.span.is_known();
    let start = point(head.span.start).filter(|_| known);
    let start = start.or(point(head.pos));
    let end = point(head.span.end).filter(|_| known);
    Place {
        pos: point(head.pos).or(start).unwrap_or(Point::MADE),
        start,
        span: start.zip(end).map(|(start, end)| Span { start, end }),
    }
}

pub fn pos_of<K>(node: &Syntax<K>) -> Point {
    place(&node.head).pos
}

/// A written type as its declaration's path shows it.
pub fn type_text(ty: Option<&TypeExpr>) -> String {
    let Some(ty) = ty else {
        return "_".into();
    };
    let list = |all: &[TypeExpr], between: &str| {
        let all: Vec<String> = all.iter().map(|x| type_text(Some(x))).collect();
        all.join(between)
    };
    match &ty.kind {
        TypeKind::SimpleType(x) => x.name.to_string(),
        TypeKind::SelfType(_) => "self".into(),
        TypeKind::QualifiedType(x) => format!("{}.{}", x.module, type_text(Some(&x.member))),
        TypeKind::GenericType(x) => format!("{}<{}>", x.name, list(&x.params, ", ")),
        TypeKind::DotVariantType(x) => format!(".{}", x.name),
        TypeKind::ConjunctionType(x) => list(&x.members, " and "),
        TypeKind::FuncType(x) => match &x.ret {
            None => format!("({})", list(&x.params, ", ")),
            Some(ret) => format!("({}) -> {}", list(&x.params, ", "), type_text(Some(ret))),
        },
        TypeKind::AnonStructType(x) => {
            let fields = x.fields.iter().map(|x| {
                let ty = type_text(x.kind.type_annotation.as_deref());
                format!("{}: {ty}", x.kind.name)
            });
            format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
        }
    }
}

/// The last part of a type's name: `ToJson` for `json.ToJson`.
pub fn last_name(ty: &TypeExpr) -> &str {
    match &ty.kind {
        TypeKind::QualifiedType(x) => last_name(&x.member),
        TypeKind::SimpleType(x) => &x.name,
        TypeKind::GenericType(x) => &x.name,
        TypeKind::DotVariantType(x) => &x.name,
        _ => "",
    }
}
