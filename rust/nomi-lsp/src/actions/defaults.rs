//! The type of a field or a parameter whose default can give it: written out,
//! or left to the default.

use std::ops::Range;

use nomi_check::arena::TypeId;
use nomi_check::types::TypeKind;
use nomi_query::spell_type;
use nomi_syntax::ast::{Node, NodeKind, Param, StructField, TypeExpr};
use nomi_syntax::shape::{cast, walk, Field, Shape};
use nomi_syntax::token::Pos;

use super::code::needs_place;
use super::generate::literal_type;
use super::{Action, Doc, REWRITE};

/// The change for the one at `cursor`: from its name to its `=`.
pub fn annotation<'r>(doc: &Doc<'r>, cursor: Pos) -> Option<Action<'r>> {
    let site = site(doc, cursor)?;
    let view = doc.view;
    let own = *view.program.values.get(&(doc.file, site.default.head.id))?;
    let spelled = spell_type(&view.program, &view.sources, doc.file, own)?;
    let (title, edit) = match site.ty {
        None => {
            let end = site.between.start;
            let edit = doc.edit(end..end, format!(": {spelled}"));
            ("Add type annotation", edit)
        }
        Some(ty) => {
            // An alias of the type says something that the default does not.
            let written = doc.text[site.between.clone()]
                .trim()
                .trim_start_matches(':');
            let bare = |x: &str| x.split_whitespace().collect::<String>();
            let types = &view.program.elaboration.types;
            let declared = types.get(&(doc.file, ty.head.id)).copied();
            let is_same = declared == Some(own) && bare(written) == bare(&spelled);
            if !is_same || !says_its_type(doc, site.default, own) {
                return None;
            }
            ("Remove type annotation", doc.edit(site.between, " "))
        }
    };
    Some(Action {
        title: title.into(),
        kind: REWRITE,
        of: Vec::new(),
        is_preferred: None,
        edit: doc.edits(vec![edit]),
    })
}

/// A field or a parameter with a default.
struct Site<'r> {
    ty: Option<&'r TypeExpr>,
    default: &'r Node,
    /// The bytes from the name's end to the `=`.
    between: Range<usize>,
}

fn site<'r>(doc: &Doc<'r>, cursor: Pos) -> Option<Site<'r>> {
    let at = doc.lines.offset(cursor);
    let mut found = None;
    walk(doc.nodes.view(), &mut |head, shape| {
        let of = match (cast::<StructField>(shape), cast::<Param>(shape)) {
            (Some(x), _) => head.map(|head| (&x.name, head.pos, &x.type_annotation, &x.default)),
            (_, Some(x)) if x.destructure.is_none() && !x.type_only => {
                Some((&x.name, x.pos, &x.type_annotation, &x.default))
            }
            _ => None,
        };
        let Some((name, pos, ty, Some(default))) = of else {
            return found.is_none();
        };
        let start = doc.lines.offset(pos);
        let end = start + name.len();
        let value = doc.lines.offset(default.head.span.start);
        let between = doc.text.get(end..value).unwrap_or_default();
        let equals = between.rfind('=').filter(|_| !between.contains('\n'));
        if let Some(equals) = equals.filter(|x| start <= at && at <= end + x + 1) {
            found = Some(Site {
                ty: ty.as_deref(),
                default,
                between: end..end + equals,
            });
        }
        found.is_none()
    });
    found
}

/// Whether `node` has the type `own` wherever it is. A literal is of the type
/// that its place asks for, and a generic type can come from the place too.
fn says_its_type(doc: &Doc, node: &Node, own: TypeId) -> bool {
    let program = &doc.view.program;
    if let Some(literal) = literal_type(node) {
        return program.display(own) == literal;
    }
    let is_plain = matches!(program.types.kind(own), TypeKind::Named(_, args) if args.is_empty());
    let operand = |x: &Node| {
        let own = program.values.get(&(doc.file, x.head.id));
        own.is_some_and(|own| says_its_type(doc, x, *own))
    };
    match &node.kind {
        NodeKind::Lambda(_) | NodeKind::DecimalLit(_) | NodeKind::PercentLit(_) => false,
        NodeKind::GroupedExpr(x) => operand(&x.expr),
        NodeKind::Unary(x) => operand(&x.right),
        NodeKind::Binary(x) => operand(&x.left) && operand(&x.right),
        _ => is_plain && !needs_place(node.kind.inner()),
    }
}
