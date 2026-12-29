//! A checked program as the builder asks for it: its tables, and the
//! answers of [`Checker`].
//!
//! Every declaration of the program and of std is in the tables from the
//! start, in two passes: first an id for each, and then what each is, which
//! may name any other. A decision of the checker's is read from its tables.
//! Where one is missing the answer is a [`Gap`](nomi_build::input::Gap).

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::rc::Rc;

use nomi_build::body::{Body, Embedded, Site};
use nomi_build::input::*;
use nomi_build::program::Last;
use nomi_check::arena::{self, DeclId, Id, ParamId};
use nomi_check::known::Item;
use nomi_check::made::{self, Given};
use nomi_check::program::{self as checked, DeclKind, ImplOrigin, Meaning, Program, Target};
use nomi_check::reach::Runs;
use nomi_check::source::Sources;
use nomi_check::types::{FuncType, TypeKind};
use nomi_check::Bodies;
use nomi_syntax::ast::{self, Node, NodeId, TypeExpr, VariantKind};
use nomi_syntax::token::Pos;

use crate::cases::{self, Case};
use crate::reader;
use crate::sites::{self, Sites};
use crate::syntax::{last_name, nodes, place, point, type_text, At, Nodes};

mod answers;
mod declare;

pub use declare::signature;

/// Some lines of a file.
pub type Lines = (arena::FileId, RangeInclusive<u32>);

/// Where a declaration's text is, of either kind of table.
type Key = (arena::FileId, NodeId);

/// A function, and not a [`Bodies`], since a [`World`] is also read as one of
/// a shorter life.
type Check<'a> = Box<dyn Fn(&mut Program, DeclId) + 'a>;

pub struct World<'a> {
    pub sources: &'a Sources,
    pub program: RefCell<Program>,
    /// Has the program's tables hold what is found of a declaration
    /// ([`Bodies::check`]).
    check: Check<'a>,
    tables: Tables,
    entry: arena::FileId,
    root: String,
    /// The files whose declarations the image holds whether or not anything
    /// calls them.
    own: Vec<arena::FileId>,
    /// The declarations and the tests that are not lowered, each by its file
    /// and its lines.
    left_out: Vec<Lines>,
    index: Index<'a>,
    /// What each of the checker's types is here.
    types: RefCell<HashMap<arena::TypeId, Ty>>,
    tests: Vec<Case<'a>>,
    startups: Vec<Case<'a>>,
    pub sites: Sites,
}

/// The two sides' ids of each declaration. The build's are in the order of
/// each list.
#[derive(Default)]
struct Index<'a> {
    nodes: Vec<Nodes<'a>>,
    fns: HashMap<DeclId, FnId>,
    fn_decls: Vec<DeclId>,
    types: HashMap<DeclId, TypeId>,
    type_decls: Vec<DeclId>,
    onces: HashMap<DeclId, OnceId>,
    once_decls: Vec<DeclId>,
    impls: HashMap<arena::ImplId, ImplId>,
    impl_ids: Vec<arena::ImplId>,
    /// The interfaces of std, by name.
    interfaces: HashMap<Str, DeclId>,
    /// The functions, by the text that declares them.
    written: HashMap<Key, DeclId>,
    /// What the bodies define, by where the text names it.
    locals: RefCell<HashMap<(arena::FileId, Pos), arena::LocalId>>,
}

/// Whether the check of a program goes over all of `file`, and does not leave
/// its bodies until something asks for them. A module of std that is lowered
/// with a program is all of it the program's when std's own tests run.
pub fn is_whole(sources: &Sources, file: arena::FileId) -> bool {
    let entry = sources.entry.is_some_and(|x| sources.is_std(x));
    let own = Some(file) == sources.entry || !nomi_build::names::shared(&sources[file].module);
    !sources.is_std(file) || entry && own
}

impl<'a> World<'a> {
    /// `name` is what positions call a file of the program's own, and `root`
    /// the directory its imports are found from.
    pub fn new(
        sources: &'a Sources,
        program: Program,
        name: &dyn Fn(arena::FileId) -> String,
        root: &str,
    ) -> Result<World<'a>> {
        World::of_part(sources, program, name, root, None, Vec::new())
    }

    /// [`World::new`] of the files `own` alone, without what `left_out` has.
    /// Whoever calls a function that is not there finds a gap.
    pub fn of_part(
        sources: &'a Sources,
        mut program: Program,
        name: &dyn Fn(arena::FileId) -> String,
        root: &str,
        own: Option<Vec<arena::FileId>>,
        left_out: Vec<Lines>,
    ) -> Result<World<'a>> {
        let Some(entry) = sources.entry else {
            return gap("a program with no file to start in");
        };
        let bodies = RefCell::new(Bodies::of(sources, &mut program));
        let mut world = World {
            sources,
            check: Box::new(move |program, decl| bodies.borrow_mut().check(program, decl)),
            program: RefCell::new(program),
            tables: Tables::default(),
            entry,
            root: root.into(),
            own: Vec::new(),
            left_out,
            index: Index::default(),
            types: RefCell::default(),
            tests: Vec::new(),
            startups: Vec::new(),
            sites: Sites::default(),
        };
        world.own = own.unwrap_or_else(|| world.own_files());
        for file in sources.ids() {
            let source = &sources[file];
            let std = &*source.package == "std";
            world.tables.add_file(File {
                name: match std {
                    true => format!("{}.nomi", source.module).into(),
                    false => name(file).into(),
                },
                module: (&*source.module).into(),
                std,
            });
            let whole = world.is_own(file);
            world.index.nodes.push(nodes(&source.tree, !whole));
        }
        world.find_defined();
        world.add_all();
        world.set_types();
        world.set_impls();
        world.set_functions();
        world.set_onces();
        (world.tests, world.startups) = cases::of(&sources[entry].tree);
        world.sites = sites::of(&world);
        Ok(world)
    }

    /// The program's files. For a module of std it is that module and what
    /// it imports that is lowered with a program.
    fn own_files(&self) -> Vec<arena::FileId> {
        let std = |file: arena::FileId| &*self.sources[file].package == "std";
        if !std(self.entry) {
            return self.sources.ids().filter(|&x| !std(x)).collect();
        }
        let program = self.program.borrow();
        let (mut out, mut work) = (vec![self.entry], vec![self.entry]);
        let mut seen = out.clone();
        while let Some(file) = work.pop() {
            for import in &program.files[file].imported {
                let next = match import.target {
                    Target::Decl(decl) => program.decls[decl].file,
                    Target::Module(next) => next,
                    Target::Directory(_) | Target::Unresolved => continue,
                };
                if seen.contains(&next) {
                    continue;
                }
                seen.push(next);
                work.push(next);
                if !nomi_build::names::shared(&self.sources[next].module) {
                    out.push(next);
                }
            }
        }
        out
    }

    fn find_defined(&mut self) {
        let program = self.program.borrow();
        for (id, of) in program.decls.iter() {
            if let (Some(node), DeclKind::Function) = (of.node, of.kind) {
                self.index.written.insert((of.file, node), id);
            }
        }
        self.index_locals(&program, 0);
    }

    /// Notes the locals of `program` but for the first `from`.
    fn index_locals(&self, program: &Program, from: usize) {
        let mut locals = self.index.locals.borrow_mut();
        for (id, of) in program.locals.iter().skip(from) {
            locals.insert((of.file, of.pos), id);
        }
    }

    /// Has the checker's tables hold what is found of `decl`: its body, its
    /// defaults and its rule.
    fn have_checked(&self, decl: DeclId) {
        let mut program = self.program.borrow_mut();
        let before = program.locals.len();
        (self.check)(&mut program, decl);
        self.index_locals(&program, before);
    }

    // --- what an id is on the other side ------------------------------------

    pub fn node(&self, key: Key) -> Option<At<'a>> {
        self.index.nodes[key.0.index()].get(&key.1).copied()
    }

    /// Every node of `file`, one of the program's own, in no order.
    pub fn nodes_of(&self, file: arena::FileId) -> impl Iterator<Item = At<'a>> + '_ {
        self.index.nodes[file.index()].values().copied()
    }

    pub fn function(&self, decl: DeclId) -> Result<FnId> {
        match self.index.fns.get(&decl) {
            Some(&id) => Ok(id),
            None => gap("a function the program does not declare"),
        }
    }

    pub fn fn_decl(&self, id: FnId) -> DeclId {
        self.index.fn_decls[id.0 as usize]
    }

    pub fn type_id(&self, decl: DeclId) -> Result<TypeId> {
        match self.index.types.get(&decl) {
            Some(&id) => Ok(id),
            None => gap("a type the program does not declare"),
        }
    }

    pub fn once_id(&self, decl: DeclId) -> Result<OnceId> {
        match self.index.onces.get(&decl) {
            Some(&id) => Ok(id),
            None => gap("a `once` the program does not declare"),
        }
    }

    /// The function that the text at `key` declares.
    pub fn declared_at(&self, key: Key) -> Option<DeclId> {
        self.index.written.get(&key).copied()
    }

    /// What the text defines at `pos`.
    pub fn local_at(&self, file: arena::FileId, pos: Pos) -> Option<arena::LocalId> {
        self.index.locals.borrow().get(&(file, pos)).copied()
    }

    /// The function that `call`, in `file`, calls by its name.
    pub fn called(&self, file: arena::FileId, call: &Node) -> Result<FnId> {
        let program = self.program.borrow();
        let found = program.elaboration.calls.get(&(file, call.head.id));
        match found.and_then(|x| x.decl) {
            Some(decl) => self.function(decl),
            None => gap("a call the checker did not record"),
        }
    }

    pub fn case(&self, n: u32) -> Result<&Case<'a>> {
        match self.tests.get(n as usize) {
            Some(case) => Ok(case),
            None => gap("a test the program has none of"),
        }
    }

    pub fn startup(&self, n: u32) -> Result<&Case<'a>> {
        match self.startups.get(n as usize) {
            Some(case) => Ok(case),
            None => gap("a `boot` the program has none of"),
        }
    }

    pub fn type_decl(&self, id: TypeId) -> DeclId {
        self.index.type_decls[id.0 as usize]
    }

    pub fn once_decl(&self, id: OnceId) -> DeclId {
        self.index.once_decls[id.0 as usize]
    }

    pub fn file_id(&self, file: arena::FileId) -> FileId {
        FileId(file.index() as u32)
    }

    /// The functions of a file's own from `line` on, and the checks of the
    /// literals there.
    pub fn since_line(&self, file: arena::FileId, line: u32) -> Result<Last> {
        let mut last = Last::default();
        for of in self.declared()?.functions {
            let program = self.program.borrow();
            let decl = &program.decls[self.fn_decl(of.func)];
            if decl.file == file && decl.pos.line >= line {
                last.functions.push(of);
            }
        }
        last.sites = self.sites.since_line(self, file, line);
        Ok(last)
    }

    pub fn entry_file(&self) -> arena::FileId {
        self.entry
    }

    fn is_left_out(&self, file: arena::FileId, line: u32) -> bool {
        let mut all = self.left_out.iter();
        all.any(|x| x.0 == file && x.1.contains(&line))
    }

    pub fn is_own(&self, file: arena::FileId) -> bool {
        self.own.contains(&file)
    }

    /// The type of the checker's `ty`.
    pub fn ty(&self, program: &Program, ty: arena::TypeId) -> Ty {
        if let Some(&ty) = self.types.borrow().get(&ty) {
            return ty;
        }
        let all = |items: &[arena::TypeId]| -> Box<[Ty]> {
            items.iter().map(|&x| self.ty(program, x)).collect()
        };
        let t = &self.tables;
        let made = match program.types.kind(ty) {
            TypeKind::Unknown | TypeKind::Var(_) => Type::Open,
            TypeKind::Param(param) => Type::Param(self.param(program, *param)),
            TypeKind::Partial(inner) => return self.ty(program, *inner),
            TypeKind::Tuple(items) => Type::Tuple(all(items)),
            TypeKind::Conjunction(items) => Type::Both(all(items)),
            TypeKind::Intersection(items) => Type::Meet(all(items)),
            TypeKind::Record(fields) => {
                let field = |x: &(nomi_check::names::Name, arena::TypeId)| -> (Str, Ty) {
                    (program.text(x.0).into(), self.ty(program, x.1))
                };
                let mut fields: Vec<_> = fields.iter().map(field).collect();
                fields.sort_by(|a, b| a.0.cmp(&b.0));
                Type::Record(fields.into())
            }
            TypeKind::Func(FuncType { params, ret, .. }) => {
                Type::Func(all(params), self.ty(program, *ret))
            }
            TypeKind::Named(decl, args) => {
                let args = all(args);
                let nth = |i: usize| args.get(i).copied().unwrap_or_else(|| t.ty(Type::Open));
                match program.known.item(*decl) {
                    Some(Item::Int) => Type::Int,
                    Some(Item::Float) => Type::Float,
                    Some(Item::Decimal) => Type::Decimal,
                    Some(Item::String) => Type::String,
                    Some(Item::Byte) => Type::Byte,
                    Some(Item::Bytes) => Type::Bytes,
                    Some(Item::Unit) => Type::Unit,
                    Some(Item::Bool) => Type::Bool,
                    Some(Item::Infallible) => Type::Never,
                    Some(Item::List) => Type::List(nth(0)),
                    Some(Item::Map) => Type::Map(nth(0), nth(1)),
                    Some(Item::Set) => Type::Set(nth(0)),
                    Some(Item::Vector) => Type::Vector(nth(0)),
                    Some(Item::Range) => Type::Range(nth(0)),
                    Some(Item::Iter) => Type::Seq(nth(0)),
                    _ => match (self.index.types.get(decl), program.decls[*decl].kind) {
                        (Some(&id), DeclKind::Interface) => Type::Dyn(id, args),
                        (Some(&id), _) => Type::Named(id, args),
                        (None, _) => Type::Open,
                    },
                }
            }
        };
        let made = t.ty(made);
        self.types.borrow_mut().insert(ty, made);
        made
    }

    /// The checker's type that `ty` is, which holds no type parameter.
    fn back(&self, program: &mut Program, ty: Ty) -> Result<arena::TypeId> {
        let kind = self.tables.kind(ty);
        let mut all = |items: &[Ty]| -> Result<Vec<arena::TypeId>> {
            items.iter().map(|&x| self.back(program, x)).collect()
        };
        let parts = match &*kind {
            Type::Record(_) => Vec::new(),
            kind => all(&kind.parts())?,
        };
        let item = match &*kind {
            Type::Unit => Item::Unit,
            Type::Never => Item::Infallible,
            Type::Bool => Item::Bool,
            Type::Int => Item::Int,
            Type::Float => Item::Float,
            Type::Byte => Item::Byte,
            Type::String => Item::String,
            Type::Bytes => Item::Bytes,
            Type::Decimal => Item::Decimal,
            Type::List(_) => Item::List,
            Type::Map(..) => Item::Map,
            Type::Set(_) => Item::Set,
            Type::Vector(_) => Item::Vector,
            Type::Range(_) => Item::Range,
            Type::Seq(_) => Item::Iter,
            Type::Named(id, _) | Type::Dyn(id, _) => {
                let decl = self.index.type_decls[id.0 as usize];
                return Ok(program.types.named(decl, &parts));
            }
            Type::Both(_) => return Ok(program.conjunction(&parts)),
            Type::Meet(_) => return Ok(program.intersection(&parts)),
            Type::Tuple(_) => return Ok(program.types.tuple(&parts)),
            Type::Func(params, _) => {
                let (params, ret) = parts.split_at(params.len());
                return match ret {
                    [ret] => Ok(program.types.func(params, *ret)),
                    _ => gap("a function type with no result"),
                };
            }
            Type::Record(fields) => {
                let mut made = Vec::new();
                for (name, ty) in fields.iter() {
                    made.push((program.names.intern(name), self.back(program, *ty)?));
                }
                return Ok(program.types.intern(TypeKind::Record(made.into())));
            }
            Type::Param(name) => {
                return gap(format!("an impl asked of the type parameter {name}"));
            }
            Type::Open => return Ok(program.types.unknown()),
        };
        match program.known.get(item) {
            Some(decl) => Ok(program.types.named(decl, &parts)),
            None => gap("a type std does not declare"),
        }
    }

    pub fn param(&self, program: &Program, param: ParamId) -> Str {
        program.text(program.types.params[param].name).into()
    }

    /// The type the annotation `ty` in `file` names.
    pub fn written(&self, program: &Program, file: arena::FileId, ty: &TypeExpr) -> Result<Ty> {
        match program.elaboration.types.get(&(file, ty.head.id)) {
            Some(&ty) => Ok(self.ty(program, ty)),
            None => gap("a type the checker did not record"),
        }
    }
}
