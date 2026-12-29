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
        // A phrase, which its callers call as a function.
        NodeKind::KeywordDecl(x) => (DeclKind::Function, &x.name, x.visibility, &x.doc),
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
    // The first line shows that there is a rule, by having no `end`.
    let (rule, note) = match &node.kind {
        NodeKind::TypeDef(x) => (x.rule.as_ref().map(|_| "…"), nomi_hover::subtype_note(x)),
        _ => (None, String::new()),
    };
    let detail = match &function {
        Some(function) => signature::written(function),
        None => signature::type_of(shape, rule).unwrap_or_default(),
    };
    let line = detail.lines().next().unwrap_or_default();
    let doc = [&**doc, &*note].into_iter().filter(|x| !x.is_empty());
    Some(Declared {
        name: name.to_string(),
        kind: kind_of(kind),
        is_type: kind.is_type(),
        detail: line.trim_end_matches([' ', '{']).to_string(),
        doc: doc.collect::<Vec<_>>().join("\n\n"),
        required: function.map_or(Vec::new(), |x| required(x.params)),
    })
}

impl Request<'_> {
    /// What an import of a file outside the program brings: its module, its
    /// types, and its functions through the module.
    pub fn outside_candidates(&self, values: bool) -> Vec<Candidate> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_what_it_writes() {
        let source = "/// Counts.\n\
            fn count<T>(xs: List<T>, from: Int = 0) -> Int where T: Debug\n    1\nend\n\n\
            fn log(text: String)\n    Unit\nend\n\n\
            private fn hidden() -> Int\n    1\nend\n\n\
            phrase hello(name: String) `Hi {$name}`\n\n\
            struct Level\n    n: Int\nend\n\n\
            /// Two.\n\
            subtype Pair List<Int>\n    when List.count(self) == 2\nend\n";
        let tokens = nomi_syntax::lexer::lex(source.as_bytes());
        let parsed = nomi_syntax::parser::parse_resilient(&tokens);
        let found = declared(&parsed.nodes);
        let of = |x: &Declared| (x.detail.clone(), x.doc.clone(), x.required.join(" "));
        let row = |detail: &str, doc: &str, required: &str| {
            (detail.to_string(), doc.to_string(), required.to_string())
        };
        assert_eq!(
            found.iter().map(of).collect::<Vec<_>>(),
            [
                row(
                    "fn count<T>(xs: List<T>, from: Int = 0) -> Int where T: Debug",
                    "Counts.",
                    "xs"
                ),
                row("fn log(text: String) -> Unit", "", "text"),
                row("fn hello(name: String) -> Phrase", "", "name"),
                row("struct Level", "", ""),
                row(
                    "subtype Pair List<Int>",
                    "Two.\n\n*subtype*: `Pair` is a subtype of `List<Int>`. A literal where a \
                     Pair is expected is checked when the program is compiled; \
                     `Pair.option_from(...)` checks a value when it runs.",
                    ""
                ),
            ]
        );
    }
}
