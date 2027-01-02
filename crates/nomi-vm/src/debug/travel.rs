//! Going back.
//!
//! The debugger counts the statements that the program comes to, and keeps
//! the answer of each call that reaches outside it. To go back, the program
//! runs again from its start, on a new world with the input, the output and
//! the files of the last. Such a call then has the answer it had, and what
//! the program writes is dropped, so it comes to the same statements. That is
//! a replay. Behind the last statement it came to before, and with every
//! answer used, it is live again.
//!
//! A step back takes two replays. The first runs up to where the program was
//! stopped and finds the statement to go to. The second stops there.
//!
//! What the program holds itself needs no answer kept: a reader of its own
//! bytes, or files in memory. A replay makes those again. Tasks take turns in
//! an order that a replay does not have, so a program that starts one cannot
//! go back.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use nomi_host::HostFn;
use nomi_image::{Pos, StmtKind};
use nomi_rt::{Equality, Halt, Record, Step, Str, Value, Values};

use super::marks::{base, Mark};
use super::Reason;
use crate::frame::Paused;
use crate::intrinsics::Intrinsic;
use crate::native::{Answer, Cx, Native, Next};
use crate::program::Program;
use crate::task::Request;
use crate::world::locked;

/// How many answers are kept. A program that needs more cannot go back.
const MOST: usize = 1_000_000;

#[derive(Default)]
pub(super) struct Travel {
    /// How many statements this run of the program has come to.
    count: AtomicU64,
    /// Up to which one none matters here.
    until: AtomicU64,
    /// Whether this run is a replay still.
    replays: AtomicBool,
    log: Mutex<Log>,
}

#[derive(Default)]
pub(super) struct Log {
    /// Why the program cannot go back.
    off: Option<String>,
    crossings: Vec<Crossed>,
    /// How many of them this run has used or made.
    used: usize,
    restarts: Vec<Restarted>,
    /// How many of them this run has done.
    restarted: usize,
    /// The last statement that a live run came to.
    frontier: u64,
    goal: Option<Goal>,
    due: Option<Due>,
    /// The handles of standard input, and of standard output and error.
    inputs: Vec<Value>,
    outputs: Vec<Value>,
    /// Those in answers that were kept, which are of things outside.
    outside: Vec<Value>,
    /// What the program's clock said when the live run ended, until that of
    /// the next one says so.
    clock: Option<u64>,
    /// How many runs there were before.
    run: u64,
}

/// One call that reached outside the program.
struct Crossed {
    step: u64,
    name: Str,
    answer: Result<Value, Halt>,
}

/// A call that started again.
struct Restarted {
    at: At,
    /// How many calls were in progress in it, itself among them.
    depth: usize,
}

/// A place in the run of a program.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct At {
    pub(super) step: u64,
    /// In the statement, and not before it.
    pub(super) inside: bool,
}

/// A statement that a run came to: which one by the count, and which one of
/// the program's.
#[derive(Clone, Copy)]
pub(super) struct Reached {
    pub(super) step: u64,
    pub(super) number: u32,
}

/// What a replay runs for.
enum Goal {
    /// To come to a place, and to find the last statement before it that is
    /// looked for.
    Find {
        to: At,
        /// The statement there, when the place is before one.
        number: Option<u32>,
        seeks: Seeks,
        /// The first statement that a step could stop at, and the last one
        /// that is looked for.
        first: Option<Reached>,
        last: Option<Reached>,
    },
    /// To stop at a statement.
    Go(Reached, Reason),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Seeks {
    /// One of a call that so many are in progress in at most.
    Within(usize),
    Breakpoint,
}

/// What the session does before the program goes on.
pub(super) enum Due {
    /// Replays up to what was found.
    Go,
    /// Starts the call again that so many are in progress in.
    Restart(usize),
}

/// What a replay makes of a statement.
pub(super) enum Passes {
    /// Nothing. It is a statement like any other.
    No,
    /// The program goes on, whatever would stop it.
    By,
    /// The session has something to do.
    Halts,
    /// The replay ends here, for this reason.
    Stops(Reason),
    /// It is not the statement that it was before.
    Diverged(String),
}

/// How a call that reaches outside is told from one that does not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Tasks,
    /// Writes to the program's output.
    Prints,
    /// Answers a handle of a standard stream.
    Input,
    Output,
    /// Works on a stream or a file, which may be the program's own.
    Stream,
    Outside,
}

impl Class {
    /// `None` for a call that a replay makes again.
    fn of(name: &str) -> Option<Class> {
        let stream = [
            "fs/host.",
            "io.File.",
            "io.Reader.",
            "io.Writer.",
            "compress/host.",
            "csv/host.",
            "xml/host.",
        ];
        let tasks = ["Task.", "ConcurrentScope.", "concurrency.ConcurrentScope."];
        let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));
        Some(match name {
            "concurrent" | "concurrent.scope" | "concurrent.end" | "vm.task_start" => Class::Tasks,
            _ if starts(&tasks) => Class::Tasks,
            "io.print" | "io.write" | "io.inspect" | "io.eprint" | "io.ewrite" | "dbg" => {
                Class::Prints
            }
            "io.standard_input" => Class::Input,
            "io.standard_output" | "io.standard_error" => Class::Output,
            // The program holds the files of a sandbox, and one replay after
            // another reaches the same disk.
            "fs/host.here" | "fs/host.new_sandbox" => return None,
            _ if name.starts_with("fs/host.sandbox_") => return None,
            "timer.sleep" | "timer.slept?" | "instant.Monotonic.now" | "tasks.cpu_count" => {
                Class::Outside
            }
            _ if !matches!(nomi_host::find(name), Some(HostFn::Acting(_))) => return None,
            "io.read_line" | "io.read_up_to" | "io.file_read" => Class::Stream,
            "http/host.limit_body" | "http/host.read_at_most" => Class::Stream,
            _ if starts(&stream) => Class::Stream,
            _ => Class::Outside,
        })
    }
}

/// How one call is made in a run that is recorded or replayed.
enum Makes {
    /// As in any run.
    Itself,
    /// Again in a replay, which drops what it writes.
    Prints,
    /// Once. A replay has its answer.
    Once,
    /// It ends the recording.
    Off(String),
}

/// Whether two handles are of the same thing.
fn is_same(a: &Value, b: &Value) -> bool {
    let equal = Equality::new(a.clone(), b.clone()).step(&(), None);
    matches!(equal, Ok(Step::Done(true)))
}

fn holds(handles: &[Value], handle: &Value) -> bool {
    handles.iter().any(|held| is_same(held, handle))
}

/// Gives `see` each handle in an answer.
fn handles(value: &Value, see: &mut impl FnMut(&Value)) {
    match value {
        Value::Handle(_) => see(value),
        Value::List(items) => items.iter().for_each(|item| handles(item, see)),
        value => {
            let parts = value.as_record().map_or(&[][..], Record::fields);
            parts.iter().for_each(|part| handles(part, see));
        }
    }
}

/// How a file's line is named in what the debugger says.
fn place(program: &Program, pos: Pos) -> String {
    match pos.line > 0 {
        true => format!("{}:{}", base(program.str(pos.file)), pos.line),
        false => "an unknown position".to_owned(),
    }
}

/// Has a call that a debugged program makes be recorded, when it reaches
/// outside.
pub(crate) fn recorded(name: &Str, native: Intrinsic) -> Intrinsic {
    let Some(class) = Class::of(name) else {
        return native;
    };
    let name = name.clone();
    Arc::new(move |cx, pos, args| {
        let Some(debug) = cx.world.debug.clone() else {
            return native(cx, pos, args);
        };
        debug.travel.crosses(cx, class, &name, &native, pos, args)
    })
}

impl Travel {
    pub(super) fn log(&self) -> MutexGuard<'_, Log> {
        locked(&self.log)
    }

    /// Counts a statement. Answers whether it may matter here.
    #[inline(always)]
    pub(super) fn counts(&self) -> bool {
        let step = self.count.load(Ordering::Relaxed) + 1;
        self.count.store(step, Ordering::Relaxed);
        step >= self.until.load(Ordering::Relaxed)
    }

    pub(super) fn step(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Whether what the program writes was written before.
    pub(super) fn replays(&self) -> bool {
        self.replays.load(Ordering::Relaxed)
    }

    pub(super) fn run(&self) -> u64 {
        self.log().run
    }

    /// Forgets everything, for a program that starts.
    pub(super) fn forget(&self) {
        let mut log = self.log();
        let run = log.run + 1;
        *log = Log {
            run,
            ..Log::default()
        };
        self.count.store(0, Ordering::Relaxed);
        self.live(&mut log);
    }

    fn live(&self, log: &mut Log) {
        self.replays.store(false, Ordering::Relaxed);
        self.expect(log);
    }

    /// Settles which statement matters next.
    fn expect(&self, log: &Log) {
        let restart = log
            .restarts
            .get(log.restarted)
            .map_or(u64::MAX, |r| r.at.step);
        let until = match &log.goal {
            Some(Goal::Find { .. }) => 0,
            Some(Goal::Go(to, _)) => to.step.min(restart),
            None if self.replays() => log.frontier.min(restart),
            None => u64::MAX,
        };
        self.until.store(until, Ordering::Relaxed);
    }

    /// Goes live when nothing of what was before is left.
    fn catches_up(&self, log: &mut Log) {
        let is_past = self.step() >= log.frontier && log.used >= log.crossings.len();
        if self.replays() && log.goal.is_none() && is_past {
            self.live(log);
        }
    }

    /// Why the program cannot go back.
    pub(super) fn off(&self) -> Option<String> {
        self.log().off.clone()
    }

    fn turn_off(&self, log: &mut Log, why: String) {
        if log.off.is_none() {
            let run = log.run;
            *log = Log {
                off: Some(why),
                run,
                ..Log::default()
            };
            self.live(log);
        }
    }

    /// Ends going back for good, since a replay does not do what the program
    /// did. Answers what a stop there says.
    fn diverges(&self, log: &mut Log, what: &str) -> String {
        self.turn_off(
            log,
            format!("a replay of the recorded history diverged ({what})"),
        );
        format!(
            "Internal error: {what}. Replaying the recorded history went wrong, so step back is \
             now off, and the program continues live from here: what it does outside the program \
             from this point really happens."
        )
    }

    /// Plans to go back from a place to the last statement before it that is
    /// looked for. `clock` is what the program's clock says.
    pub(super) fn go_back(&self, to: At, number: Option<u32>, seeks: Seeks, clock: u64) {
        let mut log = self.log();
        if !self.replays() {
            log.frontier = log.frontier.max(self.step());
            log.clock = Some(clock.max(log.clock.unwrap_or(0)));
        }
        log.goal = Some(Goal::Find {
            to,
            number,
            seeks,
            first: None,
            last: None,
        });
        self.replay(&mut log);
    }

    /// Plans to go to what was found, or to where the program stood when
    /// nothing was.
    pub(super) fn go_on(&self) {
        let mut log = self.log();
        if let Some(Goal::Find {
            to,
            number,
            seeks,
            first,
            last,
        }) = log.goal.take()
        {
            let found = match (seeks, last) {
                (Seeks::Within(_), Some(last)) => (last, Reason::Step),
                (Seeks::Breakpoint, Some(last)) => (last, Reason::Breakpoint),
                (_, None) => {
                    let stood = Reached {
                        step: to.step,
                        number: number.unwrap_or(u32::MAX),
                    };
                    (first.unwrap_or(stood), Reason::Start)
                }
            };
            log.goal = Some(Goal::Go(found.0, found.1));
        }
        self.replay(&mut log);
    }

    fn replay(&self, log: &mut Log) {
        log.used = 0;
        log.restarted = 0;
        log.run += 1;
        log.due = None;
        log.inputs.clear();
        log.outputs.clear();
        self.count.store(0, Ordering::Relaxed);
        self.replays.store(true, Ordering::Relaxed);
        self.expect(log);
    }

    /// What the session does for a program that halted and is not stopped.
    pub(super) fn due(&self) -> Option<Due> {
        self.log().due.take()
    }

    /// Whether a replay is on its way to a statement, so that nothing stops
    /// it.
    pub(super) fn is_going(&self) -> bool {
        self.replays() && self.log().goal.is_some()
    }

    /// Whether the replay looks for breakpoints, or counts how often it comes
    /// to them.
    pub(super) fn asks_breakpoints(&self) -> bool {
        let skips = Seeks::Breakpoint;
        !matches!(&self.log().goal, Some(Goal::Find { seeks, .. }) if *seeks != skips)
    }

    /// What a replay makes of the statement that the run has come to. `hits`
    /// says that a breakpoint stops there, and `within` whether so many calls
    /// at most are in progress.
    pub(super) fn passes(
        &self,
        program: &Program,
        mark: &Mark,
        number: u32,
        skipped: bool,
        hits: bool,
        within: impl FnOnce(usize) -> bool,
    ) -> Passes {
        if !self.replays() {
            return Passes::No;
        }
        let step = self.step();
        let mut log = self.log();
        let here = Reached { step, number };
        let counts = mark.kind != StmtKind::Stage && !skipped;
        let expected = match &mut log.goal {
            None => {
                self.catches_up(&mut log);
                return Passes::No;
            }
            Some(Goal::Find {
                to,
                number,
                seeks,
                first,
                last,
            }) => {
                let is_there = step >= to.step;
                if !is_there || to.inside {
                    if counts {
                        first.get_or_insert(here);
                    }
                    let is_it = match *seeks {
                        Seeks::Within(depth) => counts && within(depth),
                        Seeks::Breakpoint => hits,
                    };
                    if is_it {
                        *last = Some(here);
                    }
                }
                match is_there {
                    true => *number,
                    false => return self.restarts(&mut log, false),
                }
            }
            Some(Goal::Go(to, _)) => match step >= to.step {
                true => Some(to.number).filter(|&n| n != u32::MAX),
                false => return self.restarts(&mut log, false),
            },
        };
        if let Some(expected) = expected.filter(|&n| n != number) {
            let marks = program.all_marks();
            let was = marks.and_then(|marks| marks.get(expected));
            let was = was.map_or_else(String::new, |mark| place(program, mark.pos));
            let is = place(program, mark.pos);
            let what = format!(
                "the replay reached statement {step} at {is}, where the recording has {was}"
            );
            return Passes::Diverged(self.diverges(&mut log, &what));
        }
        match log.goal.take() {
            Some(Goal::Go(_, reason)) => {
                self.expect(&log);
                Passes::Stops(reason)
            }
            goal => {
                log.goal = goal;
                log.due = Some(Due::Go);
                Passes::Halts
            }
        }
    }

    /// Whether a call started again where the run is.
    fn restarts(&self, log: &mut Log, inside: bool) -> Passes {
        let at = At {
            step: self.step(),
            inside,
        };
        let restart = log.restarts.get(log.restarted).filter(|r| r.at == at);
        let Some(depth) = restart.map(|r| r.depth) else {
            return Passes::By;
        };
        log.restarted += 1;
        log.due = Some(Due::Restart(depth));
        self.expect(log);
        Passes::Halts
    }

    /// The same for a run that nothing stops there.
    pub(super) fn restarts_at(&self, inside: bool) -> bool {
        self.replays() && matches!(self.restarts(&mut self.log(), inside), Passes::Halts)
    }

    /// Records that a call starts again. A replay goes live, since what
    /// follows is not what was.
    pub(super) fn records_restart(&self, at: At, depth: usize) {
        let mut log = self.log();
        if log.off.is_some() {
            return;
        }
        if self.replays() {
            let used = log.used;
            log.crossings.truncate(used);
            log.frontier = at.step;
        }
        log.restarts
            .retain(|r| r.at.step < at.step || (r.at.step == at.step && at.inside && !r.at.inside));
        log.restarts.push(Restarted { at, depth });
        log.restarted = log.restarts.len();
        self.live(&mut log);
    }

    /// Forgets what the clock said before, since the program starts it anew.
    pub(super) fn clock_starts(&self) {
        if !self.replays() {
            self.log().clock = None;
        }
    }

    /// How a call is made here with these operands.
    fn makes(&self, cx: &Cx<'_>, class: Class, name: &str, pos: Pos, args: &Values) -> Makes {
        let log = self.log();
        if log.off.is_some() {
            return Makes::Itself;
        }
        match class {
            Class::Tasks => {
                return Makes::Off(format!(
                    "this program started a task ({name} at {}), and a program with more than one \
                     task does not replay exactly",
                    place(cx.program, pos)
                ));
            }
            Class::Input | Class::Output => return Makes::Itself,
            Class::Prints => return Makes::Prints,
            Class::Outside => return Makes::Once,
            Class::Stream => {}
        }
        let given = args.iter().filter(|arg| matches!(arg, Value::Handle(_)));
        let given: Vec<&Value> = given.collect();
        let is_disk = |handle: &&Value| {
            let files = match handle {
                Value::Handle(handle) => handle.get(),
                _ => None,
            };
            files.is_some_and(|files| Arc::ptr_eq(&files, &cx.world.files))
        };
        let any = |held: &[Value]| given.iter().any(|handle| holds(held, handle));
        if any(&log.outside) || given.iter().any(is_disk) {
            let into = given.get(1).filter(|_| name == "io.Reader.copy_to");
            let into = into.filter(|to| !holds(&log.outside, to) && !holds(&log.outputs, to));
            return match into {
                Some(_) => Makes::Off(format!(
                    "{name} at {} read from outside the program into something of its own, which \
                     a recording does not do again",
                    place(cx.program, pos)
                )),
                None => Makes::Once,
            };
        }
        if any(&log.inputs) || given.is_empty() {
            // A capture's input is the program's own, and so are its files
            // in a sandbox.
            let own = match name.starts_with("fs/") {
                true => cx.own.replaced.files.is_some(),
                false => cx.own.captures.answer_reads(),
            };
            return match own {
                true => Makes::Itself,
                false => Makes::Once,
            };
        }
        let writes = matches!(name, "io.Writer.write" | "io.Writer.write_text");
        match writes && any(&log.outputs) {
            true => Makes::Prints,
            false => Makes::Itself,
        }
    }

    fn crosses(
        &self,
        cx: &mut Cx<'_>,
        class: Class,
        name: &Str,
        native: &Intrinsic,
        pos: Pos,
        args: Values,
    ) -> Result<Answer, Halt> {
        let prints = match self.makes(cx, class, name, pos, &args) {
            Makes::Itself => {
                let answer = native(cx, pos, args)?;
                if let (Answer::Value(handle), Class::Input | Class::Output) = (&answer, class) {
                    let mut log = self.log();
                    let held = match class {
                        Class::Input => &mut log.inputs,
                        _ => &mut log.outputs,
                    };
                    held.push(handle.clone());
                }
                return Ok(answer);
            }
            Makes::Off(why) => {
                self.turn_off(&mut self.log(), why);
                return native(cx, pos, args);
            }
            Makes::Prints => true,
            Makes::Once => false,
        };
        let step = self.step();
        if self.replays() {
            let mut log = self.log();
            let kept = log.crossings.get(log.used);
            let is_it = |kept: &&Crossed| kept.step == step && kept.name == *name;
            if let Some(kept) = kept.filter(is_it) {
                let answer = kept.answer.clone();
                log.used += 1;
                drop(log);
                let answer = match prints {
                    true => native(cx, pos, args),
                    false => answer.map(Answer::Value),
                };
                self.catches_up(&mut self.log());
                return answer;
            }
            let has = kept.map_or("no further crossing".to_owned(), |kept| {
                format!("{} at statement {}", &*kept.name, kept.step)
            });
            let what = format!(
                "the replay called {} at statement {step} ({}), where the recording has {has}",
                &**name,
                place(cx.program, pos)
            );
            let text = self.diverges(&mut log, &what);
            drop(log);
            if let (Some(debug), Some(thread)) = (&cx.world.debug, &cx.own.thread) {
                debug.diverged(text, thread.id, pos);
            }
            let later = Crossing {
                starts: Some((native.clone(), pos, args)),
                ..Crossing::default()
            };
            return Ok(later.waits_for(Request::Halt));
        }
        if let Some(time) = self.log().clock.take() {
            cx.world.schedule(|scheduler| scheduler.go_to(time));
        }
        let crossing = |op| Crossing {
            starts: None,
            op,
            records: Some((name.clone(), step)),
        };
        match native(cx, pos, args) {
            Ok(Answer::Wait(op, callee, args)) => {
                let op = Box::new(crossing(Some(op)));
                Ok(Answer::Wait(op, callee, args))
            }
            Ok(Answer::Ask(request)) => Ok(crossing(None).waits_for(request)),
            Ok(Answer::Value(value)) => {
                self.record(name, step, Ok(value.clone()));
                Ok(Answer::Value(value))
            }
            Err(halt) => {
                self.record(name, step, Err(halt.clone()));
                Err(halt)
            }
        }
    }

    /// Keeps the answer of a call that was made at a statement.
    fn record(&self, name: &Str, step: u64, answer: Result<Value, Halt>) {
        let mut log = self.log();
        if log.off.is_some() {
            return;
        }
        if self.step() != step {
            let what = "called back into Nomi code, which a replay cannot answer from a recording";
            return self.turn_off(&mut log, format!("{} {what}", &**name));
        }
        if let Ok(value) = &answer {
            handles(value, &mut |handle| log.outside.push(handle.clone()));
        }
        log.crossings.push(Crossed {
            step,
            name: name.clone(),
            answer,
        });
        log.used = log.crossings.len();
        if log.used >= MOST {
            let what = "crossings out of the program";
            let why = format!("the recording reached its limit of {MOST} {what}");
            self.turn_off(&mut log, why);
        }
    }

    #[cfg(test)]
    pub(super) fn rename(&self, at: usize, name: &str) {
        self.log().crossings[at].name = name.into();
    }

    #[cfg(test)]
    pub(super) fn names(&self) -> Vec<String> {
        let log = self.log();
        log.crossings.iter().map(|c| c.name.to_string()).collect()
    }
}

/// A call outside that waits for something. Its answer is kept when it comes.
#[derive(Default)]
struct Crossing {
    /// What is to be called first.
    starts: Option<(Intrinsic, Pos, Values)>,
    /// What works on it. Without that the answer of the wait is its own.
    op: Option<Box<dyn Native>>,
    /// Its name and its statement, unless nothing is recorded.
    records: Option<(Str, u64)>,
}

impl Crossing {
    fn waits_for(self, request: Request) -> Answer {
        match request.ask() {
            Step::Done(value) => Answer::Value(value),
            Step::Call(callee, args) => Answer::Wait(Box::new(self), callee, args),
        }
    }

    fn came(&mut self, cx: &Cx<'_>, next: Result<Next, Halt>) -> Result<Next, Halt> {
        let answer = match &next {
            Ok(Step::Call(..)) => return next,
            Ok(Step::Done(value)) => Ok(value.clone()),
            Err(halt) => Err(halt.clone()),
        };
        if let (Some(debug), Some((name, step))) = (&cx.world.debug, self.records.take()) {
            debug.travel.record(&name, step, answer);
        }
        next
    }
}

impl Native for Crossing {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        if let Some((native, pos, args)) = self.starts.take() {
            return match native(cx, pos, args)? {
                Answer::Value(value) => Ok(Step::Done(value)),
                Answer::Wait(op, callee, args) => {
                    self.op = Some(op);
                    Ok(Step::Call(callee, args))
                }
                Answer::Ask(request) => Ok(request.ask()),
            };
        }
        let next = match &mut self.op {
            Some(op) => op.resume(cx, answer),
            None => Ok(Step::Done(answer.unwrap_or(Value::Unit))),
        };
        self.came(cx, next)
    }

    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        let next = match &mut self.op {
            Some(op) => op.fail(cx, halt),
            None => Err(halt),
        };
        self.came(cx, next)
    }

    fn element(&mut self, cx: &mut Cx<'_>, walk: Paused, item: Value) -> Result<Next, Halt> {
        let next = match &mut self.op {
            Some(op) => op.element(cx, walk, item),
            None => Err(Halt::malformed("an element that nothing walks for")),
        };
        self.came(cx, next)
    }

    fn paused(&mut self) -> Vec<Paused> {
        self.op.as_mut().map_or_else(Vec::new, |op| op.paused())
    }

    fn walks(&self) -> Vec<&Paused> {
        self.op.as_ref().map_or_else(Vec::new, |op| op.walks())
    }

    fn called(&self) -> Option<&'static str> {
        self.op.as_ref()?.called()
    }
}
