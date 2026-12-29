//! Names that one declaration, literal or pattern writes twice.

use std::collections::hash_map::Entry;

use nomi_syntax::ast::{
    EnumDef, ExternFunc, FuncDef, ImplBlock, InterfaceDef, Lambda, Node, NodeKind, Param,
    StructDef, StructField, StructLit, StructPattern, Syntax, TypeExpr, TypeKind, VariantKind,
};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::diagnostic::{Diagnostic, Problem};
use crate::print::spelled;
use crate::related::Beside;
use crate::source::Extent;
use crate::table::HashMap;

use super::Rules;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miswritten {
    /// "field", its name, and what declares it.
    Declared {
        kind: &'static str,
        name: Box<str>,
        place: Box<str>,
    },
    /// A field of a literal or a pattern.
    Given { name: Box<str>, place: Box<str> },
    /// A `once` in a body.
    Once { name: Box<str> },
    /// A `host` declaration in one.
    Host,
    /// An `impl` or a `derive` in one.
    Impl { what: &'static str },
}

impl Miswritten {
    /// What a body may not declare, for the statement `stmt` of one.
    pub(crate) fn of_body(stmt: &Node) -> Option<Miswritten> {
        Some(match &stmt.kind {
            NodeKind::OnceBinding(x) => Miswritten::Once {
                name: (&*x.name).into(),
            },
            NodeKind::ExternFunc(_) | NodeKind::ExternType(_) => Miswritten::Host,
            NodeKind::ImplBlock(_) => Miswritten::Impl {
                what: "an `impl` block",
            },
            NodeKind::ImplConformance(_) => Miswritten::Impl {
                what: "a `derive` declaration",
            },
            _ => return None,
        })
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Miswritten::Declared { kind, name, place } => {
                format!("{kind} '{name}' is declared twice in {place}")
            }
            Miswritten::Given { name, place } => {
                format!("field '{name}' is given twice in this {place}")
            }
            Miswritten::Once { name } => format!(
                "'once {name}' must appear at file level, in a type's body or in an interface's \
                 `impl` block — function bodies use ordinary 'name = value' bindings"
            ),
            Miswritten::Host => "a `host` declaration must be at the top level".into(),
            Miswritten::Impl { what } => {
                format!("{what} must appear at module top-level, not inside a body")
            }
        }
    }
}

fn fields(x: &[Syntax<StructField>]) -> Vec<(&str, Pos)> {
    x.iter().map(|x| (&*x.kind.name, x.head.pos)).collect()
}

fn params(x: &[Param]) -> Vec<(&str, Pos)> {
    x.iter().map(|x| (&*x.name, x.pos)).collect()
}

/// What a literal or a pattern of `ty` is called.
fn place(ty: Option<&TypeExpr>, kind: &str) -> Box<str> {
    let name = match ty.map(|x| &x.kind) {
        None => "struct".into(),
        Some(TypeKind::DotVariantType(x)) => x.name.to_string(),
        Some(_) => ty.map(spelled).unwrap_or_default(),
    };
    format!("{name} {kind}").into()
}

/// The names after the first of each, with where that one is.
fn again<'n>(names: Vec<(&'n str, Pos)>) -> impl Iterator<Item = (Box<str>, Pos, Pos)> + 'n {
    let mut seen = HashMap::default();
    let names = names.into_iter().filter(|x| !matches!(x.0, "" | "_"));
    names.filter_map(move |(name, pos)| match seen.entry(name) {
        Entry::Vacant(x) => {
            x.insert(pos);
            None
        }
        Entry::Occupied(x) => Some((name.into(), pos, *x.get())),
    })
}

impl Rules<'_, '_> {
    pub(super) fn repeats(&mut self) {
        let mut found = Vec::new();
        let mut twice = |kind, place: String, names| {
            for (name, pos, first) in again(names) {
                let first = Extent::of_name(first, &name);
                let place = (&*place).into();
                let what = Miswritten::Declared { kind, name, place };
                found.push((pos, what, Some(first)));
            }
        };
        let mut given = Vec::new();
        self.every(&mut |at| {
            let shape = at.shape;
            if let Some(x) = cast::<StructDef>(shape) {
                twice("field", format!("struct `{}`", x.name), fields(&x.fields));
            } else if let Some(x) = cast::<EnumDef>(shape) {
                let mut names = Vec::new();
                for variant in &x.variants {
                    let of = &variant.kind;
                    names.push((&*of.name, variant.head.pos));
                    if of.kind == VariantKind::Struct {
                        let place = format!("variant `{}.{}`", x.name, of.name);
                        twice("field", place, fields(&of.fields));
                    }
                }
                twice("variant", format!("enum `{}`", x.name), names);
            } else if let Some(x) = cast::<InterfaceDef>(shape) {
                for method in &x.methods {
                    let of = &method.kind;
                    twice("parameter", format!("`fn {}`", of.name), params(&of.params));
                }
                let names = x.methods.iter().map(|x| (&*x.kind.name, x.head.pos));
                let place = format!("interface `{}`", x.name);
                twice("function", place, names.collect());
            } else if let Some(x) = cast::<ImplBlock>(shape) {
                let (Some(interface), Some(receiver)) = (&x.interface, &x.receiver) else {
                    return;
                };
                let names = x.items.iter().filter_map(|x| match &x.kind {
                    NodeKind::FuncDef(of) => Some((&*of.name, x.head.pos)),
                    NodeKind::ExternFunc(of) => Some((&*of.name, x.head.pos)),
                    _ => None,
                });
                let place = format!("`impl {} for {}`", spelled(interface), spelled(receiver));
                twice("function", place, names.collect());
            } else if let Some(x) = cast::<FuncDef>(shape) {
                twice("parameter", format!("`fn {}`", x.name), params(&x.params));
            } else if let Some(x) = cast::<ExternFunc>(shape) {
                let place = format!("`host fn {}`", x.name);
                twice("parameter", place, params(&x.params));
            } else if let Some(x) = cast::<Lambda>(shape) {
                twice("parameter", "this lambda".into(), params(&x.params));
            } else if let Some(x) = cast::<StructLit>(shape) {
                let names = x.fields.iter().map(|x| (&*x.name, x.pos)).collect();
                let place = place(x.type_name.as_deref(), "literal");
                given.extend(again(names).map(|x| (x, Box::clone(&place))));
            } else if let Some(x) = cast::<StructPattern>(shape) {
                let names = x.fields.iter().map(|x| (&*x.name, x.name_pos)).collect();
                let place = place(x.type_name.as_deref(), "pattern");
                given.extend(again(names).map(|x| (x, Box::clone(&place))));
            }
        });
        for ((name, pos, _), place) in given {
            found.push((pos, Miswritten::Given { name, place }, None));
        }
        found.sort_by_key(|x| x.0);
        for (pos, what, first) in found {
            let mut found = Diagnostic::new(self.file, pos, Problem::Miswritten(what));
            if let Some(first) = first {
                found = found.beside(self.file, first, Beside::First);
            }
            self.declared.program.diagnostics.push(found);
        }
    }
}
