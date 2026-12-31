//! From a checked body to a function's blocks.

mod call;
mod convert;
pub mod exits;
mod flow;
mod item;
mod iter;
mod loops;
mod pattern;
mod record;
mod routes;
mod tests;
mod value;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nomi_image::*;

use crate::body::{Body, Lambda, LocalId, Seen};
use crate::input::{gap, Checker, FileId, Point, Result, Str, Tables, Ty, Type, TypeId};
use crate::pool::Pool;
use crate::valtype::shown_type;

pub use item::Item;
use item::Site;
pub use iter::known as is_iter_operation;

pub use crate::input::Instance;

/// The most types that a type of an instance is made of ([`Tables::size`]):
/// itself, and 256 in its arguments.
const MOST_TYPES: u32 = 257;

/// A value an expression left in a temporary.
#[derive(Clone, Copy, Debug)]
pub struct Val {
    pub t: Temp,
    pub ty: Ty,
}

struct BlockBuilder {
    pos: Pos,
    label: Cow<'static, str>,
    instrs: Vec<Instr>,
    term: Option<Term>,
    marks: Vec<StmtMark>,
}

/// Where a name's value is.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// A parameter of a declared function, which each use reads again.
    Param(SymbolId, Ty),
    Temp(Temp, Ty),
}

/// The deferred calls and the saved app fields of a block being lowered.
#[derive(Clone, Default)]
struct Scope {
    defers: Vec<i64>,
    /// A block that is not a function's own gives back the app fields it
    /// changed.
    root: bool,
    saved: Option<Temp>,
}

/// How a callback tells the iteration that called it to go on or to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Signal {
    None,
    /// It answers a value, or none.
    Plain,
    /// A `reduce`'s, whose accumulator this is.
    Reduce(Temp),
}

/// The function being built.
struct Frame {
    pos: Pos,
    label: &'static str,
    blocks: Vec<BlockBuilder>,
    /// The block instructions go to.
    at: BlockId,
    params: Vec<Param>,
    /// What each temporary holds, by its number.
    types: Vec<Option<ValTypeId>>,
    vars: Vec<Var>,
    pipes: Vec<Pipe>,
    /// The values of the pipes being lowered, for a debugger.
    stages: Vec<PipeStage>,
    places: HashMap<LocalId, Place>,
    /// Where the value of the region being lowered goes.
    result: Temp,
    returns: Ty,
    /// The machine runs what the body itself defers: a lambda's as it is
    /// left, and that of `boot` at the program's end.
    unrun: bool,
    /// The functions a closure holds by name.
    outer: Vec<(Str, Val)>,
    /// The parent's temporaries a closure is made with.
    captures: Vec<Temp>,
    inside: Point,
    defers: i64,
    scopes: Vec<Scope>,
    /// The blocks whose value the function returns, or a loop's callback.
    returned: HashSet<*const crate::body::Block>,
    signal: Signal,
    /// The loop whose callback is being lowered.
    loops: Option<loops::Loop>,
    /// The block a pattern that must match goes to when it does not.
    unmatched: Option<BlockId>,
    /// The names an `or` pattern binds, while an alternative is lowered.
    joins: Option<Vec<(LocalId, Temp, Ty)>>,
    /// Where a region that a statement drops puts its slot, by the block it
    /// starts in.
    prefix: HashMap<BlockId, usize>,
    /// What `old` reads, in the innermost update last.
    old: Vec<value::Old>,
    /// It is a test's, whose `if`s and `case`s are statements.
    test: bool,
    watch: tests::Watch,
    /// The call about to be lowered records its arguments before it is made.
    early: bool,
    /// A `subtests` row, whose names are seen in its own body alone.
    within: Option<Point>,
    spine: tests::Spine,
    /// What the stages of the pipe a name is bound to answered.
    staged: HashMap<LocalId, Vec<(Str, Temp)>>,
    /// The functions that make what a call of a lambda leaves out, by the
    /// temporary that holds the lambda.
    supplied: HashMap<Temp, Vec<Option<Val>>>,
    shows: Vec<(Temp, Ty)>,
    /// The parts of a tuple that is matched and never made, by the temporary
    /// that would hold it.
    apart: HashMap<Temp, Vec<Val>>,
    /// The value of the `in` that is being lowered.
    looked: Option<Val>,
    /// Where the setup being lowered answers.
    answer: Option<tests::Answer>,
}

/// A function being written that makes a value of the first type one of the
/// second, how deep it is, and the parameter it finds itself in.
type Rebuild = ((Ty, Ty), usize, Temp);

pub struct Builder<'c> {
    pub(crate) checker: &'c dyn Checker,
    pub(crate) tables: &'c Tables,
    pub pool: Pool,
    pub(crate) vals: HashMap<Ty, ValTypeId>,
    /// The functions the ones lowered so far call, each once.
    reached: Vec<Item>,
    known: HashMap<Item, SymbolId>,
    /// The symbols of those with a linkage name.
    linked: HashSet<SymbolId>,
    /// Declared types met whose functions are still to reach.
    pub(crate) instances: Vec<Ty>,
    /// Each type of which a value stands where one of an interface does, and
    /// that interface: all of them in the order met, the ones still to follow,
    /// and the file that was first seen in.
    held: Vec<(Ty, Ty)>,
    holds: Vec<(Ty, Ty)>,
    held_in: HashMap<(Ty, Ty), FileId>,
    /// The functions of interfaces that calls ask for by the type of a value,
    /// each at its types, and the defaults, by the parameter.
    asked: Vec<(TypeId, Instance, Option<usize>)>,
    /// What shows a value that holds others as interfaces, by the temporary
    /// it writes and the value's type: those of the function that was just
    /// closed, and all of them. Each names an impl for every type held so.
    shows: Vec<(Temp, Ty)>,
    shown: Vec<(FuncId, Temp, Ty)>,
    /// How many of `shown` and of `held` the impls reached so far are for.
    met: (usize, usize),
    sites: HashMap<Item, Site>,
    /// The module of the program that first asked for each function, and the
    /// one of what is being lowered: a function of std's is made for it.
    askers: HashMap<Item, Str>,
    asker: Str,
    /// A test is being lowered.
    testing: bool,
    /// What is lowered is for the effect walk alone: a value of an interface
    /// stands for one of a type parameter, and a call that no value chooses
    /// the function of is one of whatever implements it ([`call::By::Bound`]).
    pub(crate) open: bool,
    /// What the effect walk starts at: a function that no call instantiates,
    /// which goes by its receiver as declared.
    pub(crate) walked: std::collections::HashSet<Item>,
    /// What the function being built stands for.
    args: Vec<(Str, Ty)>,
    body: Option<Rc<Body>>,
    /// Where in the function being built what cannot be lowered is, and what
    /// a message calls it, when that is less than the whole.
    refused: Option<(Point, String)>,
    /// The generic functions of the body, and those being made, at their
    /// types.
    generics: HashMap<LocalId, Rc<Lambda>>,
    /// The calls of `body` after which nothing is left to do, and the one
    /// whose answer the statement being lowered drops.
    last: HashSet<*const crate::body::Call>,
    unread: Option<*const crate::body::Call>,
    instancing: Vec<(LocalId, Vec<(Str, Ty)>)>,
    pub(crate) file: FileId,
    /// The functions being built, the one a lambda is in before it.
    frames: Vec<Frame>,
    rebuilding: Vec<Rebuild>,
}

impl<'c> Builder<'c> {
    pub fn new(checker: &'c dyn Checker) -> Self {
        Builder {
            checker,
            tables: checker.tables(),
            pool: Pool::default(),
            vals: HashMap::new(),
            reached: Vec::new(),
            known: HashMap::new(),
            linked: HashSet::new(),
            instances: Vec::new(),
            held: Vec::new(),
            holds: Vec::new(),
            held_in: HashMap::new(),
            asked: Vec::new(),
            shows: Vec::new(),
            shown: Vec::new(),
            met: (0, 0),
            sites: HashMap::new(),
            askers: HashMap::new(),
            asker: "".into(),
            testing: false,
            open: false,
            walked: Default::default(),
            args: Vec::new(),
            body: None,
            refused: None,
            generics: HashMap::new(),
            last: HashSet::new(),
            unread: None,
            instancing: Vec::new(),
            file: FileId(0),
            frames: Vec::new(),
            rebuilding: Vec::new(),
        }
    }

    /// `ty` here: with this instance's types in it, and no subtype.
    fn plain(&self, ty: Ty) -> Ty {
        self.tables.plain(self.tables.substitute(ty, &self.args))
    }

    /// Refuses to go on at a type of too many types: an impl's body that calls
    /// another's with a larger type than its own, which calls it back with a
    /// larger one still, would ask for functions without end.
    fn bounded(&self, ty: Ty) -> Result<()> {
        match self.tables.size(self.plain(ty)) <= MOST_TYPES {
            true => Ok(()),
            false => gap(format!(
                "a type made of more than {MOST_TYPES} types; the chain does not terminate"
            )),
        }
    }

    fn is(&self, ty: Ty, kind: &Type) -> bool {
        &*self.tables.kind(ty) == kind
    }

    fn unit(&self) -> Ty {
        self.tables.ty(Type::Unit)
    }

    fn bool(&self) -> Ty {
        self.tables.ty(Type::Bool)
    }

    fn string(&self) -> Ty {
        self.tables.ty(Type::String)
    }

    // --- positions ---------------------------------------------------------

    fn span(&mut self, start: Point, end: Point) -> Pos {
        if start.line == 0 && !start.made {
            return Pos::default();
        }
        let file = self.tables.file(self.file);
        Pos {
            file: self.pool.str(&file.name),
            line: start.line.max(1),
            col: start.col,
            end_line: end.line.max(1),
            end_col: end.col,
            synth: start.made,
            stdlib: file.std,
        }
    }

    fn pos(&mut self, at: Point) -> Pos {
        self.span(at, at)
    }

    // --- blocks and instructions -------------------------------------------

    fn frame(&mut self) -> &mut Frame {
        let last = self.frames.len() - 1;
        &mut self.frames[last]
    }

    fn frame_ref(&self) -> &Frame {
        &self.frames[self.frames.len() - 1]
    }

    fn block(&mut self, at: Point, label: impl Into<Cow<'static, str>>) -> BlockId {
        let label = label.into();
        let pos = self.pos(at);
        let f = self.frame();
        f.blocks.push(BlockBuilder {
            pos,
            label,
            instrs: Vec::new(),
            term: None,
            marks: Vec::new(),
        });
        BlockId(f.blocks.len() as u32 - 1)
    }

    fn here(&mut self) -> &mut BlockBuilder {
        let f = self.frame();
        let at = f.at.0 as usize;
        &mut f.blocks[at]
    }

    /// Goes on in `block`, and answers the one it leaves.
    fn enter(&mut self, block: BlockId) -> BlockId {
        std::mem::replace(&mut self.frame().at, block)
    }

    fn term(&mut self, term: Term) {
        self.here().term = Some(term);
    }

    fn jump(&mut self, at: Point, target: BlockId) {
        let pos = self.pos(at);
        self.term(Term::Jump(Jump { pos, target }));
    }

    /// A block that goes to itself: nothing gets past what it follows.
    fn stuck(&mut self, at: Point) {
        let here = self.frame().at;
        self.jump(at, here);
    }

    fn branch(&mut self, at: Point, cond: Temp, if_true: BlockId, if_false: BlockId) {
        let pos = self.pos(at);
        self.term(Term::Branch(Branch {
            pos,
            cond,
            if_true,
            if_false,
        }));
    }

    fn give_back(&mut self, at: Point, val: Option<Temp>, ctl: Ctl) {
        let pos = self.pos(at);
        self.term(Term::Return(Return {
            pos,
            val: val.unwrap_or(Temp::NONE),
            has_val: val.is_some(),
            ctl,
        }));
    }

    fn emit(&mut self, instr: Instr) {
        self.here().instrs.push(instr);
    }

    fn temp(&mut self, ty: Ty) -> Temp {
        let val = self.val(ty);
        let f = self.frame();
        f.types.push(Some(val));
        Temp(f.types.len() as u32 - 1)
    }

    fn copy_to(&mut self, at: Point, dst: Temp, src: Temp) {
        let pos = self.pos(at);
        self.emit(Instr::Copy(Copy { pos, dst, src }));
    }

    fn slot(&mut self, at: Point, ty: Ty) -> Temp {
        let slot = self.temp(ty);
        let ty = self.slot_type(ty);
        let pos = self.pos(at);
        self.emit(Instr::Slot(Slot { pos, slot, ty }));
        slot
    }

    fn mark(&mut self, at: Option<Point>, kind: StmtKind) {
        let made = self.body.as_ref().is_some_and(|b| b.made);
        let Some(at) = at.filter(|p| !made && !p.made && p.line > 0 && p.col > 0) else {
            return;
        };
        let pos = self.pos(at);
        let here = self.here();
        let index = here.instrs.len() as u32;
        let again = here.marks.iter().rev().take_while(|m| m.index == index);
        if here.term.is_none() && !again.into_iter().any(|m| m.pos.line == pos.line) {
            here.marks.push(StmtMark { index, pos, kind });
        }
    }

    /// Whether the first block reaches `block`.
    fn reachable(&self, block: BlockId) -> bool {
        let f = self.frame_ref();
        let mut seen = vec![false; f.blocks.len()];
        let mut work = vec![BlockId(0)];
        while let Some(id) = work.pop() {
            if std::mem::replace(&mut seen[id.0 as usize], true) {
                continue;
            }
            match &f.blocks[id.0 as usize].term {
                Some(Term::Jump(j)) => work.push(j.target),
                Some(Term::Branch(b)) => work.extend([b.if_true, b.if_false]),
                _ => {}
            }
        }
        seen[block.0 as usize]
    }

    // --- frames ------------------------------------------------------------

    fn open(&mut self, at: Point, label: &'static str, returns: Ty) {
        let pos = self.pos(at);
        self.frames.push(Frame {
            pos,
            label,
            blocks: Vec::new(),
            at: BlockId(0),
            params: Vec::new(),
            types: vec![None],
            vars: Vec::new(),
            pipes: Vec::new(),
            stages: Vec::new(),
            places: HashMap::new(),
            result: Temp::NONE,
            returns,
            unrun: false,
            outer: Vec::new(),
            captures: Vec::new(),
            inside: at,
            defers: 0,
            scopes: Vec::new(),
            returned: HashSet::new(),
            signal: Signal::None,
            loops: None,
            unmatched: None,
            joins: None,
            prefix: HashMap::new(),
            old: Vec::new(),
            test: false,
            watch: tests::Watch::default(),
            early: false,
            within: None,
            spine: tests::Spine::default(),
            staged: HashMap::new(),
            supplied: HashMap::new(),
            shows: Vec::new(),
            apart: HashMap::new(),
            looked: None,
            answer: None,
        });
        self.block(at, "entry");
    }

    /// Adds the function that was just closed to the image.
    fn built(&mut self, func: Func) -> FuncId {
        let id = self.pool.func(func);
        let shows = self.shows.drain(..).map(|(t, ty)| (id, t, ty));
        self.shown.extend(shows);
        id
    }

    fn close(&mut self) -> Func {
        let f = self.frames.remove(self.frames.len() - 1);
        self.shows = f.shows;
        let list = |vars: Vec<Var>| match vars.is_empty() {
            true => List::NIL,
            false => List::from(vars),
        };
        let mut blocks = Vec::with_capacity(f.blocks.len());
        for b in f.blocks {
            blocks.push(Block {
                pos: b.pos,
                label: self.pool.str(&b.label),
                fault: None,
                instrs: List::from(b.instrs),
                term: b.term,
                stmts: List::from(b.marks),
            });
        }
        let label = self.pool.str(f.label);
        let temps = f.types.len();
        Func {
            pos: f.pos,
            label,
            name: label,
            sym: None,
            next: Temp(f.types.len() as u32 - 1),
            params: List::from(f.params),
            types: List::from(f.types),
            defs: defs(&blocks, temps),
            blocks: List::from(blocks),
            vars: list(f.vars),
            pipes: match f.pipes.is_empty() {
                true => List::NIL,
                false => List::from(f.pipes),
            },
        }
    }

    fn param(&mut self, name: &str, ty: Ty) -> (SymbolId, Temp) {
        let sym = self.pool.local(name);
        let temp = self.temp(ty);
        let shape = self.shape(ty);
        self.frame().params.push(Param { sym, temp, shape });
        (sym, temp)
    }

    // --- what a debugger shows ---------------------------------------------

    /// Shows `t` as `name` from `at` to the end of the part of the text it is
    /// in. `decl` is where the name is bound.
    fn show(&mut self, name: &str, t: Temp, ty: Ty, at: Point, decl: Pos) {
        let hidden =
            name.is_empty() || discarded(name) || name.starts_with('$') || name.starts_with("__");
        if hidden || at.made || at.line < 1 || at.col < 1 {
            return;
        }
        let end = self.scope_end(at);
        let scope = self.span(at, end);
        let ty = shown_type(
            self.tables,
            ty,
            &self.tables.file(self.file).module,
            &self.asker,
        );
        let var = Var {
            name: self.pool.str(name),
            temp: t,
            ty: self.pool.str(&ty),
            scope,
            decl,
        };
        self.frame().vars.push(var);
    }

    fn scope_end(&self, at: Point) -> Point {
        let within = self.frame_ref().within.unwrap_or_default();
        let holds = |s: &Seen| {
            let s = &s.span;
            s.start >= within
                && (s.start.line, s.start.col) <= (at.line, at.col)
                && (at.line, at.col) <= (s.end.line, s.end.col)
        };
        let body = self.body.iter().flat_map(|b| &b.scopes);
        let best = body.filter(|s| holds(s)).max_by_key(|s| s.span.start);
        let inside = self.frames.len() > 1;
        match best.filter(|s| inside || !s.alone) {
            Some(s) if s.name.is_none_or(|name| name == at) => s.span.end.max(at),
            _ => Point {
                line: i32::MAX,
                col: 0,
                made: false,
            },
        }
    }

    fn name_pos(&mut self, name: &str, at: Point) -> Pos {
        if at.made || at.line < 1 {
            return Pos::default();
        }
        self.span(
            at,
            Point {
                col: at.col + name.len() as i32,
                ..at
            },
        )
    }

    /// Binds a name to `v`: at `at`, for the name written at the local's own
    /// place.
    fn bind(&mut self, at: Point, id: LocalId, v: Val) -> Result<()> {
        let Some(local) = self
            .body
            .as_ref()
            .and_then(|b| b.locals.get(id.0 as usize).cloned())
        else {
            return gap("a name the body does not list");
        };
        if let Some(joins) = &mut self.frame().joins {
            let found = joins
                .iter()
                .find(|(name, ..)| *name == id)
                .map(|&(_, t, _)| t);
            let t = match found {
                Some(t) => t,
                None => {
                    let t = self.temp(v.ty);
                    if let Some(joins) = &mut self.frame().joins {
                        joins.push((id, t, v.ty));
                    }
                    t
                }
            };
            self.copy_to(at, t, v.t);
            return Ok(());
        }
        let dst = self.bound(at, &local.name, v).t;
        if let Some(all) = self.frame_ref().supplied.get(&v.t).cloned() {
            self.frame().supplied.insert(dst, all);
        }
        self.frame().places.insert(id, Place::Temp(dst, v.ty));
        let decl = self.name_pos(&local.name, local.pos);
        self.show(&local.name, dst, v.ty, at, decl);
        Ok(())
    }
}

/// Whether a name says its value is not used.
pub fn discarded(name: &str) -> bool {
    name.starts_with('_')
}

/// The first instruction that writes each temporary.
fn defs(blocks: &[Block], temps: usize) -> List<Option<InstrId>> {
    let mut out = vec![None; temps];
    let instrs = blocks.iter().flat_map(|b| b.instrs.iter());
    for (id, instr) in instrs.enumerate() {
        if let Some(def) = written(instr).and_then(|t| out.get_mut(t.0 as usize)) {
            def.get_or_insert(InstrId(id as u32));
        }
    }
    List::from(out)
}

fn written(instr: &Instr) -> Option<Temp> {
    let t = match instr {
        Instr::Arith(i) => i.dst,
        Instr::Call(i) => i.dst,
        Instr::Concat(i) => i.dst,
        Instr::FuncValue(i) => i.dst,
        Instr::Assert(i) => i.dst,
        Instr::Iter(i) => i.dst,
        Instr::Compare(i) => i.dst,
        Instr::Const(i) => i.dst,
        Instr::Bind(i) => i.dst,
        Instr::Match(i) => i.dst,
        Instr::Not(i) => i.dst,
        Instr::Proj(i) => i.dst,
        Instr::Make(i) => i.dst,
        Instr::Slot(i) => i.slot,
        Instr::Ref(i) => i.dst,
        Instr::Copy(i) => i.dst,
        Instr::Render(i) => i.dst,
        Instr::Todo(i) => i.dst,
        Instr::CtlRead(i) => i.dst,
        Instr::Unreachable(i) => i.dst,
        Instr::Defer(_)
        | Instr::RunDefer(_)
        | Instr::Record(_)
        | Instr::NoMatch(_)
        | Instr::Store(_)
        | Instr::Try(_)
        | Instr::Subtests(_) => return None,
    };
    (t != Temp::NONE).then_some(t)
}
