//! One program as the builder asks about it: the tables its types and
//! declarations go in, filled from the export as they are reached.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use nomi_build::body::{Body, Embedded, Site};
use nomi_build::input::*;

use super::source::{split_file, Source, Std};
use super::tree::{self, SiteOf};
use super::Program;
use crate::json::Json;

/// A node, and the module it is in.
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub source: &'a Source<'a>,
    pub node: &'a Json<'a>,
}

/// A test, and what its groups have before it.
#[derive(Clone)]
pub struct TestCase<'a> {
    pub source: &'a Source<'a>,
    pub body: &'a Json<'a>,
    pub setups: Vec<&'a Json<'a>>,
    /// The table of the group, and the row this one is of.
    pub row: Option<(&'a Json<'a>, &'a Json<'a>)>,
    pub context: Option<&'a Json<'a>>,
    /// It is in the comment of a declaration.
    pub in_comment: bool,
    /// Its place among the cases of its body, and that of what its group
    /// gives the `boot` among the startups.
    pub nth: usize,
    pub startup: Option<u32>,
}

#[derive(Default)]
struct State<'a> {
    types: HashMap<String, Ty>,
    type_ids: HashMap<String, TypeId>,
    /// The modules that are indexed.
    seen: Vec<*const Source<'a>>,
    files: HashMap<String, FileId>,
    /// By the key of the declaration and by that of its name.
    fns: HashMap<String, FnId>,
    fn_nodes: HashMap<FnId, At<'a>>,
    onces: HashMap<String, OnceId>,
    once_nodes: HashMap<OnceId, At<'a>>,
    impl_nodes: Vec<(ImplId, At<'a>)>,
    /// The paths of the types a file declares, by `file:Name`.
    type_paths: HashMap<String, Str>,
}

pub struct World<'a> {
    tables: Tables,
    pub user: &'a Source<'a>,
    std: &'static Std,
    entry: String,
    /// What the names of the program's files start with in an image.
    prefix: &'static str,
    tests: Vec<TestCase<'a>>,
    startups: Vec<TestCase<'a>>,
    sites: Vec<SiteOf<'a>>,
    state: RefCell<State<'a>>,
}

impl<'a> World<'a> {
    pub fn new(program: &Program<'a>, std: &'static Std) -> Result<World<'a>> {
        let (user, entry) = (program.source, &*program.entry);
        let (tests, startups) = cases(user, entry);
        let entry = user.files.get(entry).map_or("", |f| &f.origin).to_string();
        let mut world = World {
            tables: Tables::default(),
            user,
            std,
            entry,
            prefix: program.prefix,
            tests,
            startups,
            sites: Vec::new(),
            state: RefCell::default(),
        };
        world.index(user)?;
        world.sites = tree::sites(&world);
        Ok(world)
    }

    /// The program's own functions, in the order they are written.
    fn functions(&self) -> Vec<FnId> {
        let mut out: Vec<FnId> = self.state.borrow().fn_nodes.keys().copied().collect();
        out.sort();
        out
    }

    /// The source `key` is in.
    pub fn source(&self, key: &str) -> Result<&'a Source<'a>> {
        self.source_of_file(split_file(key).0)
    }

    fn source_of_file(&self, file: &str) -> Result<&'a Source<'a>> {
        if self.user.files.contains_key(file) {
            return Ok(self.user);
        }
        if !file.starts_with("std/") {
            return gap(format!("a file the program does not list: {file}"));
        }
        let source: &'a Source<'a> = self.std.module(file).map_err(Gap)?;
        self.index(source)?;
        Ok(source)
    }

    fn file(&self, name: &str, source: &Source) -> FileId {
        if let Some(&id) = self.state.borrow().files.get(name) {
            return id;
        }
        let found = source.files.get(name);
        let (module, std) = found.map_or((name, false), |f| (&*f.origin, f.std));
        let id = self.tables.add_file(File {
            name: match std {
                true => name.into(),
                false => format!("{}{name}", self.prefix).into(),
            },
            module: module.into(),
            std,
        });
        self.state.borrow_mut().files.insert(name.to_string(), id);
        id
    }

    pub fn file_of(&self, at: At<'a>) -> FileId {
        self.file(split_file(at.node.text("at")).0, at.source)
    }

    // --- declarations ------------------------------------------------------

    fn index(&self, source: &'a Source<'a>) -> Result<()> {
        if self.state.borrow().seen.contains(&(source as *const _)) {
            return Ok(());
        }
        self.state.borrow_mut().seen.push(source);
        let mut names: HashMap<(FileId, String), u32> = HashMap::new();
        let mut found = Vec::new();
        for node in &source.tree {
            let at = At { source, node };
            let file = self.file_of(at);
            let mut name = |path: String| -> Str {
                let n = names.entry((file, path.clone())).or_default();
                *n += 1;
                match *n {
                    1 => path.into(),
                    n => format!("{path}#{n}").into(),
                }
            };
            match node.node() {
                "FuncDef" | "ExternFunc" => {
                    found.push((at, name(node.text("Name").to_string()), Home::Module));
                }
                "StructDef" | "EnumDef" | "TypeDef" | "TypeAlias" | "ExternType" => {
                    let path = name(node.text("Name").to_string());
                    self.type_path(at, path);
                }
                "InterfaceDef" => {
                    let path = name(node.text("Name").to_string());
                    self.type_path(at, path.clone());
                    for method in node.list("Methods") {
                        let path = name(format!("{path}.{}", method.text("Name")));
                        // Its interface is known when its types are read.
                        let home = Home::Interface(TypeId(u32::MAX));
                        found.push((
                            At {
                                source,
                                node: method,
                            },
                            path,
                            home,
                        ));
                    }
                }
                "OnceBinding" => {
                    let path = name(format!("once {}", node.text("Name")));
                    self.add_once(at, file, node.text("Name").into(), path)?;
                }
                "ImplBlock" => {
                    let owner = owner(node);
                    let id = self.tables.add_impl(Impl {
                        path: name(owner.clone()),
                        file,
                        pos: source.place(node).pos,
                        interface: None,
                        receiver: self.tables.ty(Type::Open),
                        args: Vec::new(),
                        apart: false,
                        written: last_name(at.node.get("Interface")).into(),
                        type_params: Vec::new(),
                    });
                    self.state.borrow_mut().impl_nodes.push((id, at));
                    for item in node.list("Items") {
                        let at = At { source, node: item };
                        let path = format!("{owner}.{}", item.text("Name"));
                        match item.node() {
                            "OnceBinding" => {
                                let of = owner.split('<').next().unwrap_or_default();
                                let own = format!("{of}.{}", item.text("Name")).into();
                                self.add_once(at, file, own, name(format!("once {path}")))?;
                            }
                            _ => found.push((at, name(path), Home::Impl(id))),
                        }
                    }
                }
                _ => {}
            }
        }
        for (at, path, home) in found {
            let made = match home {
                Home::Impl(id) => self.impl_node(id).and_then(|i| made_for(i)),
                _ => expanded(at)?,
            };
            let own = made.is_some();
            let id = self.tables.add_fn(FnDecl {
                name: at.node.text("Name").into(),
                path,
                file: self.file_of(at),
                pos: at.source.place(at.node).pos,
                params: Vec::new(),
                result: self.tables.ty(Type::Open),
                type_params: Vec::new(),
                reads: Vec::new(),
                home: home.clone(),
                host: !own && (at.node.node() == "ExternFunc" || at.node.flag("Extern")),
                boot: home == Home::Module && at.node.text("Name") == "boot",
                export: at.node.flag("Export"),
                answers: match at.node.get("ReturnTypeExpr") {
                    Json::Null => at.source.place(at.node).pos,
                    written => at.source.place(written).pos,
                },
                made,
            });
            let keys = self.keys(at);
            let mut state = self.state.borrow_mut();
            state.fns.extend(keys.into_iter().map(|key| (key, id)));
            state.fn_nodes.insert(id, at);
        }
        Ok(())
    }

    fn type_path(&self, at: At<'a>, path: Str) {
        let file = split_file(at.node.text("at")).0;
        let key = format!("{file}:{}", at.node.text("Name"));
        self.state
            .borrow_mut()
            .type_paths
            .entry(key)
            .or_insert(path);
    }

    fn add_once(&self, at: At<'a>, file: FileId, name: Str, path: Str) -> Result<()> {
        let ty = self.tables.ty(Type::Open);
        let id = self.tables.add_once(Once {
            name,
            path,
            file,
            pos: at.source.place(at.node).pos,
            ty,
            made: expanded(at)?,
        });
        let keys = self.keys(at).into_iter().map(|key| (key, id));
        let mut state = self.state.borrow_mut();
        state.onces.extend(keys);
        state.once_nodes.insert(id, at);
        Ok(())
    }

    /// The key of a declaration, and that of its name.
    fn keys(&self, at: At<'a>) -> Vec<String> {
        let key = at.node.text("at");
        let name = super::source::point(at.node, "").filter(|p| !p.made);
        let name = name.and_then(|p| at.source.name_key(key, p, at.node.text("Name")));
        std::iter::once(key.to_string()).chain(name).collect()
    }

    /// What the parameters of the impl `func` is in stand for, where it is
    /// for a `ty`.
    pub fn holder_args(&self, func: FnId, ty: Ty) -> Result<Vec<(Str, Ty)>> {
        let mut out = Vec::new();
        if let Home::Impl(id) = self.tables.func(func).home {
            let imp = self.read_impl(id)?;
            if imp.interface.is_some()
                && !self.unify(imp.receiver, ty, &mut out)
                && !self.unify(imp.receiver, self.tables.plain(ty), &mut out)
            {
                return gap("an impl that is not for the type it answers for");
            }
        }
        Ok(out)
    }

    /// The function declared at `key`, its own or its name's, with its types
    /// read.
    pub fn function(&self, key: &str) -> Result<FnId> {
        self.source(key)?;
        let found = self.state.borrow().fns.get(key).copied();
        let Some(id) = found else {
            return gap(format!("no function known at {key}"));
        };
        self.read_function(id)?;
        Ok(id)
    }

    /// The function `name` at `key`, or in the impl at it.
    pub fn function_named(&self, key: &str, name: &str) -> Result<FnId> {
        if !key.ends_with(":ImplBlock") {
            return self.function(key);
        }
        self.source(key)?;
        let nodes = self.state.borrow().impl_nodes.clone();
        let block = nodes.iter().find(|(_, at)| at.node.text("at") == key);
        let mut items = block.iter().flat_map(|(_, at)| at.node.list("Items"));
        match items.find(|i| i.text("Name") == name) {
            Some(item) => self.function(item.text("at")),
            None => gap("a function its impl has not"),
        }
    }

    /// The function of `FromJson` that `id` is an impl's.
    pub fn of_reader(&self, id: FnId) -> Result<Option<FnId>> {
        let func = self.tables.func(id);
        let Home::Impl(imp) = func.home else {
            return Ok(None);
        };
        match self.read_impl(imp)?.interface.as_deref() {
            Some("FromJson") => self.method_of("std/json", "FromJson", &func.name).map(Some),
            _ => Ok(None),
        }
    }

    /// The type a check of the rules of `ty` reads.
    pub fn checked(&self, ty: Ty) -> Result<Ty> {
        let kind = self.tables.kind(ty);
        let Type::Named(id, args) = &*kind else {
            return gap("a rule of a type of the language");
        };
        let func = self.tables.func(self.option_from(*id)?);
        let args = self.tables.args_of(*id, args);
        match func.params.first() {
            Some(value) => Ok(self.tables.substitute(value.ty, &args)),
            None => gap("a rule of no value"),
        }
    }

    /// The type declared at `at` at the arguments its rules read an `arg` at.
    pub fn type_over(&self, at: At<'a>, arg: Ty) -> Result<Ty> {
        let file = at.source.files.get(split_file(at.node.text("at")).0);
        let origin = file.map_or("", |f| &f.origin);
        let id = self.type_id(&format!("{origin}::{}", at.node.text("Name")))?;
        let func = self.tables.func(self.option_from(id)?);
        let mut found = Vec::new();
        let fits = func.params.first().is_some_and(|value| {
            let (own, arg) = (self.tables.plain(value.ty), self.tables.plain(arg));
            self.unify(own, arg, &mut found)
        });
        let of = |p: &Str| found.iter().find(|(n, _)| n == p).map(|x| x.1);
        let params = self.tables.decl(id).params.clone();
        let args: Option<Vec<Ty>> = params.iter().map(of).collect();
        match args.filter(|_| fits) {
            Some(args) => Ok(self.tables.ty(Type::Named(id, args.into()))),
            None => gap("a rule tried on a value of another type"),
        }
    }

    /// The type a written one is.
    pub fn written(&self, source: &'a Source<'a>, node: &Json) -> Result<Ty> {
        match source.table("TypeExprTypes", node.text("at")) {
            Some(Json::Str(text)) => self.ty(source, text),
            _ => gap("a type the checker did not record"),
        }
    }

    /// Reads the types of `id`'s parameters and result, once.
    pub fn read_function(&self, id: FnId) -> Result<()> {
        let decl = self.tables.func(id);
        if *self.tables.kind(decl.result) != Type::Open {
            return Ok(());
        }
        let At { source, node } = self.fn_node(id)?;
        let mut home = decl.home.clone();
        match &decl.home {
            Home::Impl(owner) => {
                self.read_impl(*owner)?;
            }
            Home::Interface(_) => {
                let (file, _) = split_file(node.text("at"));
                let owner = decl.path.split('.').next().unwrap_or("");
                let origin = source.files.get(file).map_or("", |f| &f.origin);
                home = Home::Interface(self.type_id(&format!("{origin}::{owner}"))?);
            }
            _ => {}
        }
        let own = self.own(&home);
        let mut params = Vec::new();
        for p in node.list("Params") {
            let written = p.get("TypeAnnotation");
            let pos = super::source::point(p, "").unwrap_or_default();
            let ty = match written.is_null() {
                false => self.written(source, written)?,
                true => {
                    let key = source.name_key(node.text("at"), pos, p.text("Name"));
                    let def = key.and_then(|k| source.defs.get(&*k));
                    let taken = p.get("Destructure");
                    let taken = match taken.is_null() {
                        true => None,
                        false => source.table("PatternTypes", taken.text("at")),
                    };
                    match def.map(|d| d.text("type")) {
                        Some(text) if !text.is_empty() => self.ty(source, text)?,
                        _ if taken.is_some() => {
                            self.ty_in(source, taken.map_or("", |t| t.str()), own.as_deref())?
                        }
                        _ => match source.types.get(p.get("Default").text("at")) {
                            Some(text) => self.ty(source, text)?,
                            None => return gap("a parameter whose type is its default's"),
                        },
                    }
                }
            };
            params.push(Param {
                name: p.text("Name").into(),
                ty,
                pos,
                default: p.has("Default"),
            });
        }
        let result = match node.get("ReturnTypeExpr") {
            Json::Null => self.tables.ty(Type::Unit),
            written => self.written(source, written)?,
        };
        let own = node.list("TypeParams").iter();
        let type_params: Vec<Str> = own.map(|p| p.text("Name").into()).collect();
        let read = |b: &Json| matches!(last_name(b), "FromJson" | "ParseFields");
        let bounds = node.list("WhereClauses").iter();
        let reads = bounds.filter(|w| w.list("Bounds").iter().any(read));
        let reads = reads.map(|w| w.text("Name").into()).collect();
        let made = FnDecl {
            params,
            result,
            type_params,
            reads,
            home,
            ..(*decl).clone()
        };
        self.tables.set_fn(id, made);
        Ok(())
    }

    fn fn_node(&self, id: FnId) -> Result<At<'a>> {
        match self.state.borrow().fn_nodes.get(&id) {
            Some(&at) => Ok(at),
            None => gap("a function with no tree"),
        }
    }

    fn impl_node(&self, id: ImplId) -> Option<At<'a>> {
        let state = self.state.borrow();
        let found = state.impl_nodes.iter().find(|(i, _)| *i == id);
        found.map(|x| x.1)
    }

    pub fn read_impl(&self, id: ImplId) -> Result<Rc<Impl>> {
        let imp = self.tables.implementation(id);
        if *self.tables.kind(imp.receiver) != Type::Open {
            return Ok(imp);
        }
        let Some(At { source, node }) = self.impl_node(id) else {
            return gap("an impl with no tree");
        };
        let receiver = self.written(source, node.get("Receiver"))?;
        let mut type_params = Vec::new();
        self.open_params(receiver, &mut type_params);
        let interface = interface_of(At { source, node }).map(|(_, name)| name.into());
        let row = source.impls.get(node.text("at"));
        let mut args = Vec::new();
        let written = !node.get("Interface").list("Params").is_empty();
        let own = |i: &Json| written || !i.text("Origin").starts_with("std");
        let apart = row.is_some_and(|i| own(i) && !i.list("Args").is_empty());
        for arg in row.map_or(&[][..], |i| i.list("Args")) {
            args.push(self.ty(source, arg.str())?);
        }
        let made = Impl {
            interface,
            receiver,
            args,
            apart,
            type_params,
            ..(*imp).clone()
        };
        self.tables.set_impl(id, made);
        Ok(self.tables.implementation(id))
    }

    /// The type parameters `ty` names, in the order it names them.
    pub fn open_params(&self, ty: Ty, out: &mut Vec<Str>) {
        let kind = self.tables.kind(ty);
        match &*kind {
            Type::Param(name) if !out.contains(name) => out.push(name.clone()),
            _ => {}
        }
        let parts = kind.parts();
        parts.into_iter().for_each(|t| self.open_params(t, out));
    }

    pub fn is_never(&self, ty: Ty) -> bool {
        matches!(&*self.tables.kind(ty), Type::Never)
    }

    /// Settles the parameters in `open` so that it is `ty`.
    pub fn unify(&self, open: Ty, ty: Ty, out: &mut Vec<(Str, Ty)>) -> bool {
        let (a, b) = (self.tables.kind(open), self.tables.kind(ty));
        if let Type::Param(name) = &*a {
            let had = out.iter().find(|(n, _)| n == name).map(|x| x.1);
            if had.is_none() {
                out.push((name.clone(), ty));
            }
            return had.is_none_or(|had| had == ty);
        }
        let mut all = |a: &[Ty], b: &[Ty]| {
            a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| self.unify(a, b, out))
        };
        match (&*a, &*b) {
            (Type::List(a), Type::List(b))
            | (Type::Set(a), Type::Set(b))
            | (Type::Vector(a), Type::Vector(b))
            | (Type::Range(a), Type::Range(b))
            | (Type::Seq(a), Type::Seq(b)) => all(&[*a], &[*b]),
            (Type::Map(a, x), Type::Map(b, y)) => all(&[*a, *x], &[*b, *y]),
            (Type::Named(a, x), Type::Named(b, y)) | (Type::Dyn(a, x), Type::Dyn(b, y)) => {
                // The checker leaves out arguments nothing says.
                a == b && (y.is_empty() || all(x, y))
            }
            (Type::Tuple(a), Type::Tuple(b))
            | (Type::Both(a), Type::Both(b))
            | (Type::Meet(a), Type::Meet(b)) => all(a, b),
            (Type::Func(a, x), Type::Func(b, y)) => all(a, b) && all(&[*x], &[*y]),
            (Type::Record(a), Type::Record(b)) => {
                let same = |((n, a), (m, b)): (&(Str, Ty), &(Str, Ty))| n == m && all(&[*a], &[*b]);
                a.len() == b.len() && a.iter().zip(b.iter()).all(same)
            }
            _ => open == ty,
        }
    }

    pub fn once(&self, key: &str) -> Result<OnceId> {
        self.source(key)?;
        let found = self.state.borrow().onces.get(key).copied();
        let Some(id) = found else {
            return gap("a `once` with no tree");
        };
        self.read_once(id)?;
        Ok(id)
    }

    // --- types -------------------------------------------------------------

    /// How the export writes the interface a function of `home` is a default
    /// of, and `self` there.
    pub fn own(&self, home: &Home) -> Option<String> {
        let Home::Interface(id) = home else {
            return None;
        };
        let interface = self.tables.decl(*id);
        let args = match interface.params.is_empty() {
            true => String::new(),
            false => format!("<'{}>", interface.params.join(", '")),
        };
        let (module, name) = (&interface.module, &interface.name);
        Some(format!("dyn {module}::{name}{args}"))
    }

    /// The type of `text`, in which `own` stands for `self`.
    pub fn ty_in(&self, source: &'a Source<'a>, text: &str, own: Option<&str>) -> Result<Ty> {
        let Some(own) = own.filter(|own| text.contains(own)) else {
            return self.ty(source, text);
        };
        let ends = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric());
        let mut parts = text.split(own);
        let mut out = parts.next().unwrap_or("").to_string();
        for part in parts {
            out.push_str(if ends(part) { "'self" } else { own });
            out.push_str(part);
        }
        self.ty(source, &out)
    }

    /// The type of `text` as the export writes it.
    pub fn ty(&self, source: &'a Source<'a>, text: &str) -> Result<Ty> {
        if let Some(&ty) = self.state.borrow().types.get(text) {
            return Ok(ty);
        }
        let mut p = TypeText {
            world: self,
            text,
            at: 0,
        };
        let _ = source;
        let ty = p.ty()?;
        if p.at != text.len() {
            return p.fail();
        }
        self.state.borrow_mut().types.insert(text.to_string(), ty);
        Ok(ty)
    }

    /// The declared type `origin::Name`.
    pub fn type_id(&self, name: &str) -> Result<TypeId> {
        if let Some(&id) = self.state.borrow().type_ids.get(name) {
            return Ok(id);
        }
        let Some((origin, short)) = name.rsplit_once("::") else {
            return gap(format!("a type with no module: {name}"));
        };
        let source = match self.user.types_declared.contains_key(name) {
            true => self.user,
            false => self.source_of_file(&format!("{origin}.nomi"))?,
        };
        let Some(&index) = source.types_declared.get(name) else {
            return self.host_type(name, origin, short, source);
        };
        let row = &source.declared[index];
        let (file, _) = split_file(row.text("at"));
        let module = source.files.get(file).map_or(origin, |f| &f.origin);
        let key = format!("{file}:{short}");
        let path = self.state.borrow().type_paths.get(&key).cloned();
        let def = row.get("definition");
        let mut decl = TypeDecl {
            name: short.into(),
            path: path.unwrap_or_else(|| short.into()),
            module: module.into(),
            params: def
                .list("TypeParams")
                .iter()
                .map(|p| p.str().into())
                .collect(),
            shape: Shape::Host,
            parents: Vec::new(),
            rule: false,
        };
        // Its id comes first: its parts can name it.
        let id = self.tables.add_decl(decl.clone());
        self.state
            .borrow_mut()
            .type_ids
            .insert(name.to_string(), id);
        let node = self.type_node(id).ok().map(|at| at.node);
        let read = self.shape(source, row, def, node.unwrap_or(&Json::Null));
        match read.and_then(|shape| Ok((shape, self.parents(source, node)?))) {
            Ok((shape, parents)) => {
                decl.shape = shape;
                decl.parents = parents;
                decl.rule = node.is_some_and(|n| n.has("Rule"));
            }
            Err(why) => {
                self.state.borrow_mut().type_ids.remove(name);
                return Err(why);
            }
        }
        self.tables.set_decl(id, decl);
        Ok(id)
    }

    /// A type of the host's the export lists no row for.
    fn host_type(
        &self,
        name: &str,
        origin: &str,
        short: &str,
        source: &'a Source<'a>,
    ) -> Result<TypeId> {
        let node = source.tree.iter().find(|n| {
            let (file, _) = split_file(n.text("at"));
            n.node() == "ExternType"
                && n.text("Name") == short
                && source.files.get(file).is_some_and(|f| f.origin == origin)
        });
        let Some(node) = node else {
            return gap(format!("a type no file declares: {name}"));
        };
        let params = node.list("TypeParams").iter();
        let id = self.tables.add_decl(TypeDecl {
            name: short.into(),
            path: short.into(),
            module: origin.into(),
            params: params.map(|p| p.text("Name").into()).collect(),
            shape: Shape::Host,
            parents: Vec::new(),
            rule: false,
        });
        let mut state = self.state.borrow_mut();
        state.type_ids.insert(name.to_string(), id);
        Ok(id)
    }

    /// The types a type's declaration names before its rule.
    fn parents(&self, source: &'a Source<'a>, node: Option<&'a Json<'a>>) -> Result<Vec<Ty>> {
        let Some(node) = node.filter(|n| n.has("InnerTypeExpr")) else {
            return Ok(Vec::new());
        };
        let inner = node.get("InnerTypeExpr");
        let all: Vec<&Json> = match inner.node() == "ConjunctionType" && !node.flag("Subtype") {
            true => inner.list("Members").iter().collect(),
            false => std::iter::once(inner)
                .chain(node.list("MoreParents"))
                .collect(),
        };
        all.into_iter().map(|n| self.written(source, n)).collect()
    }

    /// The shape of the type `row` declares, by its `definition`. `node` is
    /// its declaration, which has the types as they are written.
    fn shape(
        &self,
        source: &'a Source<'a>,
        row: &Json<'a>,
        def: &Json<'a>,
        node: &'a Json<'a>,
    ) -> Result<Shape> {
        let named = |all: &'a [Json<'a>], name: &str| all.iter().find(|n| n.text("Name") == name);
        let fields = |of: &Json<'a>, node: Option<&'a Json<'a>>| -> Result<Vec<Field>> {
            let field = |f: &Json<'a>| {
                let node = node.and_then(|n| named(n.list("Fields"), f.text("Name")));
                let written = node.map(|n| n.get("TypeAnnotation"));
                Ok(Field {
                    name: f.text("Name").into(),
                    ty: self.ty(source, f.text("Type"))?,
                    written: written
                        .filter(|w| !w.is_null())
                        .map(|w| type_text(w).into()),
                    default: node.is_some_and(|n| n.has("Default")),
                })
            };
            of.list("Fields").iter().map(field).collect()
        };
        if row.text("type").starts_with("dyn ") {
            return Ok(Shape::Interface);
        }
        if def.has("Variants") {
            let mut variants = Vec::new();
            for v in def.list("Variants") {
                let ty = || self.ty(source, v.text("DataType"));
                let node = named(node.list("Variants"), v.text("Name"));
                let payload = match v.text("Kind") {
                    "" => Payload::None,
                    "VariantPositional" => Payload::Value {
                        ty: ty()?,
                        spread: v.flag("WrittenAsParts"),
                        written: node
                            .map_or(String::new(), |n| type_text(n.get("DataTypeExpr")))
                            .into(),
                    },
                    "VariantStruct" => Payload::Fields(fields(v, node)?),
                    "VariantEmbedded" => Payload::Embedded(self.ty(source, v.text("Embedded"))?),
                    other => return gap(format!("a variant of kind {other}")),
                };
                variants.push(Variant {
                    name: v.text("Name").into(),
                    payload,
                });
            }
            return Ok(Shape::Enum(variants));
        }
        if def.has("Inner") {
            let inner = self.ty(source, def.text("Inner"))?;
            return Ok(match def.flag("Subtype") {
                true => Shape::Subtype(inner),
                false => Shape::Wrapper {
                    inner: Some(inner),
                    spread: def.flag("WrittenAsParts"),
                },
            });
        }
        if def.has("Fields") {
            return Ok(Shape::Struct(fields(def, Some(node))?));
        }
        // What holds nothing is told apart by how it is declared.
        let (file, _) = split_file(row.text("at"));
        let name = row.text("name");
        let node = source
            .tree
            .iter()
            .find(|n| n.text("Name") == name && split_file(n.text("at")).0 == file);
        Ok(match node.map(|n| n.node()) {
            Some("StructDef") => Shape::Struct(Vec::new()),
            Some("ExternType") => Shape::Host,
            _ => Shape::Wrapper {
                inner: None,
                spread: false,
            },
        })
    }

    // --- impls -------------------------------------------------------------

    /// The module that declares `ty`, where the impls std has for it are.
    fn home(&self, ty: Ty) -> Option<Str> {
        let module = match &*self.tables.kind(ty) {
            Type::Int => "std/int",
            Type::Float => "std/float",
            Type::String => "std/strings",
            Type::Bool => "std/bool",
            Type::Unit => "std/unit",
            Type::Byte | Type::Bytes => "std/bytes",
            Type::Decimal => "std/decimal",
            Type::List(_) => "std/lists",
            Type::Map(..) => "std/maps",
            Type::Set(_) => "std/sets",
            Type::Vector(_) => "std/vectors",
            Type::Range(_) => "std/ranges",
            Type::Named(id, _) => return Some(self.tables.decl(*id).module.clone()),
            _ => return None,
        };
        Some(module.into())
    }

    /// The function `method` of the impl of `interface<of>` for `ty`. The
    /// interface is one of `module`, or of std's when that is none.
    fn method(
        &self,
        (module, interface): (Option<&str>, &str),
        of: &[Ty],
        method: &str,
        ty: Ty,
    ) -> Result<Found> {
        let wanted = |origin: &str| match module {
            Some(module) => origin == module,
            None => origin.starts_with("std/"),
        };
        let Some(home) = self.home(ty) else {
            return Ok(Found::None);
        };
        if home.starts_with("std/") {
            self.source_of_file(&format!("{home}.nomi"))?;
        }
        let nodes = self.state.borrow().impl_nodes.clone();
        for (id, at) in nodes {
            match interface_of(at) {
                Some((origin, name)) if name == interface && origin.is_none_or(wanted) => {}
                _ => continue,
            }
            let mut args = Vec::new();
            let imp = self.read_impl(id)?;
            let same = |(&a, &b): (&Ty, &Ty), args: &mut Vec<(Str, Ty)>| {
                self.unify(self.tables.plain(a), self.tables.plain(b), args)
            };
            if !self.unify(imp.receiver, ty, &mut args)
                || !imp.args.iter().zip(of).all(|x| same(x, &mut args))
            {
                continue;
            }
            let mut items = at.node.list("Items").iter();
            if let Some(item) = items.find(|i| i.text("Name") == method) {
                return Ok(Found::Fn(Instance {
                    func: self.function(item.text("at"))?,
                    args,
                    via: None,
                }));
            }
            let func = self.interface_function(at, method)?;
            if self.fn_node(func)?.node.get("Body").is_null() {
                return Ok(Found::ByParts);
            }
            return Ok(Found::Fn(self.inherited(func, id, ty, &args)));
        }
        Ok(Found::None)
    }

    /// The interface's own `func`, as the impl `id` has it for a `ty`.
    fn inherited(&self, func: FnId, id: ImplId, ty: Ty, args: &[(Str, Ty)]) -> Instance {
        let imp = self.tables.implementation(id);
        let fits = |&a: &Ty| self.tables.substitute(a, args);
        let of: Vec<Ty> = imp.args.iter().map(fits).collect();
        let mut args = vec![("self".into(), ty)];
        if let Home::Interface(id) = self.tables.func(func).home {
            args.extend(self.tables.args_of(id, &of));
        }
        Instance {
            func,
            args,
            via: Some(id),
        }
    }

    /// What the program's impls have of their interfaces' own functions,
    /// where no type parameter is open.
    fn passed_down(&self) -> Result<Vec<Instance>> {
        let mut out = Vec::new();
        let nodes = self.state.borrow().impl_nodes.clone();
        for (id, at) in nodes {
            let row = at.source.impls.get(at.node.text("at"));
            let of_std = row.is_none_or(|r| r.text("Origin").starts_with("std"));
            let imp = self.read_impl(id)?;
            if of_std || !imp.type_params.is_empty() || at.source.is_std() {
                continue;
            }
            let left = self.unwritten(at)?.into_iter().filter(|(_, has)| *has);
            out.extend(left.map(|(func, _)| self.inherited(func, id, imp.receiver, &[])));
        }
        Ok(out)
    }

    /// The functions of its interface that an impl has none of written, but
    /// for one with type parameters, and whether the interface has a body for
    /// it.
    fn unwritten(&self, at: At<'a>) -> Result<Vec<(FnId, bool)>> {
        let mut out = Vec::new();
        let Some(row) = at.source.impls.get(at.node.text("at")) else {
            return Ok(out);
        };
        let own = |name: &str| at.node.list("Items").iter().any(|i| i.text("Name") == name);
        for name in self.method_names(row.text("Origin"), row.text("Interface")) {
            let func = self.interface_function(at, name)?;
            let has = !self.fn_node(func)?.node.get("Body").is_null();
            self.read_function(func)?;
            if !own(name) && self.tables.func(func).type_params.is_empty() {
                out.push((func, has));
            }
        }
        Ok(out)
    }

    /// Loads the modules a program of std's holds whole: those it imports
    /// that are lowered with a program.
    fn link_std(&self) -> Result<()> {
        match self.entry.starts_with("std/") {
            true => self.load(|name| !nomi_build::names::shared(name)),
            false => Ok(()),
        }
    }

    /// Loads every module of std's the program imports, whose impls a call
    /// through an interface reaches.
    fn link(&self) -> Result<()> {
        self.load(|_| true)
    }

    fn load(&self, wanted: impl Fn(&str) -> bool) -> Result<()> {
        let mut work = vec![self.user];
        let mut seen = vec![self.entry.clone()];
        while let Some(source) = work.pop() {
            for module in source.imports() {
                let module = format!("std/{}", module.trim_start_matches("std/"));
                if !seen.contains(&module) {
                    work.extend(self.std.module(&format!("{module}.nomi")).ok());
                    seen.push(module);
                }
            }
        }
        for module in seen.iter().filter(|m| m.starts_with("std/") && wanted(m)) {
            // A module the program has in its place is no file of std's.
            let _ = self.source_of_file(&format!("{module}.nomi"));
        }
        Ok(())
    }

    fn interface_function(&self, imp: At<'a>, method: &str) -> Result<FnId> {
        let row = imp.source.impls.get(imp.node.text("at"));
        let Some((origin, name)) = row.map(|r| (r.text("Origin"), r.text("Interface"))) else {
            return gap("an impl whose interface the export does not name");
        };
        self.method_of(origin, name, method)
    }

    /// The function of an interface of std's an operator calls.
    pub fn std_method(&self, module: &str, interface: &str, method: &str) -> Result<FnId> {
        self.method_of(&format!("std/{module}"), interface, method)
    }

    fn interface_node(&self, origin: &str, name: &str) -> Result<Option<&'a Json<'a>>> {
        let source = match self.user.files.values().any(|f| f.origin == origin) {
            true => self.user,
            false => self.source_of_file(&format!("{origin}.nomi"))?,
        };
        let of_module = |n: &Json| {
            let (file, _) = split_file(n.text("at"));
            source.files.get(file).is_some_and(|f| f.origin == origin)
        };
        Ok(source
            .tree
            .iter()
            .find(|n| n.node() == "InterfaceDef" && n.text("Name") == name && of_module(n)))
    }

    fn method_names(&self, origin: &str, name: &str) -> Vec<&'a str> {
        let node = self.interface_node(origin, name).ok().flatten();
        let methods = node.map_or(&[][..], |d| d.list("Methods"));
        methods.iter().map(|m| m.text("Name")).collect()
    }

    fn method_of(&self, origin: &str, name: &str, method: &str) -> Result<FnId> {
        let decl = self.interface_node(origin, name)?;
        let methods = decl.map_or(&[][..], |d| d.list("Methods"));
        match methods.iter().find(|m| m.text("Name") == method) {
            Some(m) => self.function(m.text("at")),
            None => gap("an interface's function with no tree"),
        }
    }

    /// The type of the `once` at `at`.
    fn read_once(&self, id: OnceId) -> Result<At<'a>> {
        let found = self.state.borrow().once_nodes.get(&id).copied();
        let Some(at) = found else {
            return gap("a `once` with no tree");
        };
        let once = self.tables.once(id);
        if *self.tables.kind(once.ty) == Type::Open {
            let of = self.keys(at);
            let row = of.iter().filter_map(|k| at.source.defs.get(&**k)).next();
            let written = at.node.get("TypeAnnotation");
            let ty = match (written.is_null(), row.map(|r| r.text("type"))) {
                (false, _) => self.written(at.source, written)?,
                (_, Some(text)) if !text.is_empty() => self.ty(at.source, text)?,
                _ => return gap("a `once` of no type"),
            };
            let made = Once {
                ty,
                ..(*once).clone()
            };
            self.tables.set_once(id, made);
        }
        Ok(at)
    }

    /// The declaration of a type, and the source it is in.
    fn type_node(&self, id: TypeId) -> Result<At<'a>> {
        let state = self.state.borrow();
        let name = state
            .type_ids
            .iter()
            .find(|(_, i)| **i == id)
            .map(|x| x.0.clone());
        drop(state);
        let name = name.unwrap_or_default();
        let Some((origin, short)) = name.rsplit_once("::") else {
            return gap("a type with no module");
        };
        let source = match self.user.types_declared.contains_key(&*name) {
            true => self.user,
            false => self.source_of_file(&format!("{origin}.nomi"))?,
        };
        let node = source.tree.iter().find(|n| {
            let (file, _) = split_file(n.text("at"));
            n.text("Name") == short && source.files.get(file).is_some_and(|f| f.origin == origin)
        });
        // One a body declares is found by where its name is.
        let inside = || {
            let index = source.types_declared.get(&*name)?;
            let (file, at) = split_file(source.declared[*index].text("at"));
            let start: usize = at.split('-').next()?.parse().ok()?;
            let of_file = source
                .tree
                .iter()
                .filter(|n| split_file(n.text("at")).0 == file);
            of_file
                .into_iter()
                .find_map(|n| type_inside(source, n, short, start))
        };
        match node.or_else(inside) {
            Some(node) => Ok(At { source, node }),
            None => gap("a type with no tree"),
        }
    }

    fn onces(&self) -> Vec<OnceId> {
        let mut out: Vec<OnceId> = self.state.borrow().once_nodes.keys().copied().collect();
        out.sort();
        out
    }
}

impl Checker for World<'_> {
    fn tables(&self) -> &Tables {
        &self.tables
    }

    fn entry(&self) -> &str {
        &self.entry
    }

    fn root(&self) -> &str {
        "<root>"
    }

    fn declared(&self) -> Result<Declared> {
        let _ = self.link_std();
        let onces = self.onces();
        for &once in &onces {
            // One whose type is not known is a gap where it is lowered.
            let _ = self.read_once(once);
        }
        let mut functions = Vec::new();
        for func in self.functions() {
            if self.read_function(func).is_err() {
                continue;
            }
            let decl = self.tables.func(func);
            let holder = match decl.home {
                Home::Impl(id) => self.read_impl(id).map_or(1, |i| i.type_params.len()),
                Home::Interface(_) => 1,
                _ => 0,
            };
            if holder + decl.type_params.len() == 0 {
                functions.push(Instance {
                    func,
                    args: Vec::new(),
                    via: None,
                });
            }
        }
        functions.extend(self.passed_down().unwrap_or_default());
        let _ = self.link();
        Ok(Declared { onces, functions })
    }

    fn std_function(&self, module: &str, name: &str) -> Result<FnId> {
        let source = self.source_of_file(&format!("{module}.nomi"))?;
        let mut all = source.tree.iter();
        let is = |n: &&Json| matches!(n.node(), "FuncDef" | "ExternFunc") && n.text("Name") == name;
        match all.find(is) {
            Some(node) => self.function(node.text("at")),
            None => gap(format!("no function {module}.{name}")),
        }
    }

    fn tests(&self) -> Result<Vec<TestHead>> {
        let head = |case: &TestCase| {
            let found = case.source.cases.get(case.body.text("at"));
            let Some(row) = found.and_then(|all| all.items().get(case.nth)) else {
                return gap("a test the export does not name");
            };
            let boot = match (row.text("boot"), case.startup) {
                ("", _) | (_, None) => None,
                (key, Some(startup)) => Some(TestBoot {
                    func: self.function(key)?,
                    startup,
                    line: u32::try_from(row.int("boot_line")).unwrap_or(0),
                    text: row.text("boot_text").into(),
                }),
            };
            Ok(TestHead {
                name: row.text("name").into(),
                virtual_clock: row.text("clock") == "Virtual",
                boot,
            })
        };
        self.tests.iter().map(head).collect()
    }

    fn startups(&self) -> u32 {
        self.startups.len() as u32
    }

    fn body(&self, code: &Code) -> Result<Rc<Body>> {
        let made = match code {
            Code::Function(func) => self.tables.func(*func).made.is_some(),
            Code::Once(once) => self.tables.once(*once).made.is_some(),
            _ => false,
        };
        if made {
            return gap("the tree of what no text holds");
        }
        match code {
            Code::Function(func) => {
                self.read_function(*func)?;
                let at = self.fn_node(*func)?;
                tree::function(self, at, &self.tables.func(*func))
            }
            Code::Default(func, slot) => {
                self.read_function(*func)?;
                let at = self.fn_node(*func)?;
                tree::default(self, at, &self.tables.func(*func), *slot)
            }
            Code::Test(n) => match self.tests.get(*n as usize) {
                Some(case) => tree::test(self, case),
                None => gap("a test the program has none of"),
            },
            Code::Startup(n) => match self.startups.get(*n as usize) {
                Some(case) => tree::startup(self, case),
                None => gap("a startup the program has none of"),
            },
            Code::Rule(id) => {
                let at = self.type_node(*id)?;
                match at.node.get("Rule") {
                    Json::Null => gap("a type with no rule"),
                    node => tree::rule(self, At { node, ..at }),
                }
            }
            Code::Once(id) => {
                let at = self.read_once(*id)?;
                tree::once(self, at)
            }
            Code::FieldDefault(id, variant, field) => {
                let at = self.type_node(*id)?;
                let mut of = at.node;
                if let Some(name) = variant {
                    let mut all = of.list("Variants").iter();
                    let Some(found) = all.find(|v| v.text("Name") == &**name) else {
                        return gap("a variant with no tree");
                    };
                    of = found;
                }
                let mut fields = of.list("Fields").iter();
                match fields.find(|f| f.text("Name") == &**field) {
                    Some(f) if f.has("Default") => {
                        let node = f.get("Default");
                        tree::value(
                            self,
                            At {
                                source: at.source,
                                node,
                            },
                        )
                    }
                    _ => gap("a field's default with no tree"),
                }
            }
        }
        .map(Rc::new)
    }

    fn sites(&self) -> u32 {
        self.sites.len() as u32
    }

    fn site(&self, n: u32) -> Result<Site> {
        match self.sites.get(n as usize) {
            Some(of) => tree::site(self, of),
            None => gap("a check the program has none of"),
        }
    }

    fn reached(&self, method: FnId, args: &[(Str, Ty)], ty: Ty) -> Result<Reached> {
        let decl = self.tables.func(method);
        let Home::Interface(id) = decl.home else {
            return gap("a function of no interface");
        };
        let interface = self.tables.decl(id);
        if matches!(&*self.tables.kind(ty), Type::Dyn(..) | Type::Both(_)) {
            return Ok(match &*interface.name {
                "Debug" | "Display" | "Equatable" => Reached::Structural,
                _ => Reached::Dispatched,
            });
        }
        if &*interface.name == "Iter" && matches!(&*self.tables.kind(ty), Type::Seq(_)) {
            return Ok(Reached::Structural);
        }
        let find = |p: &Str| args.iter().find(|(n, _)| n == p).map(|x| x.1);
        let of: Vec<Ty> = interface.params.iter().filter_map(find).collect();
        for ty in [ty, self.tables.plain(ty)] {
            let found = self.method(
                (Some(&interface.module), &interface.name),
                &of,
                &decl.name,
                ty,
            )?;
            if let Found::ByParts = found {
                return Ok(Reached::Structural);
            }
            if let Found::Fn(mut found) = found {
                let own = args.iter().filter(|(n, _)| decl.type_params.contains(n));
                // The impl may call the function's own parameters otherwise.
                let names = self.tables.func(found.func).type_params.clone();
                found.args.extend(names.into_iter().zip(own.map(|x| x.1)));
                return Ok(Reached::Fn(found));
            }
        }
        match &*interface.name {
            // One the interface has for every type.
            "Comparable" if self.fn_node(method)?.node.has("Body") => {
                let mut args = args.to_vec();
                args.retain(|(n, _)| &**n != "self");
                args.push(("self".into(), ty));
                Ok(Reached::Fn(Instance {
                    func: method,
                    args,
                    via: None,
                }))
            }
            "Debug" | "Equatable" | "Hashable" | "Comparable" | "Display" => {
                Ok(Reached::Structural)
            }
            "ToJson" | "FromJson" | "ParseFields"
                if matches!(&*self.tables.kind(ty), Type::Record(_)) =>
            {
                Ok(Reached::Structural)
            }
            // Its functions are the language's, for each struct.
            "Struct" => Ok(Reached::Structural),
            name => gap(format!("no impl of {name} found")),
        }
    }

    fn implements(&self, id: ImplId, name: &str) -> Result<Option<FnId>> {
        let imp = self.read_impl(id)?;
        let Some(at) = self.impl_node(id).filter(|_| imp.interface.is_some()) else {
            return Ok(None);
        };
        self.interface_function(at, name).map(Some)
    }

    fn std_type(&self, module: &str, name: &str) -> Result<TypeId> {
        self.type_id(&format!("{module}::{name}"))
    }

    fn option_from(&self, ty: TypeId) -> Result<FnId> {
        let of = self.tables.decl(ty);
        let nodes = self.state.borrow().impl_nodes.clone();
        let own = |key: &str| {
            let Some(name) = key.split_once(":~impl ").map(|x| x.1) else {
                return false;
            };
            let name = name.strip_prefix("OptionFrom<base(").unwrap_or(name);
            name.strip_prefix(&*of.name)
                .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
        };
        for (_, at) in &nodes {
            let key = at.node.text("at");
            let file = at.source.files.get(split_file(key).0);
            if own(key) && file.is_some_and(|f| *f.origin == *of.module) {
                let items = at.node.list("Items");
                if let Some(item) = items.iter().find(|i| i.text("Name") == "option_from") {
                    return self.function(item.text("at"));
                }
            }
        }
        gap("a type's rule nothing tests")
    }

    fn methods(&self, interface: TypeId) -> Result<Vec<FnId>> {
        let decl = self.tables.decl(interface);
        let names = self.method_names(&decl.module, &decl.name);
        let one = |name| self.method_of(&decl.module, &decl.name, name);
        names.into_iter().map(one).collect()
    }

    fn shown(&self, interface: &str, of: &[Ty], method: &str, ty: Ty) -> Result<Option<Instance>> {
        for ty in [ty, self.tables.plain(ty)] {
            match self.method((None, interface), of, method, ty)? {
                Found::Fn(found) => return Ok(Some(found)),
                Found::ByParts => return Ok(None),
                Found::None => {}
            }
        }
        if interface == "Debug" {
            return Ok(None);
        }
        gap(format!("no impl of {interface} found"))
    }
}

/// What an impl has for an interface's function.
enum Found {
    Fn(Instance),
    /// The impl has none, and nor does the interface: the language does it.
    ByParts,
    None,
}

/// The tests of the file the program starts in, in the order it has them, and
/// what its groups give their `boot`.
fn cases<'a>(source: &'a Source<'a>, entry: &str) -> (Vec<TestCase<'a>>, Vec<TestCase<'a>>) {
    let mut out = Vec::new();
    let mut startups = Vec::new();
    let attached = |node: &'a Json<'a>, out: &mut Vec<TestCase<'a>>| {
        for test in node.list("AttachedTests") {
            out.push(TestCase {
                source,
                body: test.get("Body"),
                in_comment: true,
                setups: Vec::new(),
                row: None,
                context: None,
                nth: 0,
                startup: None,
            });
        }
    };
    for node in &source.tree {
        if split_file(node.text("at")).0 != entry {
            continue;
        }
        attached(node, &mut out);
        match node.node() {
            "ImplBlock" => node
                .list("Items")
                .iter()
                .for_each(|i| attached(i, &mut out)),
            "TestDecl" => {
                let group = TestCase {
                    source,
                    body: node,
                    in_comment: false,
                    setups: Vec::new(),
                    row: None,
                    context: None,
                    nth: 0,
                    startup: None,
                };
                in_group(node, &group, &mut out, &mut startups);
            }
            _ => {}
        }
    }
    let mut had: HashMap<&str, usize> = HashMap::new();
    for case in &mut out {
        let nth = had.entry(case.body.text("at")).or_default();
        case.nth = std::mem::replace(nth, *nth + 1);
    }
    out.retain(|c| !c.body.list("Stmts").is_empty());
    (out, startups)
}

fn in_group<'a>(
    node: &'a Json<'a>,
    group: &TestCase<'a>,
    out: &mut Vec<TestCase<'a>>,
    startups: &mut Vec<TestCase<'a>>,
) {
    let some = |n: &'a Json<'a>| (!n.is_null()).then_some(n);
    if !node.flag("Group") {
        out.push(TestCase {
            body: node.get("Body"),
            context: some(node.get("ContextPattern")),
            ..group.clone()
        });
        return;
    }
    let mut inner = group.clone();
    inner.setups.extend(some(node.get("Setup")));
    let tests = node.get("Body").list("Stmts");
    let rows = node.get("Subtests");
    let mut table = rows.get("Rows");
    while table.node() == "GroupedExpr" {
        table = table.get("Expr");
    }
    let values: Vec<_> = match rows.is_null() {
        true => vec![inner.row],
        false => table
            .list("Items")
            .iter()
            .map(|v| Some((rows, v)))
            .collect(),
    };
    for row in values {
        let mut inner = TestCase {
            row,
            ..inner.clone()
        };
        if let Some(given) = node.get("Boot").list("Args").first() {
            inner.startup = Some(startups.len() as u32);
            startups.push(TestCase {
                body: given,
                ..inner.clone()
            });
        }
        for test in tests.iter().filter(|t| t.node() == "TestDecl") {
            in_group(test, &inner, out, startups);
        }
    }
}

/// What a function of the impl `at` does, where the checker made the impl.
fn made_for(at: At) -> Option<Made> {
    if !at.node.has("SynthOriginLine") {
        return None;
    }
    let interface = last_name(at.node.get("Interface"));
    Some(match interface {
        "Comparable" => Made::Compare,
        "ToJson" => Made::ToJson(rename(at, interface)),
        "FromJson" => Made::FromJson(rename(at, interface)),
        "Variants" => Made::Variants,
        "Debug" => Made::NameOnly,
        _ => Made::OptionFrom,
    })
}

/// How the derive of `interface` for the type of the impl `at` spells names,
/// as the type's declaration says.
fn rename(at: At, interface: &str) -> Rename {
    let whole = type_text(at.node.get("Receiver"));
    let name = whole.split('<').next().unwrap_or("");
    let file = split_file(at.node.text("at")).0;
    let declares = |n: &&Json| {
        matches!(n.node(), "StructDef" | "EnumDef" | "TypeDef" | "ExternType")
            && n.text("Name") == name
            && split_file(n.text("at")).0 == file
    };
    let decl = at.source.tree.iter().find(declares);
    let derives = decl.map_or(&[][..], |d| d.list("Decorators")).iter();
    let mut derives = derives
        .filter(|d| d.has("Options") && d.list("Args").iter().any(|a| last_name(a) == interface));
    let options = derives.next().map(|d| d.get("Options").list("Fields"));
    let option = options.and_then(|all| all.iter().find(|f| f.text("Name") == "rename_all"));
    let value = option.map(|f| f.get("Value"));
    let name = value.map_or("", |v| match v.node() {
        "FieldAccess" => v.get("Field").text("Name"),
        _ => v.text("Name").rsplit('.').next().unwrap_or(""),
    });
    match name {
        "Camel" => Rename::Camel,
        "Pascal" => Rename::Pascal,
        "Kebab" => Rename::Kebab,
        "ScreamingSnake" => Rename::ScreamingSnake,
        _ => Rename::Snake,
    }
}

/// What a `phrase`, a `noun` or an `embed` declares.
fn expanded(at: At) -> Result<Option<Made>> {
    let key = at.node.text("at");
    if let Some(why) = at.source.hosts.get(key) {
        let no_json = why.str().into();
        return Ok(Some(Made::Host { no_json }));
    }
    let Some(row) = at.source.made.get(key) else {
        return Ok(None);
    };
    let texts = |name: &str| row.list(name).iter().map(|t| t.str().into()).collect();
    let (name, table) = (row.text("name").into(), row.text("table").into());
    let file = |f: &Json| Embedded {
        path: f.text("Path").into(),
        source: f.text("Source").into(),
        size: f.int("Size"),
        sum: f.text("Sum").into(),
    };
    Ok(Some(match row.text("made") {
        "phrase" => Made::Phrase {
            span: at.source.place(at.node).span,
            name,
            table,
            arguments: texts("arguments"),
        },
        "noun" => Made::Noun { name, table },
        "embed" => Made::Embed {
            files: row.list("files").iter().map(file).collect(),
            missing: texts("missing"),
        },
        other => return gap(format!("an expansion of `{other}`")),
    }))
}

/// The name of an impl by what it is written for.
fn owner(node: &Json) -> String {
    let receiver = type_text(node.get("Receiver"));
    match node.get("Interface") {
        Json::Null => receiver,
        interface => format!("impl {} for {receiver}", type_text(interface)),
    }
}

/// The name a written type ends in: `ToJson` for `json.ToJson`.
pub fn interface_of<'a>(imp: At<'a>) -> Option<(Option<&'a str>, &'a str)> {
    match (
        imp.source.impls.get(imp.node.text("at")),
        imp.node.get("Interface"),
    ) {
        (_, Json::Null) => None,
        (Some(row), _) => Some((Some(row.text("Origin")), row.text("Interface"))),
        (None, written) => Some((None, last_name(written))),
    }
}

/// The last part of a name written with a module's.
pub fn last_name<'b>(node: &'b Json) -> &'b str {
    match node.node() {
        "QualifiedType" => last_name(node.get("Member")),
        _ => node.text("Name"),
    }
}

/// The declaration in `node` of a type called `name` at `start`.
fn type_inside<'b>(
    source: &Source,
    node: &'b Json<'b>,
    name: &str,
    start: usize,
) -> Option<&'b Json<'b>> {
    if matches!(node.node(), "StructDef" | "EnumDef") && node.text("Name") == name {
        let place = source.place(node);
        let (from, to) = (place.offset?, node.text("at"));
        let end = split_file(to).1.split(['-', ':']).nth(1);
        let end: usize = end.and_then(|e| e.parse().ok()).unwrap_or(usize::MAX);
        if (from..=end).contains(&start) {
            return Some(node);
        }
    }
    let fields = node.fields().iter().map(|(_, part)| part);
    let mut parts = fields.chain(node.items());
    parts.find_map(|part| type_inside(source, part, name, start))
}

/// A written type as its declaration's path shows it.
pub fn type_text(node: &Json) -> String {
    let list = |name: &str, between: &str| -> String {
        let items: Vec<String> = node.list(name).iter().map(type_text).collect();
        items.join(between)
    };
    match node.node() {
        "" => "_".into(),
        "SelfType" => "self".into(),
        "QualifiedType" => format!("{}.{}", node.text("Module"), type_text(node.get("Member"))),
        "GenericType" => format!("{}<{}>", node.text("Name"), list("Params", ", ")),
        "SubtypeBaseType" => format!("base({})", node.text("Subtype")),
        "DotVariantType" => format!(".{}", node.text("Name")),
        "ConjunctionType" => list("Members", " and "),
        "FuncType" => match node.get("Return") {
            Json::Null => format!("({})", list("Params", ", ")),
            result => format!("({}) -> {}", list("Params", ", "), type_text(result)),
        },
        "AnonStructType" => {
            let field = |f: &Json| {
                let ty = type_text(f.get("TypeAnnotation"));
                format!("{}: {ty}", f.text("Name"))
            };
            let fields: Vec<_> = node.list("Fields").iter().map(field).collect();
            format!("{{{}}}", fields.join(", "))
        }
        _ => node.text("Name").into(),
    }
}

/// A type as the export writes it.
struct TypeText<'w, 'a, 't> {
    world: &'w World<'a>,
    text: &'t str,
    at: usize,
}

impl<'t> TypeText<'_, '_, 't> {
    fn eat(&mut self, word: &str) -> bool {
        let found = self.text[self.at..].starts_with(word);
        self.at += if found { word.len() } else { 0 };
        found
    }

    fn list(&mut self, close: &str) -> Result<Vec<Ty>> {
        let mut out = Vec::new();
        while !self.eat(close) {
            if !out.is_empty() && !self.eat(", ") {
                return self.fail();
            }
            out.push(self.ty()?);
        }
        Ok(out)
    }

    fn fail<T>(&self) -> Result<T> {
        gap(format!("a type the reader cannot read: {}", self.text))
    }

    /// Everything up to one of `ends`.
    fn word(&mut self, ends: &[char]) -> &'t str {
        let rest = &self.text[self.at..];
        let len = rest.find(ends).unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    fn ty(&mut self) -> Result<Ty> {
        let t = &self.world.tables;
        if self.eat("'") {
            let name = self.word(&[',', '>', ')', '}', ' ', '<']);
            return Ok(t.ty(Type::Param(name.into())));
        }
        if self.eat("?") {
            return Ok(t.ty(Type::Open));
        }
        // What the checker holds a type parameter as in the function it is of.
        if self.eat("\0rigid type parameter::") {
            let name = self.word(&[',', '>', ')', '}', ' ', '<']);
            return Ok(t.ty(Type::Param(name.into())));
        }
        if self.eat("partial ") {
            return self.ty();
        }
        if self.eat("partial<") {
            let ty = self.ty()?;
            self.eat(">");
            return Ok(ty);
        }
        if self.eat("alias ") {
            self.word(&['=']);
            self.eat("= ");
            return self.ty();
        }
        if self.eat("fn[") {
            self.word(&['(']);
            return self.func();
        }
        if self.text[self.at..].starts_with("fn(") {
            self.eat("fn");
            return self.func();
        }
        if self.eat("{") {
            return self.record();
        }
        if self.eat("(") {
            return self.tuple();
        }
        let of_interface = self.eat("dyn ");
        // The name of a type of two subtypes has spaces in it.
        let joined = self.text[self.at..].starts_with('\0');
        let name = match joined {
            true => self.both_names(),
            false => self.word(&['<', '>', ',', ')', '}', ' ', '+']),
        };
        let args = match self.eat("<") {
            true => self.list(">")?,
            false => Vec::new(),
        };
        match (name.is_empty(), joined, args.is_empty()) {
            (true, ..) | (_, true, true) => self.fail(),
            (_, true, false) => Ok(self.world.tables.ty(Type::Meet(args.into()))),
            _ => self.named(name, args, of_interface),
        }
    }

    /// The name of an intersection, which has its types after it again:
    /// `Few<Int> and Short<main::Few<Int>, main::Short>`.
    fn both_names(&mut self) -> &'t str {
        let rest = &self.text[self.at..];
        let (mut deep, mut last, mut before) = (0, 0, ' ');
        for (i, c) in rest.char_indices() {
            match c {
                '<' | '(' | '{' => {
                    last = if deep == 0 { i } else { last };
                    deep += 1;
                }
                '>' if before == '-' => {}
                '>' | ')' | '}' | ',' if deep == 0 => break,
                '>' | ')' | '}' => deep -= 1,
                _ => {}
            }
            before = c;
        }
        self.at += last;
        &rest[..last]
    }

    fn func(&mut self) -> Result<Ty> {
        if !self.eat("(") {
            return self.fail();
        }
        let params = self.list(")")?;
        if !self.eat(" -> ") {
            return self.fail();
        }
        let result = self.ty()?;
        if self.eat(" where {") {
            self.word(&['}']);
            self.eat("}");
        }
        Ok(self.world.tables.ty(Type::Func(params.into(), result)))
    }

    fn record(&mut self) -> Result<Ty> {
        let mut fields: Vec<(Str, Ty)> = Vec::new();
        while !self.eat("}") {
            if !fields.is_empty() && !self.eat(", ") {
                return self.fail();
            }
            let name = self.word(&[':']).into();
            self.eat(": ");
            fields.push((name, self.ty()?));
        }
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(self.world.tables.ty(Type::Record(fields.into())))
    }

    fn tuple(&mut self) -> Result<Ty> {
        let mut items = vec![self.ty()?];
        let joined = self.eat(" + ");
        if joined {
            items.push(self.ty()?);
        }
        let between = if joined { " + " } else { ", " };
        while !self.eat(")") {
            if !self.eat(between) {
                return self.fail();
            }
            items.push(self.ty()?);
        }
        Ok(self.world.tables.ty(match joined {
            true => Type::Both(items.into()),
            false => Type::Tuple(items.into()),
        }))
    }

    fn named(&mut self, name: &str, args: Vec<Ty>, of_interface: bool) -> Result<Ty> {
        let t = &self.world.tables;
        let one = args.first().copied().unwrap_or_else(|| t.ty(Type::Open));
        Ok(t.ty(match name {
            "Int" => Type::Int,
            "String" => Type::String,
            "Unit" => Type::Unit,
            "Float" => Type::Float,
            "Bytes" => Type::Bytes,
            "Byte" => Type::Byte,
            "Decimal" => Type::Decimal,
            "Infallible" => Type::Never,
            "_" => Type::Open,
            "std/bool::Bool" => Type::Bool,
            "List" => Type::List(one),
            "Map" => Type::Map(one, args.get(1).copied().unwrap_or(one)),
            "std/ranges::Range" => Type::Range(one),
            "std/sets::Set" => Type::Set(one),
            "std/vectors::Vector" => Type::Vector(one),
            "std/iter::Iter" if of_interface => Type::Seq(one),
            _ if !name.contains("::") => {
                return gap(format!("a type the reader does not know: {name}"));
            }
            _ => {
                let id = self.world.type_id(name)?;
                match of_interface {
                    true => Type::Dyn(id, args.into()),
                    false => Type::Named(id, args.into()),
                }
            }
        }))
    }
}
