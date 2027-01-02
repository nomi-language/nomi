//! Whether code runs under the application whose fields it reads.
//!
//! The `boot` of an entry makes the program's application, a struct
//! (`apps`), and `App.logger` reads a field of it wherever it is written.
//! So everything that a program starts from has to run under a `boot` of the
//! type that the code it reaches reads: `main` under its own file's, a test
//! under its group's. A `boot` itself runs before there is an application.
//!
//! `Walks` finds what code reaches: the calls in it, the functions and
//! lambdas it passes to them, and those that what it calls may give back.

use std::rc::Rc;

use nomi_syntax::ast::{
    AttachedTest, Binding, Call as WrittenCall, ExternFunc, FieldAccess, FuncDef, Ident, Lambda,
    ListLit, Node, NodeId, NodeKind, StructLit, TestDecl, TupleLit, TypeIdent,
};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, LocalId};
use crate::body::demand;
use crate::declare::{Declaring, Part};
use crate::diagnostic::Problem;
use crate::elaborate::{Call, Reach};
use crate::program::{DeclKind, Means, Program};
use crate::table::{HashMap, HashSet};

use super::entry::is_entry_boot;
use super::{at_block, At, Rules, Site};

/// A read of an application's field that no `boot` stands behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unbooted {
    /// Under no `boot`.
    None { root: Root, read: Box<Read> },
    /// Under one of another type, or none that is known.
    Other {
        root: Root,
        boots: Option<Box<str>>,
        read: Box<Read>,
    },
    /// Of the fields of two types.
    Two {
        root: Root,
        reads: Box<(Read, Read)>,
    },
    /// By what runs before the `boot` is done.
    Early(Box<Read>),
}

/// What a program starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    Program,
    Test,
    Setup,
}

/// A read of a field, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    app: DeclId,
    field: Box<str>,
    /// The file's own name.
    file: Box<str>,
    line: u32,
}

impl Unbooted {
    pub(crate) fn message(&self, program: &Program) -> String {
        let shown = |x: &Read| {
            let app = program.text(program.decls[x.app].name);
            format!("`{app}.{}` ({}.nomi:{})", x.field, x.file, x.line)
        };
        let named = |x: &Root| match x {
            Root::Program => "this program",
            Root::Test => "this test",
            Root::Setup => "this group's setup",
        };
        match self {
            Unbooted::None { root, read } => format!(
                "{} has no boot, but code it runs reads {}",
                named(root),
                shown(read)
            ),
            Unbooted::Other { root, boots, read } => format!(
                "{} boots `{}`, but code it runs reads {}",
                named(root),
                boots.as_deref().unwrap_or("?"),
                shown(read)
            ),
            Unbooted::Two { root, reads } => format!(
                "code {} runs reads {} and {}; one boot publishes one application type",
                named(root),
                shown(&reads.0),
                shown(&reads.1)
            ),
            Unbooted::Early(read) => format!(
                "boot runs before any application field is published, but code it runs reads {}",
                shown(read)
            ),
        }
    }
}

/// Finds the applications of the program: the structs that the `boot` of an
/// entry gives.
pub(crate) fn apps(declared: &mut Declaring<'_>) {
    let files = declared.program.files_of(declared.sources);
    let mut found = HashSet::default();
    for file in files {
        let boot = Rules { declared, file }.entry_boot();
        found.extend(boot.and_then(|x| x.app));
    }
    declared.program.apps = found;
}

/// Reports what `file` starts under no `boot` or under the wrong one.
pub(crate) fn roots<'a>(declared: &mut Declaring<'a>, file: FileId, walks: &mut Walks<'a>) {
    // What std starts, its tests, runs in no program that has one.
    let is_std = &*declared.sources[file].package == "std";
    if is_std || declared.program.apps.is_empty() {
        return;
    }
    let mut found = Found {
        rules: Rules { declared, file },
        walks,
        out: Vec::new(),
    };
    for node in found.rules.tree() {
        found.item(node);
    }
    let out = std::mem::take(&mut found.out);
    for (pos, what) in out {
        found.rules.report(pos, Problem::Unbooted(what));
    }
}

/// The `boot` that something runs under, and where an error about it goes.
type Frame = Option<(DeclId, Pos)>;

struct Found<'r, 'a> {
    rules: Rules<'r, 'a>,
    walks: &'r mut Walks<'a>,
    out: Vec<(Pos, Unbooted)>,
}

impl<'a> Found<'_, 'a> {
    fn item(&mut self, node: &'a Node) {
        let mut tests = Vec::new();
        attached(At::node(node), &mut tests);
        for (pos, body) in tests {
            self.root(body, None, Root::Test, pos);
        }
        match &node.kind {
            NodeKind::FuncDef(x) => self.function(node, x),
            NodeKind::TestDecl(x) if x.group => self.group(node.head.pos, x),
            NodeKind::TestDecl(x) => self.test(node, x, None),
            _ => {}
        }
    }

    fn test(&mut self, node: &'a Node, x: &'a TestDecl, frame: Frame) {
        if let Some(body) = &x.body {
            self.root(at_block(body), frame, Root::Test, node.head.pos);
        }
    }

    fn function(&mut self, node: &'a Node, x: &'a FuncDef) {
        let Some(body) = &x.body else {
            return;
        };
        let boot = self.rules.entry_boot();
        if boot.as_ref().is_some_and(|x| x.pos == node.head.pos) {
            self.early(at_block(body), node.head.pos);
        }
        if &*x.name == "main" {
            let frame = boot.map(|x| (x.decl, x.pos));
            self.root(at_block(body), frame, Root::Program, node.head.pos);
        }
    }

    fn group(&mut self, pos: Pos, x: &'a TestDecl) {
        let mut frame = None;
        if let Some(NodeKind::Call(call)) = x.boot.as_deref().map(|x| &x.kind) {
            for arg in &call.args {
                self.early(At::node(arg), x.boot_pos);
            }
            let name = At::node(&call.func).name_pos();
            if let Some(Means::Decl(decl)) = name.and_then(|x| self.rules.means(x)) {
                let boots = is_boot(self.rules.declared, decl);
                frame = boots.then_some((decl, x.boot_pos));
            }
        }
        if let Some(setup) = &x.setup {
            self.root(At::node(setup), frame, Root::Setup, pos);
        }
        for child in x.body.iter().flat_map(|x| &x.kind.stmts) {
            match &child.kind {
                NodeKind::TestDecl(x) if !x.group => self.test(child, x, frame),
                _ => {}
            }
        }
    }

    /// Reports a read that `body` reaches and that the `boot` of `frame`
    /// does not stand behind, at it, or at `pos` where there is none.
    fn root(&mut self, body: At<'a>, frame: Frame, root: Root, pos: Pos) {
        let file = self.rules.file;
        let mut reads = self.walks.reached(self.rules.declared, file, body);
        let Some(first) = reads.first() else {
            return;
        };
        let app = first.app;
        let other = reads.iter().position(|x| x.app != app);
        let other = other.map(|x| reads.swap_remove(x));
        let read = Box::new(reads.swap_remove(0));
        let what = match (other, frame) {
            (Some(other), _) => {
                let reads = Box::new((*read, other));
                Unbooted::Two { root, reads }
            }
            (None, None) => Unbooted::None { root, read },
            (None, Some((boot, _))) => {
                let program = self.rules.program();
                let gives = self.rules.booted(boot);
                let named = gives.and_then(|x| program.types.as_named(x));
                if named.is_some_and(|x| x.0 == app) {
                    return;
                }
                let boots = gives.map(|x| program.display(x).into());
                Unbooted::Other { root, boots, read }
            }
        };
        self.add(frame.map_or(pos, |x| x.1), what);
    }

    fn early(&mut self, code: At<'a>, pos: Pos) {
        let file = self.rules.file;
        let reads = self.walks.reached(self.rules.declared, file, code);
        if let Some(read) = reads.into_iter().next() {
            self.add(pos, Unbooted::Early(Box::new(read)));
        }
    }

    fn add(&mut self, pos: Pos, what: Unbooted) {
        let found = (pos, what);
        if !self.out.contains(&found) {
            self.out.push(found);
        }
    }
}

/// Adds the tests in the comments of a declaration, and of the functions that it
/// holds, as an `impl` and the body of a type do.
fn attached<'a>(of: At<'a>, out: &mut Vec<(Pos, At<'a>)>) {
    of.below(&mut |x| {
        if let (Some(head), Some(test)) = (x.head, x.cast::<AttachedTest>()) {
            out.push((head.pos, at_block(&test.body)));
        } else if x.cast::<FuncDef>().is_some() || x.cast::<ExternFunc>().is_some() {
            attached(x, out);
        }
    });
}

/// Whether `decl` is the `boot` of an entry, which runs before everything
/// else does.
fn is_boot(declared: &Declaring<'_>, decl: DeclId) -> bool {
    let file = declared.program.decls[decl].file;
    is_entry_boot(&declared.program, &declared.sources[file].tree, decl)
}

/// What one body does: the reads in it, and the functions it runs.
#[derive(Default)]
struct Ran {
    reads: Vec<(FileId, NodeId, Read)>,
    calls: Vec<DeclId>,
    /// The code gone over. A lambda may call what holds it.
    entered: HashSet<(FileId, Pos)>,
}

/// What a file's text says that a walk asks for by place.
#[derive(Default)]
pub(super) struct Placed<'a> {
    /// The value of each binding.
    values: HashMap<Pos, &'a Node>,
    /// What may use an interface's function, by where its name is.
    uses: HashMap<Pos, Vec<Using<'a>>>,
}

/// A call, or a name that is no call.
enum Using<'a> {
    Call(Site<'a>),
    Name(NodeId),
}

/// What code of the program reaches. A function is gone over once.
#[derive(Default)]
pub(crate) struct Walks<'a> {
    functions: HashMap<DeclId, Rc<Ran>>,
    placed: HashMap<FileId, Rc<Placed<'a>>>,
}

impl<'a> Walks<'a> {
    /// The reads that `code` of `file` reaches: its own, and then those of
    /// each function it runs.
    fn reached(&mut self, declared: &mut Declaring<'a>, file: FileId, code: At<'a>) -> Vec<Read> {
        let mut own = Walk::new(self, declared);
        own.enter(file, code);
        let own = own.ran;
        let mut seen = HashSet::default();
        let mut out = Vec::new();
        let mut take = |ran: &Ran| {
            for (file, node, read) in &ran.reads {
                if seen.insert((*file, *node)) {
                    out.push(read.clone());
                }
            }
        };
        take(&own);
        let mut calls = own.calls;
        let mut next = 0;
        let mut visited = HashSet::default();
        while let Some(&decl) = calls.get(next) {
            next += 1;
            if visited.insert(decl) {
                let ran = self.function(declared, decl);
                take(&ran);
                calls.extend(&ran.calls);
            }
        }
        out
    }

    fn function(&mut self, declared: &mut Declaring<'a>, decl: DeclId) -> Rc<Ran> {
        if let Some(ran) = self.functions.get(&decl) {
            return ran.clone();
        }
        let mut walk = Walk::new(self, declared);
        if let Some((file, body)) = walk.body(decl) {
            walk.enter(file, body);
        }
        let ran = Rc::new(walk.ran);
        self.functions.insert(decl, ran.clone());
        ran
    }

    pub(super) fn placed(&mut self, declared: &Declaring<'a>, file: FileId) -> Rc<Placed<'a>> {
        let entry = self.placed.entry(file);
        let of = entry.or_insert_with(|| Rc::new(Placed::of(declared, file)));
        of.clone()
    }
}

impl<'a> Placed<'a> {
    fn of(declared: &Declaring<'a>, file: FileId) -> Placed<'a> {
        let mut out = Placed::default();
        for at in declared.nodes(file).iter() {
            if let (Some(head), Some(x)) = (at.head, at.cast::<Binding>()) {
                out.values.insert(head.pos, &*x.value);
            }
            let (using, name) = match Site::of(at) {
                Some(site) => {
                    let name = At::node(&site.call.func).name_pos();
                    (Some(Using::Call(site)), name)
                }
                None => (at.head.map(|x| Using::Name(x.id)), at.name_pos()),
            };
            if let (Some(using), Some(name)) = (using, name) {
                out.uses.entry(name).or_default().push(using);
            }
        }
        out
    }

    /// The impl's function that the use of an interface's at `pos` of `file`
    /// reaches.
    pub(super) fn reached(&self, program: &Program, file: FileId, pos: Pos) -> Option<DeclId> {
        let mut uses = self.uses.get(&pos)?.iter().rev();
        uses.find_map(|x| {
            let used = match *x {
                Using::Call(site) => program.call_at(file, site),
                Using::Name(node) => program.elaboration.references.get(&(file, node)),
            };
            program.answering(used?)
        })
    }
}

impl Program {
    /// The impl's own function that `call` of an interface's runs.
    fn answering(&self, call: &Call) -> Option<DeclId> {
        let member = call.decl?;
        let Reach::Impl(block) = call.through.as_ref()?.reach? else {
            return None;
        };
        Some(self.runs(block, member)).filter(|x| *x != member)
    }
}

/// The body of the function `decl`, or an interface's default one.
pub(super) fn body_of<'a>(declared: &Declaring<'a>, decl: DeclId) -> Option<At<'a>> {
    match declared.part(decl)? {
        Part::Node(node) => match &node.kind {
            NodeKind::FuncDef(x) => x.body.as_ref().map(|x| at_block(x)),
            _ => None,
        },
        Part::Method(x) => x.kind.body.as_deref().map(At::node),
        Part::Variant(_) => None,
    }
}

/// One body being gone over.
struct Walk<'w, 'd, 'a> {
    walks: &'w mut Walks<'a>,
    declared: &'d mut Declaring<'a>,
    ran: Ran,
}

impl<'w, 'd, 'a> Walk<'w, 'd, 'a> {
    fn new(walks: &'w mut Walks<'a>, declared: &'d mut Declaring<'a>) -> Walk<'w, 'd, 'a> {
        Walk {
            walks,
            declared,
            ran: Ran::default(),
        }
    }

    /// The body of the function `decl`, checked, and its file.
    fn body(&mut self, decl: DeclId) -> Option<(FileId, At<'a>)> {
        demand(self.declared, decl);
        let body = body_of(self.declared, decl)?;
        Some((self.declared.program.decls[decl].file, body))
    }

    /// Goes over code that runs.
    fn enter(&mut self, file: FileId, code: At<'a>) {
        let pos = code.head.map(|x| x.pos);
        if pos.is_none_or(|x| self.ran.entered.insert((file, x))) {
            self.run(file, code);
        }
    }

    /// Goes over `at` and what is in it, but for the functions and lambdas
    /// it holds, which run where something calls them.
    fn run(&mut self, file: FileId, at: At<'a>) {
        if at.cast::<FuncDef>().is_some() || at.cast::<Lambda>().is_some() {
            return;
        }
        if at.cast::<FieldAccess>().is_some() {
            self.read(file, at);
        }
        if let Some(call) = at.cast::<WrittenCall>() {
            let func = At::node(&call.func);
            self.follow(file, func, &mut HashSet::default());
            // A variant keeps what it is given and runs none of it.
            let program = &self.declared.program;
            let of = self.means(file, func);
            let holds =
                matches!(of, Some(Means::Decl(x)) if program.decls[x].kind == DeclKind::Variant);
            for arg in call.args.iter().filter(|_| !holds) {
                self.follow(file, At::node(arg), &mut HashSet::default());
            }
        }
        at.below(&mut |x| self.run(file, x));
    }

    fn read(&mut self, file: FileId, at: At<'a>) {
        let (Some(head), Some(pos)) = (at.head, at.name_pos()) else {
            return;
        };
        let program = &self.declared.program;
        let Some(of) = program.elaboration.app_reads.get(&(file, head.id)) else {
            return;
        };
        let read = Read {
            app: of.app,
            field: program.text(of.field).into(),
            file: self.declared.sources[file].short_name().into(),
            line: pos.line,
        };
        self.ran.reads.push((file, head.id, read));
    }

    fn means(&self, file: FileId, at: At<'a>) -> Option<Means> {
        let uses = &self.declared.program.uses;
        uses.get(&(file, at.name_pos()?)).map(|x| x.means)
    }

    fn call(&mut self, decl: DeclId) {
        if !is_boot(self.declared, decl) && !self.ran.calls.contains(&decl) {
            self.ran.calls.push(decl);
        }
    }

    /// Goes over what running the value `at` may run. `seen` holds the names
    /// followed on the way.
    fn follow(&mut self, file: FileId, at: At<'a>, seen: &mut HashSet<Named>) {
        if let Some(x) = at.cast::<Lambda>() {
            self.enter(file, at_block(&x.body));
            return;
        }
        if let Some(x) = at.cast::<WrittenCall>() {
            self.given_back(file, At::node(&x.func), seen);
            return;
        }
        if is_literal(at) {
            self.held(file, at, seen);
            return;
        }
        let means = match self.means(file, at) {
            None | Some(Means::Field { .. }) => {
                if let Some(x) = at.cast::<FieldAccess>() {
                    self.follow(file, At::node(&x.object), seen);
                }
                return;
            }
            Some(means) => means,
        };
        let placed = self.walks.placed(self.declared, file);
        let program = &self.declared.program;
        let pos = at.name_pos();
        if let Some(decl) = pos.and_then(|x| placed.reached(program, file, x)) {
            self.call(decl);
            return;
        }
        let program = &self.declared.program;
        match means {
            Means::Local(local) if seen.insert(Named::Local(local)) => {
                if let Some(value) = placed.values.get(&program.locals[local].pos) {
                    self.follow(file, At::node(value), seen);
                }
            }
            Means::Decl(decl) if seen.insert(Named::Decl(decl)) => match program.decls[decl].kind {
                DeclKind::Function => self.call(decl),
                DeclKind::Member => self.dispatch(decl),
                _ => {}
            },
            _ => {}
        }
    }

    /// Goes over what a call of `func` may give its caller to run: every
    /// function its body names or makes.
    fn given_back(&mut self, file: FileId, func: At<'a>, seen: &mut HashSet<Named>) {
        let Some(Means::Decl(decl)) = self.means(file, func) else {
            return;
        };
        let of = &self.declared.program.decls[decl];
        let is = of.kind == DeclKind::Function && !is_boot(self.declared, decl);
        if is && seen.insert(Named::Decl(decl)) {
            if let Some((file, body)) = self.body(decl) {
                self.held(file, body, seen);
            }
        }
    }

    fn held(&mut self, file: FileId, at: At<'a>, seen: &mut HashSet<Named>) {
        let is_name = at.cast::<Ident>().is_some() || at.cast::<TypeIdent>().is_some();
        let runs = at.cast::<Lambda>().is_some() || at.cast::<WrittenCall>().is_some();
        if is_name || runs {
            self.follow(file, at, seen);
        }
        at.below(&mut |x| self.held(file, x, seen));
    }

    /// An interface's function may run its default or that of any impl.
    fn dispatch(&mut self, member: DeclId) {
        if let Some((file, body)) = self.body(member) {
            self.enter(file, body);
        }
        let program = &self.declared.program;
        let of = &program.decls[member];
        let blocks = program.impls.iter().map(|x| x.1);
        let blocks = blocks.filter(|x| x.interface.is_some() && x.interface == of.parent);
        let items = blocks.flat_map(|x| x.items.iter().copied());
        let mut items: Vec<DeclId> = items
            .filter(|x| program.decls[*x].name == of.name)
            .collect();
        items.sort_by_key(|x| {
            let of = &program.decls[*x];
            (&*self.declared.sources[of.file].module, of.pos)
        });
        items.into_iter().for_each(|x| self.call(x));
    }
}

/// A name that a walk has followed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Named {
    Decl(DeclId),
    Local(LocalId),
}

fn is_literal(at: At<'_>) -> bool {
    at.cast::<StructLit>().is_some()
        || at.cast::<ListLit>().is_some()
        || at.cast::<TupleLit>().is_some()
}
