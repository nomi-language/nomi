//! Types.

use nomi_syntax::ast::{FuncType, StructField, Syntax, Trivia, TypeExpr, TypeKind, TypeParam};
use nomi_syntax::shape::Field;

use crate::decl::{doc_comment, emit_field_value};
use crate::doc::{cat, concat, group, indent, join, line, line_or_empty, text, Doc, Nil};
use crate::emit::{leading_comments, with_dangling};
use crate::list::{any_comments, around, around_nodes, plain_list, Around, List};
use crate::tree::{has_comment, has_item_comments, holds_comment, is_comment, type_text};

/// The opening of a literal or a pattern: the name of its type, when it has
/// one, and its bracket.
pub(crate) fn type_open(name: Option<&TypeExpr>, bracket: &str) -> String {
    let name = name.map(type_text).unwrap_or_default();
    name + bracket
}

/// A type outside a list. The parentheses around one are kept for a comment
/// in them.
pub(crate) fn type_doc(ty: &TypeExpr) -> Doc<'_> {
    if !has_item_comments(&ty.head) {
        return type_item(ty);
    }
    plain_list("(", ")", vec![type_item(ty)], around_nodes([ty]))
}

/// A type in a list, which writes the comments around it.
fn type_item(ty: &TypeExpr) -> Doc<'_> {
    with_dangling(&ty.head, emit_kind(ty))
}

fn emit_kind(ty: &TypeExpr) -> Doc<'_> {
    match &ty.kind {
        TypeKind::SimpleType(t) => text(&*t.name),
        TypeKind::SelfType(_) => text("self"),
        TypeKind::DotVariantType(t) => cat![".", &*t.name],
        TypeKind::QualifiedType(t) => cat![&*t.module, ".", type_doc(&t.member)],
        TypeKind::GenericType(t) => cat![&*t.name, type_list("<", ">", &t.params)],
        TypeKind::ConjunctionType(t) => conjunction(&t.members),
        TypeKind::FuncType(t) => emit_func(t),
        TypeKind::AnonStructType(t) => emit_fields(&t.fields, &t.end_trivia),
    }
}

/// Types on one line between brackets.
fn type_list<'a>(open: &'static str, close: &'static str, types: &'a [TypeExpr]) -> Doc<'a> {
    let docs = types.iter().map(type_item).collect();
    plain_list(open, close, docs, around_nodes(types))
}

/// `A and B`
pub(crate) fn conjunction(types: &[TypeExpr]) -> Doc<'_> {
    join(&text(" and "), types.iter().map(type_doc).collect())
}

/// `(A, B) -> C`, and `(A, B)` for a tuple. A function's parameters break one
/// to a line, and the syntax has no comma after the last.
fn emit_func(t: &FuncType) -> Doc<'_> {
    let ret = t.ret.as_deref();
    let around = around_nodes(&t.params);
    let params = if t.params.is_empty() && has_comment(&t.end_trivia) {
        List::new("(", ")", Vec::new())
            .commented(Vec::new(), &t.end_trivia)
            .doc()
    } else if ret.is_none() || any_comments(&around) {
        type_list("(", ")", &t.params)
    } else {
        let params = t.params.iter().map(type_item).collect();
        let params = join(&cat![",", line()], params);
        group(cat![
            "(",
            indent(cat![line_or_empty(), params]),
            line_or_empty(),
            ")"
        ])
    };
    match ret {
        Some(ret) => cat![params, " -> ", type_doc(ret)],
        None => params,
    }
}

/// The type arguments of a call.
pub(crate) fn type_args(args: &[TypeExpr]) -> Doc<'_> {
    if args.iter().any(|ty| holds_comment(ty.view())) {
        return type_list("<", ">", args);
    }
    let args: Vec<String> = args.iter().map(type_text).collect();
    text(format!("<{}>", args.join(", ")))
}

/// The fields of a struct type without a name, or of a variant. Fields
/// written on more than one line stay one to a line.
pub(crate) fn emit_fields<'a>(fields: &'a [Syntax<StructField>], end: &'a [Trivia]) -> Doc<'a> {
    let field = |f: &'a Syntax<StructField>| {
        let f = &f.kind;
        let mut parts = Vec::new();
        // The lexer keeps no blank line after a comma.
        parts.extend(leading_comments(
            f.leading_comments.iter().filter(|t| is_comment(t)),
        ));
        parts.extend(doc_comment(&f.doc));
        let ty = f.type_annotation.as_deref();
        let ty = ty.map_or(Nil, |ty| cat![": ", type_doc(ty)]);
        parts.push(emit_field_value(f, cat![&*f.name, ty]));
        concat(parts)
    };
    let list = List::new("{", "}", fields.iter().map(field).collect());
    let on_lines = matches!(fields, [first, .., last] if first.head.pos.line != last.head.pos.line);
    let commented = fields
        .iter()
        .any(|f| !f.kind.leading_comments.is_empty() || !f.kind.trailing.is_empty());
    if !on_lines && !commented && end.is_empty() {
        return list.doc();
    }
    let trailing = |f: &'a Syntax<StructField>| Around {
        trailing: f.kind.trailing.iter().map(|t| &*t.text).collect(),
        ..Around::default()
    };
    list.commented(fields.iter().map(trailing).collect(), end)
        .doc()
}

/// `<A, B = C>`, or with bounds `<A: B>`.
pub(crate) fn type_params(params: &[TypeParam], with_bounds: bool) -> Doc<'_> {
    if params.is_empty() {
        return Nil;
    }
    let docs = params.iter().map(|p| match p.default.as_deref() {
        _ if with_bounds && !p.bounds.is_empty() => {
            cat![&*p.name, ": ", conjunction(&p.bounds)]
        }
        Some(default) if !with_bounds => cat![&*p.name, " = ", type_doc(default)],
        _ => text(&*p.name),
    });
    let around = around(params.iter().map(|p| &p.comments));
    plain_list("<", ">", docs.collect(), around)
}
