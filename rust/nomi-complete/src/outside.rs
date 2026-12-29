//! The files of the package that the program does not read: no file of it
//! imports them yet. They are known by what they write, not by a check.

use std::sync::Arc;

use nomi_check::program::DeclKind;
use nomi_hover::signature;
use nomi_hover::tree::Function;
use nomi_syntax::ast::{Node, NodeKind, Visibility};
use nomi_syntax::shape::Shape;

use crate::names::kind_of;
use crate::request::{required, Candidate, Request};
use crate::{Import, ItemKind};

/// A file that an import can name.
pub struct Outside {
    pub path: Vec<String>,
    pub declared: Arc<Vec<Declared>>,
}

/// What a file declares and the others of its package see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    pub kind: ItemKind,
    pub is_type: bool,
    /// The signature of a function, or the first line of a type.
    pub detail: String,
    pub doc: String,
    /// What a call of a function must pass.
    pub required: Vec<String>,
}

/// The declarations of a file that the other files of its package see.
pub fn declared(nodes: &[Node]) -> Vec<Declared> {
    nodes.iter().filter_map(declaration).collect()
}

fn declaration(node: &Node) -> Option<Declared> {
    let (kind, name, visibility, doc) = match &node.kind {
        NodeKind::FuncDef(x) => (DeclKind::Function, &x.name, x.visibility, &x.doc),
        NodeKind::ExternFunc(x) => (DeclKind::HostFunction, &x.name, x.visibility, &x.doc),
        NodeKind::StructDef(x) => (DeclKind::Struct, &x.name, x.visibility, &x.doc),
        NodeKind::EnumDef(x) => (DeclKind::Enum, &x.name, x.visibility, &x.doc),
        NodeKind::TypeDef(x) => (DeclKind::Distinct, &x.name, x.visibility, &x.doc),
        NodeKind::ExternType(x) => (DeclKind::HostType, &x.name, x.visibility, &x.doc),
        NodeKind::TypeAlias(x) => (DeclKind::Alias, &x.name, x.visibility, &x.doc),
        NodeKind::InterfaceDef(x) => (DeclKind::Interface, &x.name, x.visibility, &x.doc),
        NodeKind::OnceBinding(x) => (DeclKind::Once, &x.name, x.visibility, &x.doc),
        _ => return None,
    };
    if name.is_empty() || visibility == Visibility::Private {
        return None;
    }
    let shape = node.kind.inner();
    let function = Function::of(shape);
    let detail = match &function {
        Some(function) => signature::written(function),
        None => signature::type_of(shape, None).unwrap_or_default(),
    };
    let line = detail.lines().next().unwrap_or_default();
    Some(Declared {
        name: name.to_string(),
        kind: kind_of(kind),
        is_type: kind.is_type(),
        detail: line.trim_end_matches([' ', '{']).to_string(),
        doc: doc.to_string(),
        required: function.map_or(Vec::new(), |x| required(x.params)),
    })
}

impl Request<'_> {
    /// What an import of a file outside the program brings: its module, its
    /// types, and its functions through the module.
    pub fn from_outside(&self, values: bool) -> Vec<Candidate> {
        let mut out = Vec::new();
        for Outside { path, declared } in self.outside {
            let Some(module) = path.last() else {
                continue;
            };
            let import = |member: Option<&str>| {
                Some(Import {
                    path: path.clone(),
                    member: member.map(String::from),
                })
            };
            let has_module = values && self.lookup(module).is_none();
            if has_module {
                out.push(Candidate {
                    detail: format!("import {}", path.join("::")),
                    locality: 3,
                    import: import(None),
                    ..Candidate::new(module, ItemKind::Module)
                });
            }
            for of in declared.iter() {
                if of.is_type && self.lookup(&of.name).is_none() {
                    out.push(Candidate {
                        detail: of.detail.clone(),
                        doc: of.doc.clone(),
                        locality: 3,
                        import: import(Some(&of.name)),
                        ..Candidate::new(&of.name, of.kind)
                    });
                } else if has_module && of.kind == ItemKind::Function {
                    out.push(Candidate {
                        detail: of.detail.clone(),
                        doc: of.doc.clone(),
                        filter: Some(of.name.clone()),
                        locality: 3,
                        required: Some(of.required.clone()),
                        import: import(None),
                        ..Candidate::new(format!("{module}.{}", of.name), of.kind)
                    });
                }
            }
        }
        out
    }

    /// The names that the file at `path` declares, when it is outside.
    pub fn named_outside(&self, path: &[&str]) -> Vec<Candidate> {
        let file = self.outside.iter().find(|x| x.path == path);
        let declared = file.into_iter().flat_map(|x| x.declared.iter());
        let item = |x: &Declared| Candidate {
            locality: 2,
            ..Candidate::new(&x.name, x.kind)
        };
        declared.map(item).collect()
    }
}
