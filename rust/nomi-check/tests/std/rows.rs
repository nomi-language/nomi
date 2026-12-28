//! The checker's tables as the rows Go exports.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use nomi_check::arena::{DeclId, FileId, ImplId, ParamId, ScopeId, TypeId};
use nomi_check::program::{
    Binding, Decl, DeclKind, Field, Impl, ImplOrigin, Meaning, Member, Program, Shape, Target,
    TypeDecl, Variant,
};
use nomi_check::source::Sources;
use nomi_check::types::TypeKind;
use nomi_syntax::ast::{Node, NodeId, NodeKind, VariantKind, Visibility};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::shape::Shape as _;
use nomi_syntax::token::Pos;

use crate::json::{list, text, Object};

pub struct Writer<'a> {
    pub sources: &'a Sources,
    pub program: &'a Program,
    /// Go's names for a program's own files. A module of std has its path.
    pub names: BTreeMap<FileId, String>,
    /// Where each line starts, for the files that were asked about.
    lines: RefCell<HashMap<FileId, Rc<Vec<usize>>>>,
}

/// Go's name for a kind of symbol.
pub fn symbol_kind(kind: DeclKind) -> &'static str {
    match kind {
        DeclKind::Struct => "SymbolStruct",
        DeclKind::Enum => "SymbolEnum",
        DeclKind::Variant => "SymbolEnumVariant",
        DeclKind::Distinct | DeclKind::HostType => "SymbolType",
        DeclKind::Alias => "SymbolTypeAlias",
        DeclKind::Interface => "SymbolInterface",
        DeclKind::Member => "SymbolInterfaceMethod",
        DeclKind::Function | DeclKind::HostFunction => "SymbolFunction",
        DeclKind::Once => "SymbolOnce",
    }
}

fn visibility(of: Visibility) -> &'static str {
    match of {
        Visibility::Public => "public",
        Visibility::Internal => "internal",
        Visibility::Private => "private",
    }
}

impl<'a> Writer<'a> {
    pub fn new(sources: &'a Sources, program: &'a Program) -> Self {
        Writer {
            sources,
            program,
            names: BTreeMap::new(),
            lines: RefCell::default(),
        }
    }

    /// Where each line of `file` starts.
    pub fn lines(&self, file: FileId) -> Rc<Vec<usize>> {
        let mut lines = self.lines.borrow_mut();
        let of = lines.entry(file).or_insert_with(|| {
            let text = self.sources[file].text.as_bytes();
            let ends = text.iter().enumerate().filter(|(_, &b)| b == b'\n');
            Rc::new(std::iter::once(0).chain(ends.map(|(i, _)| i + 1)).collect())
        });
        Rc::clone(of)
    }

    /// Where `pos` is in the file's text.
    pub fn offset(&self, file: FileId, pos: Pos) -> Option<usize> {
        let lines = self.lines(file);
        let line = lines.get((pos.line as usize).checked_sub(1)?)?;
        Some(line + pos.col as usize - 1)
    }

    /// `std/option.nomi:1850-1856`: a position and the name that starts
    /// there.
    pub fn position(&self, file: FileId, pos: Pos) -> String {
        let name = self.file_name(file);
        let Some(start) = self.offset(file, pos) else {
            return name;
        };
        let text = &self.sources[file].text.as_bytes()[start..];
        let word = |b: &&u8| b.is_ascii_alphanumeric() || **b == b'_';
        let mut len = text.iter().take_while(word).count();
        if len > 0 && text.get(len) == Some(&b'?') {
            len += 1;
        }
        format!("{name}:{start}-{}", start + len)
    }

    fn at(&self, decl: DeclId) -> String {
        let decl = &self.program.decls[decl];
        self.position(decl.file, decl.pos)
    }

    fn name_row(&self, file: Option<FileId>, name: &str, binding: &Binding) -> String {
        let (kind, means, at) = match binding.target {
            Target::Decl(decl) => {
                let of = &self.program.decls[decl];
                let kind = symbol_kind(of.kind);
                (kind, self.program.text(of.name), self.at(decl))
            }
            Target::Module(module) => {
                // Go places an import's module in the file that imports it,
                // and one reached by a path below the import in its own.
                let home = if name.contains("::") {
                    Some(module)
                } else {
                    file
                };
                let home = home.map_or(String::new(), |x| self.position(x, Pos::default()));
                ("SymbolModule", name, home)
            }
            Target::Unresolved => ("unresolved", name, String::new()),
            Target::Directory(_) => ("directory", name, String::new()),
        };
        let mut row = Object::default();
        row.put_text("row", "name");
        if let Some(file) = file {
            row.put_text("file", &self.file_name(file));
        }
        row.put_text("name", name);
        let mut target = Object::default();
        target.put_text("kind", kind);
        target.put_text("name", means);
        target.put_text("at", &at);
        row.put("means", target.done());
        row.put_text("visibility", visibility(binding.visibility));
        if let (Target::Decl(decl), false) = (binding.target, binding.imported) {
            if let Some(ty) = self.decl_type(decl) {
                row.put_text("type", &ty);
            }
        }
        row.done()
    }

    pub fn file_name(&self, file: FileId) -> String {
        let own = self.names.get(&file).cloned();
        own.unwrap_or_else(|| format!("{}.nomi", self.sources[file].module))
    }

    fn scope(&self, file: Option<FileId>, scope: ScopeId) -> Vec<String> {
        let names = self.program.scopes[scope].names.iter();
        let rows = names.map(|(&name, x)| self.name_row(file, self.program.text(name), x));
        rows.collect()
    }

    /// A row for each name of a file's own scope.
    pub fn names(&self, file: FileId) -> Vec<String> {
        self.scope(Some(file), self.program.files[file].scope)
    }

    pub fn prelude(&self) -> Vec<String> {
        let prelude = self.program.prelude;
        prelude.map_or(Vec::new(), |scope| self.scope(None, scope))
    }

    pub fn ty(&self, ty: TypeId) -> String {
        self.program.canonical(self.sources, ty)
    }

    /// The type Go gives a declaration's symbol.
    pub fn decl_type(&self, decl: DeclId) -> Option<String> {
        let program = self.program;
        let ty = match program.meaning(decl) {
            Meaning::Type(of) => match (&of.shape, &of.params[..]) {
                (Shape::Alias { target }, []) => *target,
                (Shape::Alias { target }, params) => {
                    let name = program.text(program.decls[decl].name);
                    let params = params.iter().map(|&x| {
                        let name = program.types.params[x].name;
                        format!("'{}", program.text(name))
                    });
                    let params: Vec<String> = params.collect();
                    let target = self.ty(*target);
                    return Some(format!("alias {name}<{}> = {target}", params.join(", ")));
                }
                _ => return Some(program.declared(self.sources, decl)),
            },
            Meaning::Variant(x) => x.ty,
            Meaning::Function(x) => x.ty,
            Meaning::Once(ty) => *ty,
            Meaning::Member(_) | Meaning::Unknown => return None,
        };
        let mut untyped = false;
        program.types.walk(ty, &mut |kind| {
            untyped |= matches!(kind, TypeKind::Unknown);
        });
        (!untyped).then(|| self.ty(ty))
    }

    pub fn param(&self, param: ParamId) -> String {
        let mut out = self.bounded(param, usize::MAX);
        if let Some(default) = self.program.types.params[param].default {
            out.put_text("Default", &self.ty(default));
        }
        out.done()
    }

    /// A type parameter with its first `written` bounds.
    fn bounded(&self, param: ParamId, written: usize) -> Object {
        let of = &self.program.types.params[param];
        let mut out = Object::default();
        out.put_text("Name_", self.program.text(of.name));
        let bounds = of.bounds.iter().take(written).map(|&x| text(&self.ty(x)));
        out.put_list("Bounds", bounds.collect());
        let texts = of.written.iter().take(written).map(|x| text(x));
        out.put_list("AsWritten", texts.collect());
        out
    }

    fn params(&self, params: &[ParamId]) -> Vec<String> {
        params.iter().map(|&x| self.param(x)).collect()
    }

    /// A row for each declaration of `file`, each type parameter and each
    /// name an import writes.
    pub fn declarations(&self, file: FileId) -> Vec<String> {
        let mut rows = Vec::new();
        let decls = self.program.decls.iter().filter(|(_, x)| x.file == file);
        for (decl, of) in decls {
            // Go has no row for an alias in a block.
            let local = of.scope != self.program.files[file].scope;
            if local && of.kind == DeclKind::Alias {
                continue;
            }
            rows.extend(self.decl_row(decl, of));
        }
        for x in &self.program.files[file].imported {
            let kind = match x.target {
                Target::Decl(decl) => row_kind(self.program.decls[decl].kind),
                _ => None,
            };
            if let Some(kind) = kind {
                let mut row = Object::default();
                row.put_text("row", kind);
                row.put_text("at", &self.position(file, x.pos));
                row.put_text("name", self.program.text(x.name));
                row.put_text("visibility", visibility(x.visibility));
                rows.push(row.done());
            }
        }
        rows.extend(self.param_rows(file));
        rows
    }

    fn param_row(&self, at: &str, param: ParamId, written: usize) -> String {
        let name = self.program.text(self.program.types.params[param].name);
        let mut row = Object::default();
        row.put_text("row", "type");
        row.put_text("at", at);
        row.put_text("name", name);
        row.put_text("visibility", "internal");
        row.put_text("type", &format!("'{name}"));
        row.put("definition", self.bounded(param, written).done());
        row.done()
    }

    fn param_rows(&self, file: FileId) -> Vec<String> {
        let mut rows = Vec::new();
        let program = self.program;
        let mut made = HashSet::new();
        for (id, of) in program.impls.iter().filter(|(_, x)| x.file == file) {
            let Some(head) = program.head(id) else {
                continue;
            };
            let shape = of.receiver.and_then(|x| program.type_decl(x));
            let shape = shape.map(|x| &x.shape);
            if matches!(shape, Some(Shape::Distinct { .. })) && of.origin == ImplOrigin::Block {
                made.extend(&head.params);
            }
            let place = match of.origin {
                ImplOrigin::Derive | ImplOrigin::NameOnlyDebug => ":ImplBlock.Generics",
                ImplOrigin::OwnOptionFrom => "/1:FuncDef.TypeParams",
                _ => continue,
            };
            let own = of.origin == ImplOrigin::OwnOptionFrom;
            for (i, &param) in head.params.iter().enumerate() {
                let at = format!("{}{place}.{i}", self.made_key(id));
                rows.push(self.param_row(&at, param, if own { 0 } else { 1 }));
                if !own {
                    made.insert(param);
                }
            }
        }
        let written = program.types.params.iter();
        let written = written.filter(|(_, x)| x.file == file && x.twin_of.is_none());
        for (param, of) in written {
            if made.contains(&param) || program.text(of.name) == "self" {
                continue;
            }
            if let Some(written) = self.bounds_shown(file, of.pos) {
                let at = self.position(file, of.pos);
                rows.push(self.param_row(&at, param, written));
            }
        }
        rows
    }

    /// The bounds Go's row for a type's own parameter at `pos` shows, or None
    /// where Go has no row. A `type`, `subtype` and `typealias` have none, nor
    /// does an impl for one. The bounds of a type's `where` show only when
    /// the type has functions of its own.
    fn bounds_shown(&self, file: FileId, pos: Pos) -> Option<usize> {
        for node in &self.sources[file].tree {
            let (params, items): (_, &[Node]) = match &node.kind {
                NodeKind::StructDef(x) => (&x.type_params, &x.items),
                NodeKind::EnumDef(x) => (&x.type_params, &x.items),
                NodeKind::ExternType(x) => (&x.type_params, &x.items),
                NodeKind::InterfaceDef(x) => (&x.type_params, &[]),
                NodeKind::TypeDef(x) if x.type_params.iter().any(|x| x.pos == pos) => return None,
                NodeKind::TypeAlias(x) if x.type_params.iter().any(|x| x.pos == pos) => {
                    return None
                }
                _ => continue,
            };
            if let Some(param) = params.iter().find(|x| x.pos == pos) {
                let own = items.iter().any(|x| matches!(x.kind, NodeKind::FuncDef(_)));
                return Some(if own { usize::MAX } else { param.bounds.len() });
            }
        }
        Some(usize::MAX)
    }

    /// Go's key of an impl the checker made: `std/bits.nomi:~impl Debug for
    /// Bits`.
    pub fn made_key(&self, id: ImplId) -> String {
        let of = &self.program.impls[id];
        let name = |decl: Option<DeclId>| {
            decl.map_or("", |x| self.program.text(self.program.decls[x].name))
        };
        let receiver = name(of.receiver);
        let params = of.receiver.and_then(|x| self.program.type_decl(x));
        let params = params.map_or(Vec::new(), |x| {
            let names = x.params.iter().map(|&x| self.program.types.params[x].name);
            names.map(|x| self.program.text(x)).collect()
        });
        let mut whole = receiver.to_string();
        if !params.is_empty() {
            whole = format!("{receiver}<{}>", params.join(", "));
        }
        let interface = match of.origin {
            ImplOrigin::OwnOptionFrom => String::new(),
            ImplOrigin::OptionFrom => format!("OptionFrom<base({receiver})> for "),
            _ => format!("{} for ", name(of.interface)),
        };
        format!("{}:~impl {interface}{whole}", self.file_name(of.file))
    }

    /// Where a declaration is, by its name or by the impl the checker made it
    /// for.
    pub fn decl_at(&self, decl: DeclId) -> String {
        let of = &self.program.decls[decl];
        match (of.node, of.holder) {
            (None, Some(id)) => match self.program.impls[id].origin {
                ImplOrigin::OptionFrom => format!("{}/2:FuncDef", self.made_key(id)),
                _ => format!("{}:ImplBlock", self.made_key(id)),
            },
            _ => self.at(decl),
        }
    }

    /// Go's key of a node: its text's place and its type.
    pub fn node_key(&self, file: FileId, node: &Node) -> String {
        let name = self.file_name(file);
        let kind = node.kind.name();
        let span = node.head.span;
        let start = self.offset(file, span.start).unwrap_or_default();
        let end = self.offset(file, span.end).unwrap_or_default();
        format!("{name}:{start}-{end}:{kind}")
    }

    /// The function or `once` an impl holds as `id`.
    pub fn item_node(&self, of: &Impl, id: NodeId) -> Option<&'a Node> {
        let tree = &self.sources[of.file].tree;
        let holder = tree.iter().find(|x| x.head.id == of.node)?;
        let items: &[Node] = match &holder.kind {
            NodeKind::ImplBlock(x) => &x.items,
            NodeKind::StructDef(x) => &x.items,
            NodeKind::EnumDef(x) => &x.items,
            NodeKind::TypeDef(x) => &x.items,
            NodeKind::ExternType(x) => &x.items,
            _ => &[],
        };
        items.iter().find(|x| x.head.id == id)
    }

    fn decl_row(&self, decl: DeclId, of: &Decl) -> Option<String> {
        let program = self.program;
        let kind = row_kind(of.kind)?;
        let held = of.holder.map(|id| (id, &program.impls[id]));
        let at = self.decl_at(decl);
        let mut row = Object::default();
        row.put_text("row", kind);
        row.put_text("at", &at);
        row.put_text("name", program.text(of.name));
        row.put_text("visibility", visibility(of.visibility));
        let named = |x: DeclId| program.text(program.decls[x].name);
        if let Some((_, held)) = held {
            if let Some(receiver) = held.receiver {
                row.put_text("of", named(receiver));
            }
            if let Some(interface) = held.interface {
                if program.members.contains_key(&(interface, of.name)) {
                    row.put_text("implements", named(interface));
                }
            }
        }
        if let Some(parent) = of.parent {
            row.put_text("interface", named(parent));
        }
        row.put_true("opaque", of.opaque);
        if let Some(ty) = self.decl_type(decl) {
            row.put_text("type", &ty);
            if let Meaning::Function(x) = program.meaning(decl) {
                let origin = held.map(|x| x.1.origin);
                let own = origin == Some(ImplOrigin::OwnOptionFrom);
                let written = if own { 0 } else { usize::MAX };
                let params = program.params_in(self.sources, x.ty);
                let params = params.iter().map(|&x| self.bounded(x, written).done());
                row.put_list("type_params", params.collect());
            }
            if let Some(ty) = program.type_decl(decl) {
                row.put("definition", self.definition(decl, of, ty));
            }
        }
        Some(row.done())
    }

    fn fields(&self, fields: &[Field]) -> String {
        list(fields.iter().map(|x| {
            let mut out = Object::default();
            out.put_text("Name", self.program.text(x.name));
            out.put_text("Type", &self.ty(x.ty));
            out.put_true("HasDefault", x.has_default);
            out.done()
        }))
    }

    /// What Go's type for a declaration holds.
    fn definition(&self, decl: DeclId, of: &Decl, ty: &TypeDecl) -> String {
        let program = self.program;
        let name = program.text(of.name);
        let origin = &*self.sources[of.file].module;
        let mut out = Object::default();
        let bare = !program.declared(self.sources, decl).contains("::");
        let generics = |out: &mut Object| {
            let names = ty.params.iter().map(|&x| program.types.params[x].name);
            out.put_list("TypeParams", names.map(|x| text(program.text(x))).collect());
            out.put_list("TypeParamDefs", self.params(&ty.params));
        };
        let home = format!("<root>/{}", self.file_name(of.file));
        // Go keeps the file only for a type that others may not take apart.
        let opaque = |out: &mut Object| {
            if of.opaque {
                out.put_true("Opaque", true);
                out.put_text("OwningSourceFile", &home);
            }
        };
        match &ty.shape {
            Shape::Host if ty.params.is_empty() => {
                out.put_text("Name_", name);
                if !bare {
                    out.put_text("Origin", origin);
                }
                return out.done();
            }
            Shape::Alias { target } if ty.params.is_empty() => {
                let types = |items: &[TypeId]| list(items.iter().map(|&x| text(&self.ty(x))));
                match program.types.kind(*target) {
                    TypeKind::Func(f) => {
                        out.put("Params", types(&f.params));
                        out.put_text("Return", &self.ty(f.ret));
                    }
                    TypeKind::Tuple(items) => {
                        out.put("Elems", types(items));
                    }
                    TypeKind::Conjunction(items) => {
                        out.put("Members", types(items));
                    }
                    TypeKind::Named(target, args) if args.is_empty() => {
                        let of = &program.decls[*target];
                        return match program.type_decl(*target) {
                            Some(ty) => self.definition(*target, of, ty),
                            None => out.done(),
                        };
                    }
                    _ => {}
                }
                return out.done();
            }
            Shape::Alias { target } => {
                out.put_text("Name", name);
                out.put_list("Params", self.params(&ty.params));
                out.put_text("Target", &self.ty(*target));
                return out.done();
            }
            _ => {}
        }
        out.put_text("Origin", origin);
        out.put_text("Name", name);
        match &ty.shape {
            Shape::Struct { fields, .. } => {
                out.put("Fields", self.fields(fields));
                generics(&mut out);
                opaque(&mut out);
                self.rule(of, &mut out);
            }
            Shape::Enum { variants } => {
                let variants = variants.iter().map(|&x| self.variant(x));
                out.put("Variants", list(variants));
                generics(&mut out);
                opaque(&mut out);
            }
            Shape::Distinct {
                inner,
                written_as_parts,
                ..
            } => {
                if let Some(inner) = inner {
                    out.put_text("Inner", &self.ty(*inner));
                }
                out.put_true("WrittenAsParts", *written_as_parts);
                opaque(&mut out);
                generics(&mut out);
                self.rule(of, &mut out);
            }
            Shape::Subtype { parents, .. } => {
                if let Some(&parent) = parents.first() {
                    out.put_text("Inner", &self.ty(parent));
                }
                opaque(&mut out);
                generics(&mut out);
                self.rule(of, &mut out);
                out.put_true("Subtype", true);
                let more = parents.iter().skip(1).map(|&x| text(&self.ty(x)));
                out.put_list("MoreParents", more.collect());
            }
            Shape::Host => {
                out.put_true("Opaque", true);
                generics(&mut out);
            }
            Shape::Interface { members, .. } => {
                let members = members.iter().map(|&x| self.method(x));
                out.put("Methods", list(members));
                generics(&mut out);
                let mut own = Object::default();
                own.put_text("Name_", "self");
                out.put("SelfParam", own.done());
            }
            Shape::Alias { .. } | Shape::Unknown => {}
        }
        out.done()
    }

    fn variant(&self, decl: DeclId) -> String {
        let mut out = Object::default();
        out.put_text("Name", self.program.text(self.program.decls[decl].name));
        let Meaning::Variant(x) = self.program.meaning(decl) else {
            return out.done();
        };
        let Variant {
            kind,
            data,
            fields,
            embedded,
            ..
        } = x;
        let kind = match kind {
            VariantKind::Bare => None,
            VariantKind::Positional => Some("VariantPositional"),
            VariantKind::Struct => Some("VariantStruct"),
            VariantKind::Embedded => Some("VariantEmbedded"),
        };
        if let Some(kind) = kind {
            out.put_text("Kind", kind);
        }
        if let Some(data) = data {
            out.put_text("DataType", &self.ty(*data));
        }
        if !fields.is_empty() {
            out.put("Fields", self.fields(fields));
        }
        if let Some(embedded) = embedded {
            out.put_text("Embedded", &self.ty(*embedded));
        }
        out.put_true("WrittenAsParts", x.written_as_parts);
        out.done()
    }

    fn method(&self, decl: DeclId) -> String {
        let mut out = Object::default();
        out.put_text("Name", self.program.text(self.program.decls[decl].name));
        let Meaning::Member(x) = self.program.meaning(decl) else {
            return out.done();
        };
        let Member {
            params,
            param_names,
            ret,
            ..
        } = x;
        let names = param_names.iter();
        let names = names.map(|x| text(x.map_or("", |x| self.program.text(x))));
        out.put("ParamNames", list(names));
        out.put("Params", list(params.iter().map(|&x| text(&self.ty(x)))));
        if let Some(ret) = ret {
            out.put_text("Return", &self.ty(*ret));
        }
        out.put_true("HasDefault", x.has_default);
        out.put_true("Open", x.open);
        out.put_true("Extern", x.host);
        out.done()
    }

    /// A type's rule as Go keeps it: its text with each run of space as one.
    fn rule(&self, of: &Decl, out: &mut Object) {
        let source = &self.sources[of.file];
        let node = source.tree.iter().find(|x| Some(x.head.id) == of.node);
        let rule = match node.map(|x| &x.kind) {
            Some(NodeKind::StructDef(x)) => &x.rule,
            Some(NodeKind::TypeDef(x)) => &x.rule,
            _ => return,
        };
        let Some(rule) = rule else {
            return;
        };
        let span = rule.head.span;
        let start = self.offset(of.file, span.start);
        let end = self.offset(of.file, span.end);
        if let (Some(start), Some(end)) = (start, end) {
            let one = one_statement(rule);
            out.put_text("Rule", &rule_text(&source.text[start..end], one));
        }
    }
}

/// Which row a declaration has. A variant has none of its own.
fn row_kind(kind: DeclKind) -> Option<&'static str> {
    match kind {
        DeclKind::Function | DeclKind::HostFunction | DeclKind::Member => Some("function"),
        DeclKind::Once => Some("once"),
        DeclKind::Variant => None,
        kind if kind.is_type() => Some("type"),
        _ => None,
    }
}

/// Whether a rule is a lambda of one statement.
fn one_statement(rule: &Node) -> bool {
    match &rule.kind {
        NodeKind::Lambda(x) => x.body.kind.stmts.len() == 1,
        _ => false,
    }
}

/// A rule on one line when it still parses there, and as written otherwise.
fn rule_text(written: &str, one_statement: bool) -> String {
    if !written.contains('\n') {
        return written.to_string();
    }
    let words: Vec<&str> = written.split_whitespace().collect();
    let mut joined = words.join(" ");
    if one_statement {
        joined = joined.strip_suffix(" end").unwrap_or(&joined).to_string();
    }
    if parse_file(&lex(format!("rule = {joined}\n").as_bytes())).is_ok() {
        return joined;
    }
    let depth = |line: &str| line.len() - line.trim_start().len();
    let last = written.lines().last().map_or(0, depth);
    let lines = written.lines();
    let lines = lines.map(|x| x.get(last.min(depth(x))..).unwrap_or_default());
    lines.collect::<Vec<_>>().join("\n")
}
