//! The names in scope, and what can follow `X.`.

use std::collections::{BTreeMap, HashSet};

use nomi_check::arena::{DeclId, FileId, ParamId, TypeId};
use nomi_check::program::{DeclKind, Means, Shape};
use nomi_check::types::TypeKind;
use nomi_hover::types::Values;
use nomi_syntax::ast::{Node, NodeKind, Visibility};

use crate::request::{Candidate, Request};
use crate::types::Has;
use crate::ItemKind;

pub(crate) fn kind_of(of: DeclKind) -> ItemKind {
    match of {
        DeclKind::Struct => ItemKind::Struct,
        DeclKind::Enum => ItemKind::Enum,
        DeclKind::Variant => ItemKind::EnumMember,
        DeclKind::Distinct | DeclKind::HostType | DeclKind::Alias => ItemKind::Class,
        DeclKind::Interface => ItemKind::Interface,
        DeclKind::Member => ItemKind::Method,
        DeclKind::Function | DeclKind::HostFunction => ItemKind::Function,
        DeclKind::Once => ItemKind::Constant,
    }
}

impl<'a> Request<'a> {
    pub fn kind(&self, means: Means) -> ItemKind {
        match means {
            Means::Decl(decl) => kind_of(self.program.decls[decl].kind),
            Means::Local(_) => ItemKind::Variable,
            Means::Param(_) => ItemKind::Class,
            Means::Module(_) => ItemKind::Module,
            _ => ItemKind::Text,
        }
    }

    /// The names that the cursor sees and that `keep` answers for.
    pub fn in_scope(&self, keep: impl Fn(Means) -> bool) -> Vec<Candidate> {
        let kept = self.names.iter().filter(|x| keep(x.1.means));
        let mut out: Vec<Candidate> = kept
            .map(|(name, seen)| Candidate {
                means: Some(seen.means),
                locality: seen.locality,
                ..Candidate::new(*name, self.kind(seen.means))
            })
            .collect();
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }

    /// The names of values that the cursor sees, with the prelude's own.
    pub fn values(&self) -> Vec<Candidate> {
        let mut out = self.in_scope(|x| self.is_value(x));
        // To the files of std it is a module of their own package.
        let is_std = self.sources.is_std(self.file);
        if self.lookup("prelude").is_none() && !is_std {
            out.push(Candidate {
                detail: "module prelude".to_string(),
                locality: 2,
                ..Candidate::new("prelude", ItemKind::Module)
            });
        }
        out
    }

    /// Whether the name alone can stand in an expression. A function in a
    /// type's body or in an impl is called through its type.
    pub fn is_value(&self, means: Means) -> bool {
        match means {
            Means::Decl(decl) => {
                let of = &self.program.decls[decl];
                of.kind != DeclKind::Member && of.holder.is_none()
            }
            Means::Local(id) => {
                let name = self.program.text(self.program.locals[id].name);
                name != "self" && !name.starts_with("__")
            }
            Means::Param(id) => self.program.text(self.program.types.params[id].name) != "self",
            Means::Module(_) | Means::Directory(_) => true,
            Means::Field { .. } | Means::Wildcard | Means::Old => false,
        }
    }

    pub fn is_type(&self, means: Means) -> bool {
        match means {
            Means::Decl(decl) => self.program.decls[decl].kind.is_type(),
            Means::Param(_) => true,
            _ => false,
        }
    }

    /// What the module `file` has that `keep` answers for: what it declares,
    /// and what it passes on with `pub import`.
    pub fn members(&self, file: FileId, keep: impl Fn(DeclId) -> bool) -> Vec<Candidate> {
        let names = &self.program.module_scope(file).names;
        let mut out = Vec::new();
        for (&name, binding) in names {
            let Some(decl) = binding.target.decl() else {
                continue;
            };
            let of = &self.program.decls[decl];
            let is_passed_on = !binding.imported || binding.visibility == Visibility::Public;
            let is_member = of.kind.is_type()
                || matches!(
                    of.kind,
                    DeclKind::Function | DeclKind::HostFunction | DeclKind::Once
                );
            let sees = self
                .program
                .sees(self.sources, self.file, binding.visibility, file);
            if is_passed_on && is_member && of.holder.is_none() && sees && keep(decl) {
                out.push(Candidate {
                    means: Some(Means::Decl(decl)),
                    ..Candidate::new(self.program.text(name), kind_of(of.kind))
                });
            }
        }
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }

    /// The functions that are called through the type `of`: those in its body,
    /// those of its impls, and the defaults of the interfaces that it
    /// implements.
    pub fn functions_of(&self, of: DeclId) -> BTreeMap<&'a str, DeclId> {
        let mut out = BTreeMap::new();
        let mut twice = HashSet::new();
        let answers = self.program.answers.keys();
        for (_, interface) in answers.filter(|x| x.0 == of) {
            for &member in self.interface_members(*interface) {
                let name = self.name_of(member);
                let has_default = self.program.member(member).is_some_and(|x| x.has_default);
                if !twice.insert(name) {
                    out.remove(name);
                } else if has_default {
                    out.insert(name, member);
                }
            }
        }
        // Of the impls that write one name, as `Add` for two types, the first.
        let mut own = HashSet::new();
        let blocks = self.program.impls.iter().map(|x| x.1);
        for block in blocks.filter(|x| x.receiver == Some(of)) {
            for &item in &block.items {
                let kind = self.program.decls[item].kind;
                let is_function = matches!(kind, DeclKind::Function | DeclKind::HostFunction);
                let is_seen = is_function && (block.interface.is_some() || self.sees(item));
                if is_seen && own.insert(self.name_of(item)) {
                    out.insert(self.name_of(item), item);
                }
            }
        }
        out
    }

    pub fn interface_members(&self, interface: DeclId) -> &'a [DeclId] {
        match self.program.type_decl(interface).map(|x| &x.shape) {
            Some(Shape::Interface { members, .. }) => members,
            _ => &[],
        }
    }

    fn methods(&self, of: impl IntoIterator<Item = DeclId>) -> Vec<Candidate> {
        let method = |x: DeclId| Candidate {
            means: Some(Means::Decl(x)),
            ..Candidate::new(self.name_of(x), ItemKind::Method)
        };
        of.into_iter().map(method).collect()
    }

    /// The interfaces that the type parameter `param` implements at the
    /// cursor. The `where` of a type or of an impl gives it to the parameter,
    /// and that of a function around the cursor to the function.
    fn bounds(&self, param: ParamId) -> Vec<DeclId> {
        let around = nomi_query::nodes_at(&self.sources[self.file], self.pos);
        let around = around.iter();
        let around = around.filter_map(|x| self.program.declared_by(self.file, x.head.id));
        let mut out = Vec::new();
        for decl in [None].into_iter().chain(around.map(Some)) {
            for bound in self.program.bounds_on(decl, param) {
                let of = self.program.types.as_named(bound).map(|x| x.0);
                out.extend(of.filter(|x| !out.contains(x)));
            }
        }
        out
    }

    /// What can follow `object.`.
    pub fn after(&self, object: &Node, is_changed: bool) -> Vec<Candidate> {
        match self.means(object) {
            Some(Means::Module(file)) => return self.members(file, |_| true),
            Some(Means::Param(param)) => {
                let bounds = self.bounds(param).into_iter();
                let members = bounds.flat_map(|x| self.interface_members(x));
                return self.methods(members.copied());
            }
            Some(Means::Decl(decl)) if self.program.decls[decl].kind == DeclKind::Interface => {
                let members = self.interface_members(decl).iter().copied();
                return self.methods(members.chain(self.functions_of(decl).into_values()));
            }
            Some(Means::Decl(decl)) if self.program.decls[decl].kind.is_type() => {
                return self.of_type(decl, is_changed);
            }
            None => {
                let name = match &object.kind {
                    NodeKind::Ident(x) => Some(&*x.name),
                    _ => None,
                };
                // A module of std that the file does not import yet.
                let module = name.and_then(|x| self.sources.find(&format!("std/{x}")));
                if let Some(file) = module {
                    return self.members(file, |_| true);
                }
                if let NodeKind::FilePath(path) = &object.kind {
                    return self.reached(path);
                }
            }
            Some(_) => {}
        }
        match self.type_of(object) {
            Some(ty) => self.field_items(self.reads(ty), Some(ty)),
            None => Vec::new(),
        }
    }

    /// What can follow the name of a type: its functions, its variants, and
    /// the fields of an application's. A `with` changes only a field.
    fn of_type(&self, decl: DeclId, is_changed: bool) -> Vec<Candidate> {
        let owner = self.owner(decl);
        let mut out = Vec::new();
        if self.program.apps.contains(&owner) {
            if let Some(ty) = self.declared(owner) {
                out = self.field_items(self.fields(ty), Some(ty));
            }
        }
        if is_changed {
            return out;
        }
        out.extend(self.methods(self.functions_of(owner).into_values()));
        for (key, &member) in &self.program.members {
            let kind = self.program.decls[member].kind;
            let is_it = matches!(kind, DeclKind::Variant | DeclKind::Once);
            if key.0 == owner && is_it && (kind == DeclKind::Variant || self.sees(member)) {
                out.push(Candidate {
                    means: Some(Means::Decl(member)),
                    ..Candidate::new(self.program.text(key.1), kind_of(kind))
                });
            }
        }
        out
    }

    /// The text of a type in a detail.
    pub fn shown(&self, ty: TypeId) -> String {
        let types = self.types.borrow();
        let values = Values {
            types: &types,
            ..Values::new(self.program)
        };
        values.named(ty)
    }

    /// Fields with their types, and with their docs when the cursor sees the
    /// name of the struct `of` that has them.
    pub fn field_items(&self, fields: Vec<Has>, of: Option<TypeId>) -> Vec<Candidate> {
        let sees = of.is_some_and(|x| match self.types.borrow().kind(x) {
            TypeKind::Named(decl, _) => {
                self.lookup(self.name_of(*decl)) == Some(Means::Decl(*decl))
            }
            _ => false,
        });
        let item = |x: Has| {
            let doc = x.written.filter(|_| sees).and_then(|(file, pos)| {
                let field = nomi_hover::tree::field_at(&self.sources[file], pos)?;
                Some(field.doc.to_string())
            });
            Candidate {
                locality: 0,
                detail: format!("{}: {}", x.name, self.shown(x.ty)),
                doc: doc.unwrap_or_default(),
                ty: Some(x.ty),
                ..Candidate::new(x.name, ItemKind::Field)
            }
        };
        fields.into_iter().map(item).collect()
    }
}
