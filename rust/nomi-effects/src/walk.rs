//! The functions that a program can run: everything that can be reached from
//! where it starts.
//!
//! The walk counts more than a run does. A call through an interface reaches
//! each implementation, and a function that is made into a value is reached
//! whether or not it is called.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use nomi_image::*;

use crate::calls::crosses;
use crate::edge::{Edge, Step};
use crate::held::{Held, Types};
use crate::linked::{base, Linked};

/// Where a walk starts.
#[derive(Clone, Copy, Debug)]
pub struct Roots<'a> {
    pub funcs: &'a [FuncId],
    /// `Edge::Root`, or `Edge::Test` for test cases.
    pub kind: Edge,
    pub boots: &'a [SymbolId],
    /// Taken once everything else is walked, and only where nothing reached
    /// them: a function that both reach keeps the way from the others.
    pub late: &'a [FuncId],
}

/// What a run of the entry's test cases starts from, of those whose name
/// `is_taken` takes.
pub fn test_roots(image: &Image, is_taken: &dyn Fn(&str) -> bool) -> (Vec<FuncId>, Vec<SymbolId>) {
    let entry = entry(image);
    let boot = entry.and_then(|x| x.boot);
    let mut out = (Vec::new(), boot.into_iter().collect::<Vec<_>>());
    let taken = |x: &&TestCase| is_taken(&String::from_utf8_lossy(&image[x.name]));
    for case in entry.iter().flat_map(|x| x.tests.iter()).filter(taken) {
        out.0.push(case.func);
        if let Some(boot) = case.group.boot {
            out.1.push(boot);
            out.1.extend(case.group.startup);
        }
    }
    out
}

/// What a run of the entry's `main` starts from.
pub fn main_roots(image: &Image) -> (Vec<FuncId>, Vec<SymbolId>) {
    let Some(module) = entry(image) else {
        return Default::default();
    };
    let named = |id: FuncId| {
        let func = &image[id];
        image[func.name] == *b"main" && func.params.is_empty()
    };
    let mut funcs = Vec::new();
    if let Some(main) = module.funcs.iter().copied().find(|&x| named(x)) {
        funcs.push(main);
        let holds = |&id: &FuncId| image[id].sym == module.main_failure;
        if module.main_failure.is_some() {
            funcs.extend(module.funcs.iter().copied().find(holds));
        }
    }
    (funcs, module.boot.into_iter().collect())
}

/// The same with each function that a host calls.
pub fn host_roots(image: &Image) -> (Vec<FuncId>, Vec<SymbolId>) {
    let (mut funcs, boots) = main_roots(image);
    funcs.extend(image.exports.iter().map(|x| x.func));
    (funcs, boots)
}

/// All that a built program runs of `image`: what [`host_roots`] reach, and what
/// the exports and the `host fn`s turn their values from JSON and to it with.
pub fn built(image: &Image) -> Walk<'_> {
    let (mut funcs, boots) = host_roots(image);
    for x in &image.exports {
        funcs.extend(x.params.iter().map(|p| p.decode).chain(x.encode));
    }
    for x in &image.host_fns {
        funcs.extend(x.params.iter().filter_map(|p| p.encode).chain(x.decode));
    }
    let roots = Roots {
        funcs: &funcs,
        kind: Edge::Root,
        boots: &boots,
        late: &[],
    };
    Walk::new(image, roots)
}

/// All that the tests of `image` run, each of them or only one.
pub fn tested(image: &Image) -> Walk<'_> {
    let (funcs, boots) = test_roots(image, &|_| true);
    let roots = Roots {
        funcs: &funcs,
        kind: Edge::Test,
        boots: &boots,
        late: &[],
    };
    Walk::new(image, roots)
}

pub(crate) fn entry(image: &Image) -> Option<&Module> {
    image.entry.map(|x| &image[x])
}

/// One way out of a function, by the instruction that takes it.
#[derive(Clone, Copy)]
pub(crate) struct Way<'i> {
    pub to: FuncId,
    pub kind: Edge,
    pub at: &'i Instr,
}

/// What first reached a declaration that the image has no function for.
pub(crate) struct Lack {
    pub from: String,
    /// The function, when it was one's code.
    by: Option<FuncId>,
}

pub struct Walk<'i> {
    pub(crate) linked: Rc<Linked<'i>>,
    /// The functions reached by their position, then their name, then when the
    /// walk reached them. Two instances of a generic function have the same
    /// position and name.
    pub(crate) order: Vec<FuncId>,
    /// How each was first reached, and from what.
    kinds: HashMap<FuncId, Edge>,
    parents: HashMap<FuncId, FuncId>,
    pub(crate) ways: HashMap<FuncId, Vec<Way<'i>>>,
    late: HashSet<FuncId>,
    /// What the image has no function for, by its name.
    pub(crate) missing: BTreeMap<(String, SymbolId), Lack>,
    types: Types,
    queue: Vec<FuncId>,
    at: Option<(FuncId, &'i Instr)>,
}

impl<'i> Walk<'i> {
    pub fn new(image: &'i Image, roots: Roots) -> Walk<'i> {
        Walk::of(Rc::new(Linked::new(image)), roots)
    }

    pub(crate) fn of(linked: Rc<Linked<'i>>, roots: Roots) -> Walk<'i> {
        let image = linked.image;
        let mut w = Walk {
            linked,
            order: Vec::new(),
            kinds: HashMap::new(),
            parents: HashMap::new(),
            ways: HashMap::new(),
            late: HashSet::new(),
            missing: BTreeMap::new(),
            types: Types::default(),
            queue: Vec::new(),
            at: None,
        };
        for &boot in roots.boots {
            w.boot(boot);
        }
        for &func in roots.funcs {
            w.push(func, roots.kind);
        }
        w.drain();
        for &func in roots.late {
            w.push_late(func, roots.kind);
        }
        if !roots.late.is_empty() {
            w.made(roots.late, roots.kind);
        }
        let linked = &w.linked;
        let place = |x: &FuncId| image[*x].pos;
        w.order.sort_by(|a, b| {
            let names = || linked.name(*a).cmp(linked.name(*b));
            linked.compare(place(a), place(b)).then_with(names)
        });
        w
    }

    /// A group's boot that fails ends each of its cases, whose report shows
    /// the error.
    fn boot(&mut self, sym: SymbolId) {
        self.symbol(sym, "boot", Edge::Boot);
        let Some(&render) = self.linked.boots.get(&sym) else {
            return;
        };
        if let Some(render) = render {
            self.symbol(render, "boot failure", Edge::Boot);
        }
        let Some(func) = self.linked.function(sym) else {
            return;
        };
        let home = self.linked.home(func);
        for block in self.linked.blocks(func) {
            if let Some(Term::Return(x)) = &block.term {
                if x.has_val {
                    let held = self.returned(holds(home, x.val));
                    self.row_debugs(&held, "boot");
                }
            }
        }
    }

    fn push(&mut self, func: FuncId, kind: Edge) {
        if let Some((from, at)) = self.at {
            let way = Way { to: func, kind, at };
            self.ways.entry(from).or_default().push(way);
        }
        if self.kinds.contains_key(&func) {
            return;
        }
        self.kinds.insert(func, kind);
        self.order.push(func);
        if let Some((from, _)) = self.at {
            self.parents.insert(func, from);
        }
        self.queue.push(func);
    }

    fn push_late(&mut self, func: FuncId, kind: Edge) {
        if !self.kinds.contains_key(&func) {
            self.late.insert(func);
            self.at = None;
            self.push(func, kind);
            self.drain();
        }
    }

    fn drain(&mut self) {
        while let Some(func) = self.queue.pop() {
            for instr in self.linked.instrs(func) {
                self.at = Some((func, instr));
                self.visit(func, instr);
            }
        }
        self.at = None;
    }

    /// Takes the bodies that a caller of the late roots may run with a value
    /// of a type that they make: what shows, compares or hashes it, and what
    /// answers an interface for it.
    fn made(&mut self, late: &[FuncId], kind: Edge) {
        let bodies = self.linked.bodies();
        let mut visited = HashSet::new();
        let mut made = HashSet::new();
        let mut queue = std::collections::VecDeque::from(late.to_vec());
        while let Some(func) = queue.pop_front() {
            if !visited.insert(func) {
                continue;
            }
            for instr in self.linked.instrs(func) {
                let Some(name) = self.linked.makes(instr).map(str::to_string) else {
                    continue;
                };
                if !made.insert(name.clone()) {
                    continue;
                }
                for &sym in bodies.get(&name).into_iter().flatten() {
                    let is_host = self.linked.image[self.linked.image[sym].link].is_empty();
                    match self.linked.function(sym) {
                        Some(body) if self.linked.is_std(body) => {}
                        Some(body) => {
                            self.push_late(body, kind);
                            queue.push_back(body);
                        }
                        None if is_host => {}
                        None => self.miss(sym, &name),
                    }
                }
            }
            queue.extend(self.ways(func).iter().map(|x| x.to));
        }
    }

    pub(crate) fn ways(&self, func: FuncId) -> &[Way<'i>] {
        self.ways.get(&func).map_or(&[], Vec::as_slice)
    }

    fn symbol(&mut self, sym: SymbolId, from: &str, kind: Edge) {
        match self.linked.function(sym) {
            Some(func) => self.push(func, kind),
            None => self.miss(sym, from),
        }
    }

    fn miss(&mut self, sym: SymbolId, from: &str) {
        let name = self.linked.symbol(sym).to_string();
        let by = self.at.map(|x| x.0);
        let from = || Lack {
            from: from.to_string(),
            by,
        };
        self.missing.entry((name, sym)).or_insert_with(from);
    }

    fn row_debugs(&mut self, held: &Held, from: &str) {
        for sym in held.of(&self.linked.row_debugs) {
            self.symbol(sym, from, Edge::Debug);
        }
    }

    /// What a failed test's report may show of a value of `ty` that ended it:
    /// the payload of its `Err`.
    fn returned(&mut self, ty: Option<ValTypeId>) -> Held {
        let ty = ty.map(|x| &self.linked.image[x]);
        let layout = ty.filter(|x| x.kind == ValKind::Enum);
        let Some(layout) = layout.and_then(|x| x.layout.as_ref()) else {
            return Held::any();
        };
        let mut out = Held::default();
        for variant in &layout.variants {
            if self.linked.str(variant.name) == "Err" {
                for field in &variant.fields {
                    out.join(&self.types.held(&self.linked, Some(field.ty), true));
                }
            }
        }
        out
    }

    fn held(&mut self, func: &Func, temps: &[Temp], rendered: bool) -> Held {
        let mut out = Held::default();
        for &temp in temps {
            out.join(&self.types.held(&self.linked, holds(func, temp), rendered));
        }
        out
    }

    fn visit(&mut self, id: FuncId, instr: &'i Instr) {
        let func = self.linked.home(id);
        let from = self.linked.name(id).to_string();
        let keys = keyed(instr);
        if !keys.is_empty() {
            let held = self.held(func, &keys, false);
            for table in [held.of(&self.linked.equates), held.of(&self.linked.hashes)] {
                for sym in table {
                    self.symbol(sym, &from, Edge::Keys);
                }
            }
        }
        match instr {
            Instr::Call(x) => self.call(x, &from),
            Instr::Defer(x) => self.call(&x.call, &from),
            Instr::FuncValue(x) => self.push(x.body, Edge::Value),
            Instr::Ref(x) if x.kind == RefKind::Func => self.symbol(x.sym, &from, Edge::Value),
            Instr::Ref(x) if x.kind == RefKind::Once => match self.linked.initializer(x.sym) {
                Some(func) => self.push(func, Edge::Once),
                None => self.miss(x.sym, &from),
            },
            Instr::Assert(_) | Instr::Record(_) | Instr::Subtests(_) => {
                let held = self.held(func, &reported(instr), true);
                self.row_debugs(&held, &from);
            }
            // The walk does not tell a test case's body from another.
            Instr::Try(x) => {
                let held = self.returned(holds(func, x.src));
                self.row_debugs(&held, &from);
            }
            Instr::Render(x) => self.render(func, x, &from),
            _ => {}
        }
    }

    fn render(&mut self, func: &Func, x: &Render, from: &str) {
        let displays = x.kind == RenderKind::Display;
        let kind = if displays { Edge::Display } else { Edge::Debug };
        for part in &x.impls {
            self.symbol(part.func, from, kind);
        }
        if !displays {
            return;
        }
        let held = if x.erased {
            Held::any()
        } else {
            self.held(func, &[x.src], true)
        };
        for sym in held.of(&self.linked.displays) {
            self.symbol(sym, from, Edge::Display);
        }
    }

    fn call(&mut self, call: &Call, from: &str) {
        let Some(callee) = call.callee else { return };
        match call.form {
            CalleeForm::Direct if !call.crosses => self.symbol(callee, from, Edge::Call),
            CalleeForm::Dispatched => {
                let table = self.linked.dispatch.get(&callee);
                let bodies: Vec<_> = table.into_iter().flatten().map(|x| *x.1).collect();
                for sym in bodies {
                    self.symbol(sym, from, Edge::Dispatch);
                }
            }
            _ => {}
        }
    }

    /// Whether the walk reached `func`.
    pub fn reached(&self, func: FuncId) -> bool {
        self.kinds.contains_key(&func)
    }

    /// Each function that the walk reached, those of std among them, by
    /// position.
    pub fn functions(&self) -> &[FuncId] {
        &self.order
    }

    /// The host functions that what the walk reached can call, by name.
    pub fn host_functions(&self) -> BTreeSet<&str> {
        let instrs = self.order.iter().flat_map(|&x| self.linked.instrs(x));
        let called = instrs.filter_map(crosses).filter_map(|x| x.callee);
        called.map(|x| self.linked.symbol(x)).collect()
    }

    /// Each declaration that the walk came to and the image has no function for,
    /// with the way there as a message says it: `main` → `run` → `evaluate`.
    /// There is none to one that a root calls, whose name the message has.
    pub fn lacks(&self) -> impl Iterator<Item = (SymbolId, Option<String>)> + '_ {
        self.missing.iter().map(|((name, sym), of)| {
            let up = of.by.map(|x| self.up(x)).unwrap_or_default();
            let way = || {
                let names = up.iter().map(|&x| self.linked.name(x));
                let steps = names.chain([&**name]).map(|x| format!("`{x}`"));
                steps.collect::<Vec<_>>().join(" → ")
            };
            (*sym, (up.len() > 1).then(way))
        })
    }

    /// Whether the late roots alone reach `func`.
    pub fn from_late(&self, func: FuncId) -> bool {
        !self.late.is_empty() && self.late.contains(&self.up(func)[0])
    }

    /// The functions from a root to `func`.
    fn up(&self, func: FuncId) -> Vec<FuncId> {
        let mut out = vec![func];
        while let Some(&parent) = self.parents.get(&out[out.len() - 1]) {
            out.push(parent);
        }
        out.reverse();
        out
    }

    pub fn chain(&self, func: FuncId) -> Vec<Step> {
        let step = |x: FuncId| self.step(x, self.kinds[&x]);
        self.up(func).into_iter().map(step).collect()
    }

    pub(crate) fn step(&self, func: FuncId, edge: Edge) -> Step {
        let sym = self.linked.image[func].sym;
        let imp = sym.and_then(|x| self.linked.image[x].imp.as_ref());
        Step {
            func: self.linked.name(func).to_string(),
            edge,
            imp: imp.map(|x| {
                let text = |x| self.linked.str(x).to_string();
                (text(x.ty), text(x.func))
            }),
        }
    }

    /// Where the walk started, by position, with how.
    pub(crate) fn starts(&self) -> impl Iterator<Item = (FuncId, Edge)> + '_ {
        let all = self.order.iter().copied();
        all.filter(|x| !self.parents.contains_key(x))
            .map(|x| (x, self.kinds[&x]))
    }

    /// The edge that first reached `func`, and the function it is from.
    pub fn arrival(&self, func: FuncId) -> Option<(Edge, Option<FuncId>)> {
        let kind = self.kinds.get(&func)?;
        Some((*kind, self.parents.get(&func).copied()))
    }
}

impl<'i> Linked<'i> {
    /// The type that `instr` makes a value of.
    pub fn makes(&self, instr: &Instr) -> Option<&str> {
        match instr {
            Instr::Make(x) => x.typ.map(|x| base(self.symbol(x))),
            _ => None,
        }
    }

    /// What the machine runs for each type, by the type's name.
    fn bodies(&self) -> HashMap<String, Vec<SymbolId>> {
        let mut methods: Vec<_> = self.dispatch.iter().collect();
        methods.sort_by_key(|x| (self.symbol(*x.0), *x.0));
        let tables = [
            &self.displays,
            &self.row_debugs,
            &self.equates,
            &self.hashes,
        ];
        let mut out: HashMap<String, Vec<SymbolId>> = HashMap::new();
        for table in methods.into_iter().map(|x| x.1).chain(tables) {
            for (name, &sym) in table {
                out.entry(base(name).to_string()).or_default().push(sym);
            }
        }
        out
    }
}

/// What `temp` holds.
pub(crate) fn holds(func: &Func, temp: Temp) -> Option<ValTypeId> {
    func.types.get(temp.0 as usize).copied().flatten()
}

/// What `instr` may hash or compare with the program's own functions.
fn keyed(instr: &Instr) -> Vec<Temp> {
    match instr {
        Instr::Compare(x) if !x.rank => match x.shape {
            ValShape::Container | ValShape::Variant | ValShape::Struct | ValShape::Iface => {
                vec![x.lhs, x.rhs]
            }
            _ => Vec::new(),
        },
        Instr::Make(x) if matches!(x.kind, MakeKind::Map | MakeKind::Set) => {
            let ops = x.ops.iter().copied().chain([x.tail]);
            ops.filter(|&x| x != Temp::NONE).collect()
        }
        Instr::Iter(x) => match x.op {
            IterOp::GroupBy | IterOp::ToSet | IterOp::ToMap | IterOp::ChunkBy => x.args.to_vec(),
            _ => Vec::new(),
        },
        Instr::Call(x) if x.crosses => x.args.to_vec(),
        _ => Vec::new(),
    }
}

/// The values that a failed test shows of `instr`.
fn reported(instr: &Instr) -> Vec<Temp> {
    let out = match instr {
        Instr::Assert(x) => {
            let binding = x.binding.iter();
            let stages = binding.flat_map(|x| x.stages.iter().map(|x| x.val).chain([x.val]));
            [x.subj, x.answer].into_iter().chain(stages).collect()
        }
        Instr::Record(x) => vec![x.val],
        Instr::Subtests(x) => vec![x.rows, x.row, x.name],
        _ => Vec::new(),
    };
    out.into_iter().filter(|&x| x != Temp::NONE).collect()
}

/// The first function, by name, that `func` leads to and that `image` has no
/// body for.
pub fn lacks(image: &Image, func: FuncId) -> Option<String> {
    let roots = Roots {
        funcs: &[func],
        kind: Edge::Root,
        boots: &[],
        late: &[],
    };
    let missing = Walk::new(image, roots).missing;
    missing.into_keys().next().map(|x| x.0)
}

/// The same for each of `funcs`, with its symbol, where a caller from another
/// package may run the implementations for the values that `func` makes too.
pub fn lacks_outside(image: &Image, funcs: &[FuncId]) -> Vec<Option<(String, SymbolId)>> {
    let linked = Rc::new(Linked::new(image));
    let of = |func: &FuncId| {
        let roots = Roots {
            funcs: &[],
            kind: Edge::Root,
            boots: &[],
            late: std::slice::from_ref(func),
        };
        Walk::of(linked.clone(), roots).missing.into_keys().next()
    };
    funcs.iter().map(of).collect()
}
