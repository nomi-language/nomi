//! Who sees what a declaration names.
//!
//! A declaration's signature names only what every file that sees the
//! declaration sees, and a function in a type's body is seen by no more files
//! than the type. What an opaque type is made of nobody else sees, so it may
//! name anything.

use nomi_syntax::ast::{
    FieldAccess, GenericType, ImplBlock, Node, NodeKind, Param, QualifiedType, SimpleType,
    StructField, Syntax, TypeExpr, Visibility,
};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::diagnostic::{Diagnostic, Edit, Fix, Problem};
use crate::names::Name;
use crate::program::{DeclKind, Meaning, Means, Program, Shape};
use crate::source::Extent;
use crate::source::Sources;
use crate::types::{each_part, TypeKind};

use super::Rules;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unseen {
    /// A name of a file that this one does not see.
    Name {
        name: Name,
        /// Its file's name, for one that is private to it, or its package.
        private: bool,
        home: Box<str>,
        /// Whether its package is one that was fetched, whose text is not for
        /// the reader to edit.
        fetched: bool,
    },
    /// An item that a `pub import` lists and that is not public.
    Reexported {
        name: Name,
        level: Visibility,
        fetched: bool,
    },
    /// A declaration's signature names a type that fewer files see.
    Exposed {
        what: Box<str>,
        level: Visibility,
        name: Name,
        /// Whether a body declares it.
        in_body: bool,
    },
    /// A member of a type that fewer files see.
    Member {
        name: Name,
        public: bool,
        keyword: &'static str,
        owner: Name,
        owner_level: Visibility,
        /// How the type is declared, `opaque struct`.
        declared: Box<str>,
    },
}

pub(crate) fn word(level: Visibility) -> &'static str {
    match level {
        Visibility::Public => "public",
        Visibility::Internal => "internal",
        Visibility::Private => "private",
    }
}

/// More for a level that more files see.
pub(super) fn rank(level: Visibility) -> u8 {
    match level {
        Visibility::Private => 0,
        Visibility::Internal => 1,
        Visibility::Public => 2,
    }
}

impl Unseen {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Unseen::Name { private: true, .. } => "private-declaration",
            Unseen::Name { .. } => "internal-declaration",
            Unseen::Reexported { .. } => "reexport-not-public",
            Unseen::Exposed { in_body: true, .. } => "",
            Unseen::Exposed { .. } => "exposes-type",
            Unseen::Member { .. } => "member-more-visible-than-type",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let text = |x: &Name| program.text(*x);
        match self {
            Unseen::Name {
                name,
                private,
                home,
                ..
            } => match (private, &**home) {
                (true, _) => format!("`{}` is private to `{home}.nomi`", text(name)),
                (false, "") => format!("`{}` is internal to the program's own package", text(name)),
                (false, _) => format!("`{}` is internal to package `{home}`", text(name)),
            },
            Unseen::Reexported { name, level, .. } => format!(
                "`{}` is {}, and `pub import` re-exports public items only",
                text(name),
                word(*level)
            ),
            Unseen::Exposed {
                what,
                level,
                name,
                in_body,
            } => {
                let inside = match in_body {
                    true => ", which is declared inside a body",
                    false => "",
                };
                format!(
                    "{what} exposes {} type {}{inside}",
                    word(*level),
                    text(name)
                )
            }
            Unseen::Member {
                name,
                public,
                keyword,
                owner,
                owner_level,
                declared,
            } => {
                let (name, owner) = (text(name), text(owner));
                let (level, widen) = match public {
                    true => ("`pub`", format!("write `pub {declared} {owner}`")),
                    false => (
                        "internal",
                        format!("drop `private` from `{declared} {owner}`"),
                    ),
                };
                let narrow = match owner_level {
                    Visibility::Private => format!("write `private {keyword} {name}`"),
                    _ => "drop `pub`".to_string(),
                };
                format!(
                    "`{name}` is {level}, but its type `{owner}` is {}: {narrow}, or {widen}",
                    word(*owner_level)
                )
            }
        }
    }
}

/// A part of a declaration that names types.
#[derive(Clone, Copy)]
struct Shown<'n> {
    level: Visibility,
    /// "function return"
    what: &'n str,
    /// Whether the message says the declaration's level first.
    leveled: bool,
    /// The type whose body it is in, which is held to its level by itself.
    owner: Option<DeclId>,
}

impl<'a> Rules<'_, 'a> {
    /// Reports what this file names of others and does not see.
    pub(super) fn names_seen(&mut self) {
        let program = self.program();
        let mut found = Vec::new();
        for x in &program.files[self.file].imported {
            let pos = x.listed.map_or(x.pos, |x| x.pos);
            let again = x.listed.filter(|_| x.visibility == Visibility::Public);
            found.extend(x.target.decl().map(|decl| (pos, decl, again)));
        }
        let mut qualified = |pos: Pos| {
            if let Some(Means::Decl(decl)) = self.means(pos) {
                found.push((pos, decl, None));
            }
        };
        self.every(&mut |at| {
            if let Some(x) = at.cast::<FieldAccess>() {
                if matches!(self.means(x.object.head.pos), Some(Means::Module(_))) {
                    qualified(x.field.head.pos);
                }
            } else if let Some(x) = at.cast::<QualifiedType>() {
                // `other.Color.Red`: a variant is as visible as its enum.
                let of = x.module.rsplit_once('.').zip(at.head);
                let of = of.map(|((path, _), head)| head.pos.right(path.len() + 1));
                let of = of.filter(|&x| matches!(self.means(x), Some(Means::Decl(_))));
                qualified(of.unwrap_or(x.member.head.pos));
            }
        });
        let sources = self.declared.sources;
        for (pos, decl, again) in found {
            let of = &self.program().decls[decl];
            let (level, home, name) = (of.visibility, of.file, of.name);
            if !self.program().sees(sources, self.file, level, home) {
                let private = level == Visibility::Private;
                let unseen = Unseen::Name {
                    name,
                    private,
                    fetched: is_fetched(sources, home),
                    home: home_of(sources, home, private),
                };
                self.report(pos, Problem::Unseen(Box::new(unseen)));
            } else if let Some(x) = again.filter(|x| x.level != Visibility::Public) {
                let unseen = Unseen::Reexported {
                    name: x.name,
                    level: x.level,
                    fetched: is_fetched(sources, home),
                };
                self.report(pos, Problem::Unseen(Box::new(unseen)));
            }
        }
    }

    /// Reports the declarations of this file that name a type fewer files
    /// see.
    pub(super) fn exposures(&mut self) {
        for node in self.tree() {
            self.exposed(node, None);
            if let NodeKind::ImplBlock(x) = &node.kind {
                self.own_functions(node, x);
            }
        }
    }

    /// Those of a type in a block of its own, and of no interface.
    fn own_functions(&mut self, node: &'a Node, x: &'a ImplBlock) {
        if x.interface.is_some() {
            return;
        }
        let program = self.program();
        let mut blocks = program.impls_of(self.file);
        let block = blocks.find(|of| of.1.node == node.head.id);
        let owner = block.and_then(|of| of.1.receiver);
        drop(blocks);
        let Some(owner) = owner else {
            return;
        };
        for item in &x.items {
            self.member_level(item, owner);
            self.exposed(item, Some(owner));
        }
    }

    fn exposed(&mut self, node: &'a Node, owner: Option<DeclId>) {
        let decl = self
            .declared
            .program
            .by_node
            .get(&(self.file, node.head.id));
        let Some(&decl) = decl else {
            return;
        };
        let of = &self.program().decls[decl];
        let (level, opaque) = (of.visibility, of.opaque);
        let shown = |what, leveled| Shown {
            level,
            what,
            leveled,
            owner,
        };
        let mut items: &'a [Node] = &[];
        match &node.kind {
            NodeKind::FuncDef(x) => {
                self.params(decl, &x.params, shown("function parameter", false));
                self.written(
                    x.return_type_expr.as_deref(),
                    shown("function return", false),
                );
            }
            NodeKind::ExternFunc(x) => {
                self.params(decl, &x.params, shown("host function parameter", false));
                let ret = x.return_type_expr.as_deref();
                self.written(ret, shown("host function return", false));
            }
            NodeKind::OnceBinding(x) => match &x.type_annotation {
                Some(ty) => self.written(Some(ty), shown("once binding", true)),
                None => {
                    if let Meaning::Once(ty) = *self.program().meaning(decl) {
                        self.inferred(ty, node.head.pos, shown("once binding", true));
                    }
                }
            },
            NodeKind::StructDef(x) => {
                items = &x.items;
                if !opaque {
                    let program = self.program();
                    let shape = program.type_decl(decl).map(|x| &x.shape);
                    let types = match shape {
                        Some(Shape::Struct { fields, .. }) => {
                            fields.iter().map(|x| (x.pos, x.ty)).collect()
                        }
                        _ => Vec::new(),
                    };
                    self.fields(&x.fields, &types, shown("struct field", true));
                }
            }
            NodeKind::EnumDef(x) => {
                items = &x.items;
                for variant in x.variants.iter().filter(|_| !opaque) {
                    let id = (self.file, variant.head.id);
                    let of = self.declared.program.by_node.get(&id);
                    let types = match of.map(|&x| self.program().meaning(x)) {
                        Some(Meaning::Variant(x)) => {
                            x.fields.iter().map(|x| (x.pos, x.ty)).collect()
                        }
                        _ => Vec::new(),
                    };
                    let x = &variant.kind;
                    self.written(x.embedded_type_expr.as_deref(), shown("enum embed", true));
                    let data = x.data_type_expr.as_deref();
                    self.written(data, shown("enum variant data", true));
                    self.fields(&x.fields, &types, shown("enum variant field", true));
                }
            }
            NodeKind::TypeDef(x) => {
                items = &x.items;
                if !opaque {
                    let inner = x.inner_type_expr.as_deref();
                    self.written(inner, shown("distinct type inner", true));
                    for parent in &x.more_parents {
                        self.written(Some(parent), shown("subtype parent", true));
                    }
                }
            }
            NodeKind::ExternType(x) => items = &x.items,
            NodeKind::InterfaceDef(x) => {
                for method in x.methods.iter().map(|x| &x.kind) {
                    for param in &method.params {
                        let shown = shown("interface function parameter", true);
                        self.written(param.type_annotation.as_deref(), shown);
                    }
                    let ret = method.return_type_expr.as_deref();
                    self.written(ret, shown("interface function return", true));
                }
            }
            NodeKind::TypeAlias(x) => {
                let target = x.target_type_expr.as_deref();
                self.written(target, shown("type alias", true));
            }
            _ => {}
        }
        for item in items {
            self.member_level(item, decl);
            self.exposed(item, Some(decl));
        }
    }

    fn member_level(&mut self, item: &'a Node, owner: DeclId) {
        let keyword = match &item.kind {
            NodeKind::FuncDef(_) => "fn",
            NodeKind::ExternFunc(_) => "host fn",
            NodeKind::OnceBinding(_) => "once",
            _ => return,
        };
        let decl = self
            .declared
            .program
            .by_node
            .get(&(self.file, item.head.id));
        let Some(&decl) = decl else {
            return;
        };
        let program = self.program();
        let shape = program.type_decl(owner).map(|x| &x.shape);
        let (of, owner) = (&program.decls[decl], &program.decls[owner]);
        if rank(of.visibility) <= rank(owner.visibility) {
            return;
        }
        let opaque = match owner.opaque {
            true => "opaque ",
            false => "",
        };
        let kind = match owner.kind {
            DeclKind::Struct => "struct",
            DeclKind::Enum => "enum",
            DeclKind::HostType => "host type",
            _ if matches!(shape, Some(Shape::Subtype { .. })) => "subtype",
            _ => "type",
        };
        let unseen = Unseen::Member {
            name: of.name,
            public: of.visibility == Visibility::Public,
            keyword,
            owner: owner.name,
            owner_level: owner.visibility,
            declared: format!("{opaque}{kind}").into(),
        };
        let pos = of.pos;
        let private = owner.visibility == Visibility::Private;
        let start = item.head.span.start;
        let fix = (start.line == pos.line).then(|| {
            let name = program.text(of.name);
            let (title, text) = match private {
                true => (
                    format!("Write `private {keyword} {name}`"),
                    format!("private {keyword} "),
                ),
                false => ("Drop `pub`".to_string(), format!("{keyword} ")),
            };
            Fix::new(title, vec![Edit::new(start, pos, text)])
        });
        let at = Extent::of_name(pos, program.text(of.name));
        let found = Diagnostic::new(self.file, at, Problem::Unseen(Box::new(unseen)));
        self.declared
            .program
            .diagnostics
            .push(found.helped(None, fix));
    }

    fn params(&mut self, decl: DeclId, params: &'a [Param], shown: Shown<'_>) {
        let program = self.program();
        let types = match program.meaning(decl) {
            Meaning::Function(x) => program.types.as_func(x.ty).map(|x| x.params.clone()),
            _ => None,
        };
        let types = types.unwrap_or_default();
        for (i, param) in params.iter().enumerate() {
            match (&param.type_annotation, types.get(i)) {
                (Some(ty), _) => self.written(Some(ty), shown),
                (None, Some(&ty)) if param.default.is_some() => {
                    self.inferred(ty, param.pos, shown);
                }
                _ => {}
            }
        }
    }

    fn fields(
        &mut self,
        fields: &'a [Syntax<StructField>],
        types: &[(Pos, TypeId)],
        shown: Shown<'_>,
    ) {
        for field in fields {
            let pos = field.head.pos;
            match &field.kind.type_annotation {
                Some(ty) => self.written(Some(ty), shown),
                None => {
                    if let Some(x) = types.iter().find(|x| x.0 == pos) {
                        self.inferred(x.1, pos, shown);
                    }
                }
            }
        }
    }

    /// Reports each type that `ty` names and `shown` exposes.
    fn written(&mut self, ty: Option<&'a TypeExpr>, shown: Shown<'_>) {
        let Some(ty) = ty else {
            return;
        };
        let mut names = Vec::new();
        walk(ty.view(), &mut |head, shape| {
            let is_name =
                cast::<SimpleType>(shape).is_some() || cast::<GenericType>(shape).is_some();
            if let Some(head) = head.filter(|_| is_name) {
                if let Some(Means::Decl(decl)) = self.means(head.pos) {
                    names.push((head.pos, decl));
                }
            }
            true
        });
        for (pos, decl) in names {
            self.exposes(shown, decl, pos);
        }
    }

    /// [`Rules::written`], for the type of a value: what it is made of first.
    fn inferred(&mut self, ty: TypeId, pos: Pos, shown: Shown<'_>) {
        fn names(program: &Program, ty: TypeId, seen: &mut Vec<TypeId>, out: &mut Vec<DeclId>) {
            if seen.contains(&ty) {
                return;
            }
            seen.push(ty);
            let kind = program.types.kind(ty);
            each_part(kind, &mut |part| names(program, part, seen, out));
            if let TypeKind::Named(decl, _) = kind {
                let name = program.decls[*decl].name;
                if out.iter().all(|&x| program.decls[x].name != name) {
                    out.push(*decl);
                }
            }
        }
        let mut found = Vec::new();
        names(self.program(), ty, &mut Vec::new(), &mut found);
        for decl in found {
            self.exposes(shown, decl, pos);
        }
    }

    fn exposes(&mut self, shown: Shown<'_>, decl: DeclId, pos: Pos) {
        let program = self.program();
        let of = &program.decls[decl];
        let is_type = of.kind.is_type() || matches!(of.kind, DeclKind::Interface | DeclKind::Alias);
        let in_body = of.scope != program.files[of.file].scope;
        let level = match in_body {
            true => Visibility::Private,
            false => of.visibility,
        };
        if !is_type || rank(level) >= rank(shown.level) || shown.owner == Some(decl) {
            return;
        }
        let what = match shown.leveled {
            true => format!("{} {}", word(shown.level), shown.what).into(),
            false => shown.what.into(),
        };
        let unseen = Unseen::Exposed {
            what,
            level,
            name: of.name,
            in_body,
        };
        self.report(pos, Problem::Unseen(Box::new(unseen)));
    }
}

/// Whether the package of `file` was fetched.
pub(crate) fn is_fetched(sources: &Sources, file: FileId) -> bool {
    sources.package(file).is_some_and(|x| x.fetched)
}

/// The name of the file, or of its package.
pub(crate) fn home_of(sources: &Sources, file: FileId, private: bool) -> Box<str> {
    let of = &sources[file];
    match private {
        true => of.module.rsplit('/').next().unwrap_or_default().into(),
        false => of.package.clone(),
    }
}
