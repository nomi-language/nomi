//! A program under a debugger: where it stops, and what it looks like there.
//!
//! [`Debugger::new`] prepares a program. Its functions are then linked with a
//! step before each statement the compiler marked, and without what would
//! leave a name out: each temporary has a cell of its own, and every tuple is
//! made (`fold.rs`). A step still takes a value out of its cell at the last
//! read (`live.rs`), and a step before that one keeps the value for the
//! debugger. Something else then holds the value, so a collection that the
//! program changes is copied. That costs little but for a large Map, which is
//! copied whole. One of more than [`KEPT`] entries is not kept. It is changed
//! in place, as without a debugger, and its name then reads as given away. A
//! program that is not debugged has none of these steps, and the machine asks
//! nothing for it.
//!
//! At a statement the machine asks whether the debugger watches it, which two
//! loads answer. Only then does it ask whether to stop. A run that stops goes
//! back to the head of the queue with what it does next, and the pump that
//! ran it ends. All of the program is then data that nobody works on, and a
//! [`DebugSession`] reads the stacks out of it (`debug/frames.rs`).
//!
//! A fault, a failed assertion and an `Err` that `main` returns stop where
//! they arise, before anything unwinds. The run goes on by failing.
//!
//! To go back, the program runs again from its start up to an earlier
//! statement, with the answers that the world gave it (`debug/travel.rs`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use nomi_image::{BlockId, Func, FuncId, Instr, StmtKind, Temp};
use nomi_report::{format_assertion_failure, AssertionFailure};
use nomi_rt::{Fault, Record, Shared, Value, RESULT};

use crate::evaluate::Standing;
use crate::failure;
use crate::frame::{Ready, Seen, Stack};
use crate::link::{is_scalar, Code, Link, Operand, Seen as Read, Step};
use crate::machine::placed;
use crate::parts::whole_payload;
use crate::program::Program;
use crate::render::row_text;
use crate::scope::Runs;
use crate::task::{Due, Run, Who};
use crate::world::{locked, World};

mod frames;
mod inspect;
mod marks;
mod pipes;
mod restart;
mod session;
mod targets;
#[cfg(test)]
mod tests;
mod travel;
mod wire;

pub(crate) use frames::{shown, Doing, Shown};
pub use frames::{FrameId, Position, StackFrame, Typed, Variable};
pub use inspect::{Child, Inspected};
pub(crate) use marks::{base, shown_name, Mark, Marks};
pub(crate) use pipes::Tap;
pub use session::{read_path, Captured, DebugSession, DebugThread, Debugged, Debuggee, Resume};
pub use targets::{StepTarget, TargetId};
pub(crate) use travel::recorded;
pub use wire::{debug_over, Wires};

use frames::{variables, visible, Defined, Point};
use pipes::Taps;
use targets::Entering;
use travel::{Passes, Travel};

/// Why a program stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Breakpoint,
    Step,
    Pause,
    /// The program fails here, as `todo` or an overflow has it do.
    Fault,
    /// An `assert`, a `refute` or a `testing.check` failed.
    Assertion,
    /// `main` is returning an `Err`.
    MainError,
    /// The code that waits for a task is given the task's fault, which
    /// stopped the task before.
    TaskFailure,
    /// A call starts again, as [`DebugSession::restart`] has it do.
    Restart,
    /// Going back came to the program's first statement.
    Start,
    /// Going back went wrong: the program did not do again what it did.
    Diverged,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Reason::Breakpoint => "breakpoint",
            Reason::Step => "step",
            Reason::Pause => "pause",
            Reason::Fault => "trap",
            Reason::Assertion => "assertion",
            Reason::MainError => "error",
            Reason::TaskFailure => "task failure",
            Reason::Restart => "restart",
            Reason::Start => "start",
            Reason::Diverged => "replay diverged",
        })
    }
}

/// One stop of a program.
#[derive(Clone, Debug)]
pub struct Stop {
    pub reason: Reason,
    pub thread: u32,
    pub pos: Position,
    /// What the fault, the report or the `Err` says, or what a breakpoint
    /// had to say as it stopped.
    pub text: String,
    /// The report of a failed assertion.
    pub assertion: Option<Box<AssertionFailure>>,
    /// Whether a breakpoint of the line stopped it, and which of the
    /// functions' did, by their places in the list that was given.
    pub at_line: bool,
    pub functions: Vec<usize>,
}

/// Which failures stop the program.
#[derive(Clone, Copy, Debug)]
pub struct Exceptions {
    pub faults: bool,
    pub assertions: bool,
    pub main_errors: bool,
    pub task_failures: bool,
}

impl Default for Exceptions {
    fn default() -> Exceptions {
        Exceptions {
            faults: true,
            assertions: true,
            main_errors: true,
            task_failures: false,
        }
    }
}

/// What a breakpoint decides when the program comes to it.
#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub stops: bool,
    /// Goes with the stop.
    pub text: String,
}

/// What a breakpoint decides from.
#[derive(Clone, Copy, Debug)]
pub struct Arrival<'a> {
    pub pos: &'a Position,
    /// The names that can be read there.
    pub names: &'a [Variable],
    /// What an [`Evaluator`](crate::Evaluator) calls a function with there.
    pub standing: &'a Standing,
    /// Which run of the program this is. Going back runs it again, and a
    /// count of arrivals starts again with it.
    pub run: u64,
    /// The program came here before, in a run before this one, so there is
    /// nothing new to log.
    pub replays: bool,
}

/// Decides whether a breakpoint stops: a condition, a count, or a line to
/// log. It must not call the debugger.
pub type Decides = Shared<dyn Fn(&Arrival<'_>) -> Hit + Send + Sync>;

/// A breakpoint of a line.
#[derive(Clone)]
pub struct Breakpoint {
    pub line: i32,
    /// Without one it always stops.
    pub decides: Option<Decides>,
}

impl From<i32> for Breakpoint {
    fn from(line: i32) -> Breakpoint {
        let decides = None;
        Breakpoint { line, decides }
    }
}

/// A breakpoint of a function, which stops at the first statement of each
/// call. The name is as source code or a stack spells it: `Account.deposit`,
/// `Option.map<Int>` for one instance, `bank.transact` with its file's name,
/// `Display.to_string` for every impl.
#[derive(Clone)]
pub struct FunctionBreakpoint {
    pub name: String,
    pub decides: Option<Decides>,
}

impl From<&str> for FunctionBreakpoint {
    fn from(name: &str) -> FunctionBreakpoint {
        FunctionBreakpoint {
            name: name.to_owned(),
            decides: None,
        }
    }
}

/// What the name of a function breakpoint is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The functions it stops in, as a stack names them.
    pub functions: Vec<String>,
    /// The first statement of the first.
    pub pos: Option<Position>,
    /// When there is none, the names that are close to it.
    pub similar: Vec<String>,
}

/// What a client sets of a program that is debugged. A copy is another handle
/// of the same, so one thread can pause what another one runs.
#[derive(Clone)]
pub struct Debugger(Shared<Debug>);

pub(crate) struct Debug {
    pub(crate) program: Shared<Program>,
    /// Whether every statement is watched.
    all: AtomicBool,
    /// Whether each statement is, by its number.
    watched: Vec<AtomicBool>,
    state: Mutex<State>,
    defined: Mutex<HashMap<FuncId, Shared<Defined>>>,
    taps: Mutex<Taps>,
    travel: Travel,
    /// What tells the one who pumps that a task can go on again.
    wakes: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

#[derive(Default)]
struct State {
    /// The breakpoints of each file, as they were asked for.
    lines: BTreeMap<String, Vec<Breakpoint>>,
    functions: Vec<FunctionBreakpoint>,
    /// Those of lines, by the statement they stop at.
    at: HashMap<u32, Vec<Option<Decides>>>,
    /// Those of functions, each with its place in the list.
    entries: HashMap<FuncId, Vec<(usize, Option<Decides>)>>,
    exceptions: Exceptions,
    /// A step does not end in the standard library.
    skips_library: bool,
    pause: bool,
    step: Option<Stepping>,
    halted: Option<Halted>,
    /// How many times the program went on after a stop.
    resumed: u64,
    /// How many threads were numbered.
    threads: u32,
}

/// A step in progress.
struct Stepping {
    thread: u32,
    ends: Ends,
}

/// Where a step ends.
enum Ends {
    /// At the next statement.
    Anywhere,
    /// At the next one of a call that so many are in progress in at most.
    Within(usize),
    /// Where one of the statement's calls starts.
    Entered(Entering),
    /// Where the call that starts again does.
    Restarted,
}

/// Where the program is stopped.
struct Halted {
    stop: Stop,
    /// `None` in a task that waits.
    point: Option<Point>,
    /// The statement that it is before, by its number.
    before: Option<u32>,
}

/// What a debugger keeps of a line of calls beside its frames. The main line
/// has one for all its calls.
pub(crate) struct Thread {
    pub(crate) id: u32,
    pub(crate) name: String,
    /// The fault that stopped it last, as that last left a call. Every call
    /// it leaves hears of it again.
    fault: Option<Fault>,
    /// It has stopped for what it does next.
    told: bool,
}

/// Puts a step before each statement of a block that starts at one of its
/// instructions, and in `main` one before each return. `home` is the function
/// that has the block, for itself or for a region.
pub(crate) fn marked(
    program: &Program,
    all: &Marks,
    home: FuncId,
    block: BlockId,
    steps: impl Iterator<Item = Step>,
) -> Vec<Step> {
    let holds = &program.image[home];
    let region = holds.region_of(block);
    let func = region.map_or(home, |at| holds.regions[at].func);
    let first = all.first(func);
    let before = holds.blocks_of(region).take_while(|(at, _)| *at < block);
    let before: usize = before.map(|(_, b)| b.stmts.len()).sum();
    let body = &program.image[func];
    let block = &holds.blocks[block.0 as usize];
    let place = |link: Link, at: u32| Step {
        link,
        dst: Temp::NONE,
        at,
    };
    let numbered = block.stmts.iter().enumerate();
    let mut marks = numbered
        .map(|(i, mark)| (mark.index, first + (before + i) as u32))
        .peekable();
    let is_main = body.params.is_empty() && **program.func_name(func) == *"main";
    let mut out = Vec::new();
    for step in steps {
        while let Some((at, number)) = marks.next_if(|(at, _)| *at <= step.at) {
            out.push(place(Link::Mark(number), at));
        }
        if let (Link::Try(t), true) = (&step.link, is_main) {
            out.push(place(Link::Leaves(t.src), step.at));
        }
        out.push(step);
    }
    out.extend(marks.map(|(at, number)| place(Link::Mark(number), at)));
    if let (Some(nomi_image::Term::Return(ret)), true) = (&block.term, is_main) {
        let end = block.instrs.len() as u32;
        out.extend(ret.has_val.then(|| place(Link::Leaves(ret.val), end)));
    }
    out
}

/// How many entries a Map can have for a debugger to keep it after the step
/// that uses it last.
const KEPT: usize = 100;

/// Has each step that takes a value the debugger shows, or a part of one, come
/// after one that keeps the value in a cell of its own. It shows names,
/// parameters and the stages of pipelines, and gives a region that starts again
/// its arguments. `seen` holds the operand that reads each temporary.
pub(crate) fn keep(program: &Program, func: &Func, code: &mut Code, seen: Vec<Temp>) {
    let unkept = seen.into_iter().map(|operand| Read {
        operand,
        kept: None,
    });
    code.seen = unkept.collect();
    // By the cell of each name, parameter and stage: where its value is kept,
    // which a scalar's need not be, since it is not taken.
    let mut kept: HashMap<usize, Option<usize>> = HashMap::new();
    let new_cell = |code: &mut Code| {
        code.cells += 1;
        code.owns.push(code.cells as u32 - 1);
        code.cells - 1
    };
    let named = func.vars.iter().map(|var| var.temp);
    let parts = func.regions.iter().flat_map(|region| region.params.iter());
    let given = func.params.iter().map(|param| param.temp);
    let given = given.chain(parts.copied().filter(|temp| *temp != Temp::NONE));
    let stages = func.pipes.iter().flat_map(|pipe| pipe.stages.iter());
    let stages: Vec<Temp> = stages.map(|stage| stage.temp).collect();
    let mut tapped = HashSet::new();
    let looked_at = named.chain(given).map(|temp| (temp, false));
    for (temp, stage) in looked_at.chain(stages.into_iter().map(|temp| (temp, true))) {
        let at = temp.0 as usize;
        let Some(read) = code.seen.get(at) else {
            continue;
        };
        let Operand::Cell(cell) = Operand::of(read.operand) else {
            continue;
        };
        let ty = func.types.get(at).copied().flatten();
        let own = !is_scalar(program, ty);
        let of = *kept
            .entry(cell)
            .or_insert_with(|| own.then(|| new_cell(code)));
        code.seen[at].kept = of;
        if stage && own {
            tapped.insert(cell);
        }
    }
    // Of the function itself and of each region, those that replace some.
    let blocks = (0..).map(BlockId).zip(&code.blocks);
    let replaces = blocks.filter(|(_, block)| {
        let mut links = block.steps.iter().map(|step| &step.link);
        links.any(|link| matches!(link, Link::Replace(..)))
    });
    let replaces: HashSet<_> = replaces.map(|(at, _)| func.region_of(at)).collect();
    for region in replaces {
        let app = Some(new_cell(code));
        let first = match region.and_then(|at| code.regions.get_mut(at)) {
            Some(region) => {
                region.app = app;
                region.first.0 as usize
            }
            None => {
                code.app = app;
                0
            }
        };
        if let (Some(first), Some(app)) = (code.blocks.get_mut(first), app) {
            let saves = Step {
                link: Link::Save,
                dst: Temp(app as u32),
                at: 0,
            };
            first.steps.insert(0, saves);
        }
    }
    for block in &mut code.blocks {
        let mut steps = Vec::new();
        for mut step in std::mem::take(&mut block.steps) {
            let mut keep = |of: usize| {
                if let Some(&Some(kept)) = kept.get(&of) {
                    steps.push(Step {
                        link: Link::Keep(Temp(of as u32)),
                        dst: Temp(kept as u32),
                        at: step.at,
                    });
                }
            };
            let taken = step.link.takes_part_of().and_then(cell);
            taken.into_iter().for_each(&mut keep);
            step.link.operands(&mut |operand| {
                let Operand::Last(of) = Operand::of(*operand) else {
                    return;
                };
                match kept.get(&of) {
                    Some(None) => *operand = Temp(of as u32),
                    _ => keep(of),
                }
            });
            let made = (step.dst, step.at);
            steps.push(step);
            if made.0 != Temp::NONE && tapped.contains(&(made.0 .0 as usize)) {
                steps.push(Step {
                    link: Link::Tap(made.0),
                    dst: Temp::NONE,
                    at: made.1 + 1,
                });
            }
        }
        block.steps = steps;
    }
}

fn cell(operand: Temp) -> Option<usize> {
    match Operand::of(operand) {
        Operand::Cell(at) | Operand::Last(at) => Some(at),
        Operand::Constant(_) | Operand::Field(_) => None,
    }
}

/// What to keep of a value that the next step takes, and `before` is what was
/// kept of it. `Skip`, which no program has a name for, stands for a value
/// that is too large.
pub(crate) fn kept(before: Option<&Value>, value: Option<&Value>) -> Value {
    match (before, value) {
        // A part of it is gone already.
        (Some(Value::Skip), _) => Value::Skip,
        (_, Some(value)) if !holds_a_large_map(value, 3) => value.clone(),
        (_, Some(_)) => Value::Skip,
        (_, None) => Value::Unit,
    }
}

/// Whether a value is a large Map, or a record that holds one. A Set is a
/// record of a Map.
fn holds_a_large_map(value: &Value, depth: usize) -> bool {
    match value {
        Value::Map(map) => map.len() > KEPT,
        value => {
            let record = value.as_record().filter(|_| depth > 0);
            let mut parts = record.map_or(&[][..], Record::fields).iter();
            parts.any(|part| holds_a_large_map(part, depth - 1))
        }
    }
}

impl Stop {
    fn new(reason: Reason, text: String) -> Stop {
        Stop {
            reason,
            thread: 0,
            pos: Position::default(),
            text,
            assertion: None,
            at_line: false,
            functions: Vec::new(),
        }
    }
}

impl Debugger {
    /// Prepares a program. It runs in a [`DebugSession`], again and again.
    pub fn new(program: Program) -> Debugger {
        let program = Shared::new(program.debugged());
        let marks = program.all_marks().map_or(0, |marks| marks.marks.len());
        Debugger(Shared::new(Debug {
            program,
            all: AtomicBool::new(false),
            watched: (0..marks).map(|_| AtomicBool::new(false)).collect(),
            state: Mutex::default(),
            defined: Mutex::default(),
            taps: Mutex::default(),
            travel: Travel::default(),
            wakes: OnceLock::new(),
        }))
    }

    /// Calls this whenever something outside the program, such as a socket, has
    /// ended a wait of one of its tasks: after [`Pumped::Idle`](crate::Pumped),
    /// another pump then has something to do. Only the first is kept.
    pub fn on_wake(&self, tell: impl Fn() + Send + Sync + 'static) {
        let _ = self.0.wakes.set(Box::new(tell));
    }

    /// Puts these in the place of the breakpoints of a file. Answers for each
    /// the line it stops at: its own, or the next where a statement starts,
    /// or none.
    pub fn set_breakpoints(&self, file: &str, breakpoints: Vec<Breakpoint>) -> Vec<Option<i32>> {
        let program = &*self.0.program;
        let landing = |b: &Breakpoint| program.all_marks()?.landing(program, file, b.line);
        let lines = breakpoints.iter().map(|b| Some(landing(b)?.1)).collect();
        self.0.change(|state| {
            state.lines.insert(file.to_owned(), breakpoints);
        });
        lines
    }

    /// Puts these in the place of the breakpoints of functions, and answers
    /// what each names.
    pub fn set_function_breakpoints(&self, breakpoints: Vec<FunctionBreakpoint>) -> Vec<Named> {
        let program = &*self.0.program;
        let Some(marks) = program.all_marks() else {
            return Vec::new();
        };
        let named = breakpoints.iter().map(|breakpoint| {
            let mut pos = None;
            let mut functions = Vec::new();
            for named in marks.called(&breakpoint.name) {
                let first = marks.get(named.first);
                pos = pos.or(first.map(|mark| Position::of(program, mark.pos)));
                functions.push(named.shown.clone());
            }
            let similar = match functions.is_empty() {
                true => marks.similar(&breakpoint.name),
                false => Vec::new(),
            };
            Named {
                functions,
                pos,
                similar,
            }
        });
        let named = named.collect();
        self.0.change(|state| state.functions = breakpoints);
        named
    }

    /// The names that can be read where a breakpoint of a line stops, each with
    /// its type, and that place. `None` when it stops nowhere. The program need
    /// not have come there. Of a line that several functions have, as the
    /// instances of a generic one do, it is the first's.
    pub fn names_on(&self, file: &str, line: i32) -> Option<(Position, Vec<Typed>)> {
        let marks = self.0.program.all_marks()?;
        let place = marks.landing(&self.0.program, file, line)?;
        let on = marks.marks.iter();
        let on = on.filter(|mark| (mark.pos.file, mark.pos.line) == place);
        Some(self.names_at(on.min_by_key(|mark| mark.pos.col)?))
    }

    /// [`Debugger::names_on`] for a breakpoint of a function.
    pub fn names_in(&self, function: &str) -> Option<(Position, Vec<Typed>)> {
        let marks = self.0.program.all_marks()?;
        let first = marks.called(function).next()?.first;
        Some(self.names_at(marks.get(first)?))
    }

    fn names_at(&self, mark: &Mark) -> (Position, Vec<Typed>) {
        let program = &self.0.program;
        let seen = visible(&program.image[mark.func], mark.pos, |_| true);
        let text = |x| program.str(x).to_string();
        let names = seen.into_iter().map(|var| Typed {
            name: text(var.name),
            ty: text(var.ty),
        });
        (Position::of(program, mark.pos), names.collect())
    }

    pub fn set_exceptions(&self, exceptions: Exceptions) {
        self.0.change(|state| state.exceptions = exceptions);
    }

    /// Has a step pass through the standard library, or not. A breakpoint or
    /// a failure there stops all the same.
    pub fn skip_library(&self, skips: bool) {
        self.0.change(|state| state.skips_library = skips);
    }

    /// Stops the program at the next statement it comes to, or in what it
    /// waits for. A program that is stopped takes no notice.
    pub fn pause(&self) {
        self.0.change(|state| state.pause = state.halted.is_none());
    }

    pub(crate) fn program(&self) -> &Shared<Program> {
        &self.0.program
    }
}

impl Debug {
    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// Something outside the program ended a wait.
    pub(crate) fn woken(&self) {
        if let Some(tell) = self.wakes.get() {
            tell();
        }
    }

    /// Changes what stops the program, and then what is watched.
    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        change(&mut state);
        let Some(marks) = self.program.all_marks() else {
            return;
        };
        let state = &mut *state;
        state.at.clear();
        state.entries.clear();
        for (file, breakpoints) in &state.lines {
            for breakpoint in breakpoints {
                let Some(place) = marks.landing(&self.program, file, breakpoint.line) else {
                    continue;
                };
                for (number, mark) in marks.marks.iter().enumerate() {
                    if mark.starts_line && (mark.pos.file, mark.pos.line) == place {
                        let at = state.at.entry(number as u32).or_default();
                        at.push(breakpoint.decides.clone());
                    }
                }
            }
        }
        for (i, breakpoint) in state.functions.iter().enumerate() {
            for named in marks.called(&breakpoint.name) {
                let entries = state.entries.entry(named.func).or_default();
                entries.push((i, breakpoint.decides.clone()));
            }
        }
        for watched in &self.watched {
            watched.store(false, Ordering::Relaxed);
        }
        let entered = state.entries.keys();
        let entered = entered.flat_map(|&func| marks.of_function(func));
        for number in entered.chain(state.at.keys().map(|&n| n as usize)) {
            self.watched[number].store(true, Ordering::Relaxed);
        }
        self.watch(state);
    }

    /// Watches every statement while a pause or a step may end at any.
    fn watch(&self, state: &State) {
        let all = state.pause || state.step.is_some();
        self.all.store(all, Ordering::Relaxed);
    }

    /// Counts a statement that the program has come to. Answers whether it may
    /// stop there.
    #[inline(always)]
    pub(crate) fn comes_to(&self, number: u32) -> bool {
        let watched = self.watched.get(number as usize);
        self.travel.counts()
            || self.all.load(Ordering::Relaxed)
            || watched.is_some_and(|w| w.load(Ordering::Relaxed))
    }

    /// Whether the program only repeats what it did before.
    pub(crate) fn replays(&self) -> bool {
        self.travel.replays()
    }

    pub(crate) fn clock_starts(&self) {
        self.travel.clock_starts();
    }

    /// Whether the run halts where it fails, for `stops` or for what a replay
    /// does there.
    pub(crate) fn failing(&self, stops: impl FnOnce() -> bool) -> bool {
        (!self.travel.is_going() && stops()) || self.travel.restarts_at(true)
    }

    /// Stops the program at a call that a replay does not know.
    fn diverged(&self, text: String, thread: u32, pos: nomi_image::Pos) {
        let mut stop = Stop::new(Reason::Diverged, text);
        stop.pos = Position::of(&self.program, pos);
        self.halt(&mut self.state(), stop, thread, None);
    }

    fn defined(&self, func: FuncId) -> Shared<Defined> {
        let mut defined = locked(&self.defined);
        let new = || Shared::new(Defined::of(&self.program.image[func]));
        defined.entry(func).or_insert_with(new).clone()
    }

    /// Whether the run stops at the statement `number`, which the innermost
    /// call is at. `entered` says that the call has come to none before.
    pub(crate) fn reaches(
        &self,
        number: u32,
        entered: bool,
        thread: u32,
        stack: &Stack,
        world: &World,
    ) -> bool {
        let Some(mark) = self.program.all_marks().and_then(|marks| marks.get(number)) else {
            return false;
        };
        let point = Point {
            pos: mark.pos,
            block: mark.block.0,
            index: mark.index,
        };
        let hits = || self.hits(number, entered, mark, point, (stack, world));
        if self.travel.replays() {
            let asks = self.travel.is_going() && self.travel.asks_breakpoints();
            let hit = asks.then(hits).flatten();
            let skipped = self.state().skips_library && mark.pos.stdlib;
            let within = |depth| stack.is_within(depth);
            let program = &self.program;
            let hit_here = hit.is_some();
            let passes = self
                .travel
                .passes(program, mark, number, skipped, hit_here, within);
            let stop = match passes {
                Passes::No => None,
                Passes::By => return false,
                Passes::Halts => return true,
                Passes::Stops(reason) => {
                    let hit = hit.filter(|_| reason == Reason::Breakpoint);
                    Some(hit.unwrap_or_else(|| Stop::new(reason, String::new())))
                }
                Passes::Diverged(text) => Some(Stop::new(Reason::Diverged, text)),
            };
            if let Some(stop) = stop {
                let mut state = self.state();
                state.pause = false;
                self.halt_before(&mut state, stop, thread, point, number);
                return true;
            }
        }
        let is_paused = self.state().pause;
        // What decides may take its time.
        let hit = (!is_paused).then(hits).flatten();
        let mut state = self.state();
        let stop = if std::mem::take(&mut state.pause) {
            Some(Stop::new(Reason::Pause, String::new()))
        } else {
            hit.or_else(|| state.step_ends(&self.program, mark, entered, thread, stack))
        };
        match stop {
            Some(stop) => self.halt_before(&mut state, stop, thread, point, number),
            None => {
                drop(state);
                return self.travel.restarts_at(false);
            }
        }
        true
    }

    /// What the breakpoints of a statement stop the program with.
    fn hits(
        &self,
        number: u32,
        entered: bool,
        mark: &Mark,
        point: Point,
        at: (&Stack, &World),
    ) -> Option<Stop> {
        let (lines, entries) = {
            let state = self.state();
            let lines = state.at.get(&number).cloned().unwrap_or_default();
            let entries = state.entries.get(&mark.func).filter(|_| entered);
            (lines, entries.cloned().unwrap_or_default())
        };
        match lines.is_empty() && entries.is_empty() {
            true => None,
            false => self.decided(&lines, &entries, point, at),
        }
    }

    fn halt_before(&self, state: &mut State, stop: Stop, thread: u32, point: Point, number: u32) {
        self.halt(state, stop, thread, Some(point));
        if let Some(halted) = &mut state.halted {
            halted.before = Some(number);
        }
    }

    /// Asks the breakpoints of a statement whether they stop.
    fn decided(
        &self,
        lines: &[Option<Decides>],
        entries: &[(usize, Option<Decides>)],
        point: Point,
        (stack, world): (&Stack, &World),
    ) -> Option<Stop> {
        let mut there = None;
        let pos = Position::of(&self.program, point.pos);
        let mut stop = Stop::new(Reason::Breakpoint, String::new());
        let mut stops = |decides: &Option<Decides>| {
            let Some(decides) = decides else {
                return true;
            };
            let (names, standing) = there.get_or_insert_with(|| match stack.seen().first() {
                Some(Seen::Nomi(at, cells, scope)) => {
                    let defined = self.defined(at.func);
                    let names = variables(&self.program, &defined, at, cells, point);
                    (names, Standing::of(world, *scope))
                }
                _ => (Vec::new(), Standing::default()),
            });
            let hit = decides(&Arrival {
                pos: &pos,
                names,
                standing,
                run: self.travel.run(),
                replays: self.travel.replays(),
            });
            if hit.stops && stop.text.is_empty() {
                stop.text = hit.text;
            }
            hit.stops
        };
        let hits = lines.iter().filter(|decides| stops(decides)).count();
        let entries = entries.iter().filter(|(_, decides)| stops(decides));
        let functions: Vec<usize> = entries.map(|(i, _)| *i).collect();
        stop.at_line = hits > 0;
        stop.functions = functions;
        (stop.at_line || !stop.functions.is_empty()).then_some(stop)
    }

    fn halt(&self, state: &mut State, mut stop: Stop, thread: u32, point: Option<Point>) {
        stop.thread = thread;
        if let Some(point) = point {
            stop.pos = Position::of(&self.program, point.pos);
        }
        state.step = None;
        state.halted = Some(Halted {
            stop,
            point,
            before: None,
        });
        self.watch(state);
    }

    /// Stops the innermost call for a failure.
    fn fails(&self, stop: Stop, thread: u32, stack: &Stack) -> bool {
        let seen = stack.seen();
        let at = seen.iter().find_map(|seen| match seen {
            Seen::Nomi(at, ..) => Some(*at),
            _ => None,
        });
        if let Some(at) = at {
            let point = Point::of(&self.program, at);
            self.halt(&mut self.state(), stop, thread, Some(point));
        }
        at.is_some()
    }

    /// Whether the run stops for a fault that is about to unwind it.
    pub(crate) fn faults(&self, thread: &mut Thread, stack: &Stack, fault: &Fault) -> bool {
        if thread.fault.as_ref() == Some(fault) {
            return false;
        }
        thread.fault = Some(fault.clone());
        let mut elsewhere = fault.clone();
        elsewhere.pass(i32::MAX, false, false);
        // Only the fault of a task that was waited for has its place already.
        let (reason, stops) = {
            let exceptions = self.state().exceptions;
            match elsewhere == *fault {
                true => (Reason::TaskFailure, exceptions.task_failures),
                false => (Reason::Fault, exceptions.faults),
            }
        };
        stops
            && self.fails(
                Stop::new(reason, self.reported(stack, fault)),
                thread.id,
                stack,
            )
    }

    /// The text a fault will have when it has left every call.
    fn reported(&self, stack: &Stack, fault: &Fault) -> String {
        let mut fault = fault.clone();
        for seen in stack.seen() {
            if let Seen::Nomi(at, ..) = seen {
                placed(&self.program, at, &mut fault);
            }
        }
        fault.to_string()
    }

    /// Whether the run stops for a failed assertion, which the innermost
    /// call's instruction made.
    pub(crate) fn asserts(
        &self,
        thread: &mut Thread,
        stack: &Stack,
        failure: &AssertionFailure,
    ) -> bool {
        if std::mem::take(&mut thread.told) || !self.state().exceptions.assertions {
            return false;
        }
        let seen = stack.seen();
        let Some(Seen::Nomi(at, ..)) = seen.first() else {
            return false;
        };
        let point = Point::of(&self.program, at);
        let instr = self.program.instr(at.func, point.block, point.index);
        if !matches!(instr, Some(Instr::Assert(_))) {
            return false;
        }
        let mut stop = Stop::new(Reason::Assertion, format_assertion_failure(failure));
        stop.assertion = Some(Box::new(failure.clone()));
        thread.told = self.fails(stop, thread.id, stack);
        thread.told
    }

    /// Whether the run stops for what `main`, the innermost call, returns.
    /// `cleaned` says that what it deferred has run.
    pub(crate) fn returns(
        &self,
        thread: &mut Thread,
        stack: &Stack,
        value: &Value,
        cleaned: bool,
    ) -> bool {
        if std::mem::take(&mut thread.told) || !self.state().exceptions.main_errors {
            return false;
        }
        let seen = stack.seen();
        let [Seen::Nomi(at, ..)] = seen[..] else {
            return false;
        };
        let func = at.called(&self.program);
        let is_main =
            shown_name(&self.program, func) == "main" && self.program.image[func].params.is_empty();
        if !is_main || at.test || at.defers() {
            return false;
        }
        let error = value.as_variant();
        let error = error.filter(|record| record.variant_of(RESULT) == Some("Err"));
        let Some(payload) = error.and_then(|record| whole_payload(record)) else {
            return false;
        };
        if failure::is_failure(&payload) {
            return false;
        }
        let text = row_text(&self.program, payload).map(|text| text.to_string());
        let stop = Stop::new(Reason::MainError, text.unwrap_or_default());
        let stops = self.fails(stop, thread.id, stack);
        thread.told = stops && cleaned;
        stops
    }

    /// Numbers a run that starts, and names it.
    pub(crate) fn adopt(&self, run: &mut Run) {
        let program = &self.program;
        let name = match (&run.task.who, &run.due) {
            (Who::Spawned { at, .. }, _) if at.line > 0 => {
                format!("task at {}:{}", base(program.str(at.file)), at.line)
            }
            (Who::Spawned { .. }, _) => "task".to_owned(),
            (_, Due::Start(Ready::Nomi(callee, _))) => match &callee.runs {
                Runs::Func(func) | Runs::Region(func, _) | Runs::Test(func) => {
                    shown_name(program, *func)
                }
                _ => String::new(),
            },
            _ => String::new(),
        };
        let thread = run.own.thread.get_or_insert_with(|| {
            let mut state = self.state();
            state.threads += 1;
            Box::new(Thread {
                id: state.threads,
                name: String::new(),
                fault: None,
                told: false,
            })
        });
        thread.name = name;
    }

    /// Gives up the step of a run that ended.
    pub(crate) fn ends(&self, thread: &Thread) {
        let mut state = self.state();
        state.step = state.step.take().filter(|step| step.thread != thread.id);
        self.watch(&state);
    }
}

impl State {
    fn step_ends(
        &mut self,
        program: &Program,
        mark: &Mark,
        entered: bool,
        thread: u32,
        stack: &Stack,
    ) -> Option<Stop> {
        let step = self.step.as_mut().filter(|step| step.thread == thread)?;
        let skipped = self.skips_library && mark.pos.stdlib;
        let (reason, text) = match &mut step.ends {
            Ends::Restarted => (Reason::Restart, String::new()),
            Ends::Entered(entering) => (
                Reason::Step,
                entering.ends(program, mark, entered, skipped, stack)?,
            ),
            _ if skipped => return None,
            // A pipeline is one statement.
            Ends::Within(depth) if mark.kind == StmtKind::Stage || !stack.is_within(*depth) => {
                return None;
            }
            Ends::Anywhere | Ends::Within(_) => (Reason::Step, String::new()),
        };
        Some(Stop::new(reason, text))
    }
}

impl Thread {
    /// Keeps a fault as it leaves a call, to know it again.
    pub(crate) fn passes(&mut self, fault: &Fault) {
        if self.fault.is_some() {
            self.fault = Some(fault.clone());
        }
    }
}
