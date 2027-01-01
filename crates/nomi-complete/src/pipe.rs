//! The stages that a pipe can go on with.

use std::collections::BTreeMap;

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::program::{DeclKind, Means};
use nomi_check::types::TypeKind;
use nomi_hover::types::is_self;
use nomi_syntax::ast::Node;

use crate::keywords;
use crate::request::{Candidate, Request};
use crate::{Import, ItemKind};

impl<'a> Request<'a> {
    /// The functions whose first parameter takes the value of `piped`: those
    /// of its type, of the interfaces that the type implements, of the file
    /// and of the modules that it imports. Every function in scope when the
    /// type is not known.
    pub fn stages(&self, piped: &Node) -> Vec<Candidate> {
        // A function that takes the value is the likelier stage.
        let words = keywords::plain(keywords::STAGE).into_iter();
        let mut out: Vec<Candidate> = words.map(|x| Candidate { locality: 3, ..x }).collect();
        let Some(ty) = self.type_of(piped) else {
            out.extend(self.in_scope(|x| self.is_function(x)));
            return out;
        };
        let mut found = BTreeMap::new();
        let mut add = |of: &str, decl: DeclId, locality: i8, import: Option<Import>| {
            let name = self.name_of(decl);
            let label = match of {
                "" => name.to_string(),
                _ => format!("{of}.{name}"),
            };
            found.entry(label.clone()).or_insert_with(|| Candidate {
                means: Some(Means::Decl(decl)),
                filter: Some(name.to_string()),
                locality,
                import,
                ..Candidate::new(label, ItemKind::Function)
            });
        };
        let owner = self.types.borrow().as_named(ty).map(|x| x.0);
        if let Some(owner) = owner {
            if let Some(import) = self.reach(owner) {
                for decl in self.functions_of(owner).into_values() {
                    if self.takes(decl, ty) {
                        add(self.name_of(owner), decl, 1, import.clone());
                    }
                }
            }
            for interface in self.interfaces(owner) {
                let Some(import) = self.reach(interface) else {
                    continue;
                };
                let own = self.functions_of(interface).into_values();
                let members = self.interface_members(interface).iter().copied();
                for decl in own.chain(members) {
                    if self.takes(decl, ty) {
                        add(self.name_of(interface), decl, 2, import.clone());
                    }
                }
            }
        }
        for (name, binding) in &self.program.module_scope(self.file).names {
            match nomi_query::target(binding.target) {
                Some(means @ Means::Decl(decl)) if !binding.imported => {
                    if self.is_function(means) && self.takes(decl, ty) {
                        add("", decl, 1, None);
                    }
                }
                Some(Means::Module(file)) => {
                    let is_it = |x| self.is_function(Means::Decl(x)) && self.takes(x, ty);
                    for item in self.members(file, is_it) {
                        if let Some(Means::Decl(decl)) = item.means {
                            add(self.program.text(*name), decl, 2, None);
                        }
                    }
                }
                _ => {}
            }
        }
        out.extend(found.into_values());
        out
    }

    pub fn is_function(&self, means: Means) -> bool {
        let Means::Decl(decl) = means else {
            return false;
        };
        let kind = self.program.decls[decl].kind;
        matches!(kind, DeclKind::Function | DeclKind::HostFunction) && self.is_value(means)
    }

    /// The interfaces that the type `of` has impls of, and those of the type
    /// that it narrows.
    fn interfaces(&self, of: DeclId) -> Vec<DeclId> {
        let all = self.program.answers.keys();
        let all = all.map(|x| x.1).filter(|x| self.implements(of, *x));
        let mut all: Vec<DeclId> = all.collect();
        all.sort_by_key(|x| (self.name_of(*x), *x));
        all.dedup();
        all
    }

    /// Whether the first parameter of the function `decl` takes a value of
    /// `ty`. One that is a type parameter alone takes any value and says
    /// nothing.
    fn takes(&self, decl: DeclId, ty: TypeId) -> bool {
        if self.program.decls[decl].kind == DeclKind::Member {
            let first = self.params(decl).first();
            return first.is_some_and(|x| x.type_annotation.as_deref().is_some_and(is_self));
        }
        let first = self.value_type(Means::Decl(decl)).and_then(|x| {
            let types = self.types.borrow();
            types.as_func(x)?.params.first().copied()
        });
        let is_param = |x| matches!(self.types.borrow().kind(x), TypeKind::Param(_));
        first.is_some_and(|x| !is_param(x) && self.fits(ty, x))
    }
}
