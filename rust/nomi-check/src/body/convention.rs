//! How names are written, and where a file's statements go.
//!
//! A type's name is PascalCase and a value's or a function's snake_case. A
//! name ends in `?` when it is of a function that returns `Bool`, which must
//! have it, or holds a `Bool` or such a function, which may. A declaration's
//! signature says that of a function ([`crate::declare`]); a value's type is
//! known when its file is checked.

use nomi_syntax::ast::{ImportStmt, Node, NodeKind, Param, Syntax, TypeParam, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{FileId, TypeId};
use crate::diagnostic::{Case, Problem};
use crate::names::{is_pascal_case, is_snake_case};
use crate::program::{DeclKind, LocalKind, Meaning, Shape};
use crate::scope::{imports, name_of};

use super::Checker;

impl<'a> Checker<'_, 'a> {
    pub(super) fn conventions(&mut self, file: FileId) {
        let nodes = &self.declared.sources[file].tree;
        for node in nodes {
            self.declares(file, node);
        }
        self.imports_come_first(file, nodes, true);
    }

    fn declares(&mut self, file: FileId, node: &Node) {
        let pos = node.head.pos;
        let params = |c: &mut Self, params: &[Param], what| {
            for x in params {
                c.snake(file, x.pos, &x.name, what);
            }
        };
        let types = |c: &mut Self, params: &[TypeParam]| {
            for x in params {
                c.pascal(file, x.pos, &x.name, "type parameter");
            }
        };
        match &node.kind {
            NodeKind::FuncDef(x) => {
                self.snake(file, pos, &x.name, "function name");
                params(self, &x.params, "parameter name");
            }
            NodeKind::ExternFunc(x) => {
                self.snake(file, pos, &x.name, "host function name");
                params(self, &x.params, "parameter name");
            }
            NodeKind::StructDef(x) => {
                self.pascal(file, pos, &x.name, "struct name");
                for field in &x.fields {
                    self.snake(file, field.head.pos, &field.kind.name, "struct field name");
                }
                types(self, &x.type_params);
            }
            NodeKind::EnumDef(x) => {
                self.pascal(file, pos, &x.name, "enum name");
                for variant in &x.variants {
                    if variant.kind.kind == VariantKind::Embedded {
                        continue;
                    }
                    let name = &variant.kind.name;
                    self.pascal(file, variant.head.pos, name, "enum variant name");
                    for field in &variant.kind.fields {
                        let name = &field.kind.name;
                        self.snake(file, field.head.pos, name, "enum variant field name");
                    }
                }
                types(self, &x.type_params);
            }
            NodeKind::InterfaceDef(x) => {
                self.pascal(file, pos, &x.name, "interface name");
                for method in &x.methods {
                    let name = &method.kind.name;
                    self.snake(file, method.head.pos, name, "interface function name");
                    params(
                        self,
                        &method.kind.params,
                        "interface function parameter name",
                    );
                }
                types(self, &x.type_params);
            }
            NodeKind::TypeAlias(x) => self.pascal(file, pos, &x.name, "type alias name"),
            NodeKind::TypeDef(x) => self.pascal(file, pos, &x.name, "distinct type name"),
            NodeKind::OnceBinding(x) => self.snake(file, pos, &x.name, "once binding name"),
            _ => {}
        }
        for import in imports(std::slice::from_ref(node)) {
            self.import_names(file, import.stmt);
        }
    }

    fn import_names(&mut self, file: FileId, x: &ImportStmt) {
        let is_type = |x: &Node| matches!(x.kind, NodeKind::TypeIdent(_));
        for node in &x.module_path {
            let what = "import path segment";
            match is_type(node) {
                true => self.pascal(file, node.head.pos, name_of(node), what),
                false => self.bare(file, node.head.pos, name_of(node), what),
            }
        }
        for node in &x.names {
            let what = "imported name";
            match is_type(node) {
                true => self.pascal(file, node.head.pos, name_of(node), what),
                false => self.snake(file, node.head.pos, name_of(node), what),
            }
        }
        let what = "import alias";
        for (node, alias) in x.names.iter().zip(&x.aliases) {
            let Some(alias) = alias else {
                continue;
            };
            let (pos, name) = (alias.head.pos, name_of(alias));
            let scope = self.program().files[file].scope;
            let found = self.intern(name);
            let of = self.program().scopes[scope].names.get(&found);
            let kind = of.and_then(|x| x.target.decl());
            let kind = kind.map(|x| self.program().decls[x].kind);
            let names_type = kind.is_some_and(|x| x.is_type() || x == DeclKind::Variant);
            if names_type {
                self.pascal(file, pos, name, what);
            } else if !name_of(node).ends_with('?') {
                self.bare(file, pos, name, what);
            } else if !name.ends_with('?') {
                let problem = Problem::MissingQuestionMark { name: name.into() };
                self.declared.report(file, pos, 0, problem);
            } else {
                self.snake(file, pos, name, what);
            }
        }
        if let Some(alias) = &x.module_alias {
            self.bare(file, alias.head.pos, name_of(alias), what);
        }
    }

    /// Holds a type's name to PascalCase. One may have dots, `Json.Error`.
    fn pascal(&mut self, file: FileId, pos: Pos, name: &str, what: &'static str) {
        let dotted = name.contains('.');
        if name.is_empty() || name.split('.').all(is_pascal_case) {
            return;
        }
        let case = match dotted {
            true => Case::PascalParts,
            false => Case::Pascal,
        };
        self.miscased(file, pos, name, what, case);
    }

    /// Holds a value's or a function's name to snake_case. Its type says
    /// whether it may end in `?`.
    pub(super) fn snake(&mut self, file: FileId, pos: Pos, name: &str, what: &'static str) {
        if !name.is_empty() && !is_snake_case(name) {
            self.miscased(file, pos, name, what, Case::Snake);
        }
    }

    fn miscased(&mut self, file: FileId, pos: Pos, name: &str, what: &'static str, case: Case) {
        let name = name.into();
        let problem = Problem::NameCase {
            what,
            name,
            case,
            of_function: false,
        };
        self.declared.report(file, pos, 0, problem);
    }

    /// Holds a name without a type, which has no `?`, to snake_case.
    fn bare(&mut self, file: FileId, pos: Pos, name: &str, what: &'static str) {
        if !name.ends_with('?') {
            return self.snake(file, pos, name, what);
        }
        let problem = Problem::StrayQuestionMark {
            name: name.into(),
            what,
            ty: None,
        };
        self.declared.report(file, pos, 0, problem);
    }

    /// Reports each name of a value that `file` declares which ends in `?`
    /// and is neither a `Bool` nor a function that returns one.
    pub(super) fn value_names(&mut self, file: FileId) {
        let program = &*self.declared.program;
        let asks = |x| program.text(x).ends_with('?');
        let mut found = Vec::new();
        for (_, x) in program.locals.iter().filter(|x| x.1.file == file) {
            if let (Some(ty), true) = (x.ty, asks(x.name)) {
                let what = match x.kind {
                    LocalKind::Param => "parameter name",
                    LocalKind::Binding => "binding name",
                };
                found.push((x.pos, x.name, what, ty));
            }
        }
        for (id, x) in program.decls.iter().filter(|x| x.1.file == file) {
            let fields = match program.meaning(id) {
                Meaning::Once(ty) if asks(x.name) => {
                    found.push((x.pos, x.name, "once binding name", *ty));
                    continue;
                }
                Meaning::Type(of) => match &of.shape {
                    Shape::Struct { fields, .. } => fields,
                    _ => continue,
                },
                Meaning::Variant(of) => &of.fields,
                _ => continue,
            };
            let fields = fields.iter().filter(|x| asks(x.name));
            found.extend(fields.map(|x| (x.pos, x.name, "field name", x.ty)));
        }
        found.sort_by_key(|x| (x.0.line, x.0.col));
        for (pos, name, what, ty) in found {
            let name = self.text(name).into();
            self.value_name(file, pos, name, what, ty);
        }
    }

    /// Reports `name`, of a value of `ty`, when it ends in `?` and may not.
    pub(super) fn value_name(
        &mut self,
        file: FileId,
        pos: Pos,
        name: Box<str>,
        what: &'static str,
        ty: TypeId,
    ) {
        if !name.ends_with('?') {
            return;
        }
        let ty = self.resolved(ty);
        if !self.program().may_answer(ty) {
            let ty = Some(ty);
            let problem = Problem::StrayQuestionMark { name, what, ty };
            self.declared.report(file, pos, 0, problem);
        }
    }

    /// Reports each import after another statement, in a file and in its
    /// functions' bodies.
    fn imports_come_first(&mut self, file: FileId, nodes: &[Node], of_file: bool) {
        let mut others = false;
        for node in nodes {
            let first = imports(std::slice::from_ref(node)).next();
            if let Some(import) = first {
                if others {
                    let path: Vec<&str> = import.stmt.module_path.iter().map(name_of).collect();
                    let problem = Problem::LateImport {
                        path: path.join("::").into(),
                        of_file,
                    };
                    self.declared.report(file, import.head.pos, 0, problem);
                }
                continue;
            }
            others = !matches!(node.kind, NodeKind::ImportBlock(_)) || others;
            if let NodeKind::FuncDef(x) = &node.kind {
                if let Some(body) = &x.body {
                    let body: &Syntax<_> = body;
                    self.imports_come_first(file, &body.kind.stmts, false);
                }
            }
        }
    }

    /// Reports a statement written where a file has declarations.
    pub(super) fn loose_statement(&mut self, file: FileId, node: &Node) {
        let mut name = None;
        let what = match &node.kind {
            NodeKind::With(_) => {
                let problem = Problem::LooseWith;
                return self.declared.report(file, node.head.pos, 0, problem);
            }
            NodeKind::Binding(x) => {
                name = Some(x.name.clone()).filter(|x| **x != *"_");
                "a binding"
            }
            NodeKind::PatternDestructure(_) | NodeKind::PatternBinding(_) => {
                "a destructuring binding"
            }
            NodeKind::ExprStmt(_) => "an expression",
            NodeKind::Assertion(_) | NodeKind::Defer(_) | NodeKind::Return(_) => "this statement",
            _ => return,
        };
        let problem = Problem::LooseStatement { what, name };
        let start = match node.head.span.is_known() {
            true => node.head.span.start,
            false => super::syntax::starts_at(node),
        };
        self.declared
            .report_to(file, start, node.head.span.end, problem);
    }
}
