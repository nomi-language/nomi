//! One run of a program that is debugged.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_rt::{Shared, Value};

use super::frames::{
    shown, variables, Defined, Doing, FrameId, Point, Position, Shown, StackFrame, Variable,
};
use super::inspect::Inspected;
use super::restart;
use super::targets::{Entering, Looking, StepTarget, Target, TargetId};
use super::travel::{At, Due, Seeks};
use super::{Debug, Debugger, Ends, Halted, Reason, Stepping, Stop};
use crate::capture::CaptureView;
use crate::drive::{Drive, Pumped};
use crate::evaluate::Standing;
use crate::frame::{Activation, Seen};
use crate::output::Output;
use crate::run::{run_whole_program, Outcome, Ran};
use crate::schedule::{Clock, MainLine, Scheduler};
use crate::scope::Scope;
use crate::suite::{run_to_report, Reports};
use crate::task::{Run, Wait};
use crate::world::{locked, Host, World};

/// What of a program a session runs.
#[derive(Clone)]
pub enum Debuggee {
    Main,
    /// Its tests, after its `main` when that is set, and then their report.
    /// `only` names the ones to run, and `reports` is what the report says.
    /// What a test prints is in the output as it is printed.
    Tests {
        main: bool,
        only: Option<Vec<String>>,
        reports: Reports,
    },
}

/// What a pump of a session came to.
#[derive(Clone, Debug)]
pub enum Debugged {
    /// The program is stopped, and stays so until [`DebugSession::go_on`].
    Stopped(Stop),
    Ran(Pumped),
}

/// How a program goes on after a stop. A step is of one thread, and the others
/// run meanwhile. Any other stop ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    Continue,
    /// To the next statement of the thread.
    In(u32),
    /// To the next one that is not in a call the statement makes. A pipeline
    /// is one statement.
    Over(u32),
    /// To the next one after the call that the thread is in.
    Out(u32),
    /// To the first one of a call that the statement makes, or to the next one
    /// when it does not make it.
    Into(TargetId),
}

/// An `io.capture` or an `io.replay` that a frame is inside. What the program
/// prints there is not in its output yet, or never.
#[derive(Clone, Debug)]
pub struct Captured {
    /// The call and its place: `io.replay at bank.nomi:14`.
    pub label: String,
    /// `None` for one that another task made.
    pub site: Option<Position>,
    pub view: CaptureView,
}

/// A task that runs code of the program, or its main line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugThread {
    pub id: u32,
    /// The function that started it, or `task at main.nomi:12`.
    pub name: String,
}

/// A run of a program under a [`Debugger`], which whoever holds it drives as
/// they do a [`Session`](crate::Session): a pump at a time. It runs one task
/// at a time, and none while the program is stopped.
pub struct DebugSession {
    debugger: Debugger,
    debuggee: Debuggee,
    steps: u64,
    clock: Clock,
    drive: Arc<Drive<Outcome>>,
    kept: Arc<Mutex<Output>>,
}

impl DebugSession {
    /// Starts the debugger's program, which may take `steps` steps. A
    /// statement is one more step than in a run without a debugger. None of it
    /// runs before the first pump. A program that was paused before stops at its
    /// first statement.
    pub fn start(
        debugger: &Debugger,
        debuggee: Debuggee,
        steps: u64,
        clock: Clock,
        mut host: Host,
    ) -> DebugSession {
        let (kept, sink) = Output::kept();
        host.output.get_or_insert(sink);
        let debug = &debugger.0;
        debug.travel.forget();
        starts(debug);
        let mut world = World::new(debug.program.clone(), steps, clock.into(), host);
        world.debug = Some(debug.clone());
        DebugSession {
            debugger: debugger.clone(),
            drive: driven(world, debuggee.clone(), clock),
            debuggee,
            steps,
            clock,
            kept,
        }
    }

    fn debug(&self) -> &Debug {
        &self.debugger.0
    }

    /// Runs what can run, for at most `quota` steps, until the program stops.
    /// While it is stopped nothing runs.
    pub fn pump(&mut self, quota: u64) -> Debugged {
        if let Some(stop) = self.stopped() {
            return Debugged::Stopped(stop);
        }
        let pumped = loop {
            let pumped = self.drive.pump(quota);
            match self.debug().travel.due() {
                None => break pumped,
                Some(Due::Go) => {
                    self.debug().travel.go_on();
                    self.run_again();
                }
                Some(Due::Restart(depth)) => self.restart_again(depth),
            }
        };
        if pumped != Pumped::Over {
            self.pause_what_waits();
        }
        self.stopped()
            .map_or(Debugged::Ran(pumped), Debugged::Stopped)
    }

    /// Where the program is stopped, when it is.
    pub fn stopped(&self) -> Option<Stop> {
        let state = self.debug().state();
        state.halted.as_ref().map(|halted| halted.stop.clone())
    }

    /// A pause that no statement ends, since every task waits, stops the
    /// first of them where it does. A task that looks again and again whether
    /// what it waits for is there waits between two pumps, as any other does.
    fn pause_what_waits(&self) {
        let debug = self.debug();
        if !debug.state().pause {
            return;
        }
        let runs_on = |s: &mut Scheduler| s.runs().any(|(_, wait)| wait.is_none());
        if self.drive.world().schedule(runs_on) {
            return;
        }
        let first = self.threads().into_iter().next();
        let at = first.and_then(|first| {
            self.with(first.id, |run, wait| {
                let shown = shown(&debug.program, &run.stack, &doing(None, wait));
                let pos = shown.first().map(|frame| match frame {
                    Shown::Call { point, .. } => point.pos,
                    Shown::Native { pos, .. } => *pos,
                });
                (first.id, pos.unwrap_or_default())
            })
        });
        if let Some((thread, pos)) = at {
            let mut stop = Stop::new(Reason::Pause, String::new());
            stop.pos = Position::of(&debug.program, pos);
            let mut state = debug.state();
            state.pause = false;
            debug.halt(&mut state, stop, thread, None);
        }
    }

    /// Lets a stopped program go on. It runs in the pumps after this. False
    /// when it is not stopped, or when the target is of another stop.
    pub fn go_on(&mut self, how: Resume) -> bool {
        let depth = |thread| self.with(thread, |run, _| run.stack.depth());
        let step = match how {
            Resume::Continue => None,
            Resume::In(thread) => Some((thread, Ends::Anywhere)),
            Resume::Over(thread) => depth(thread).map(|at| (thread, Ends::Within(at))),
            Resume::Out(thread) => {
                depth(thread).map(|at| (thread, Ends::Within(at.saturating_sub(1))))
            }
            Resume::Into(TargetId { thread, at, stops }) => {
                let frame = FrameId {
                    thread,
                    at: 0,
                    stops,
                };
                let target = self.find_targets(frame).into_iter().nth(at);
                let (Some(target), Some(depth)) = (target, depth(thread)) else {
                    return false;
                };
                Some((thread, Ends::Entered(Entering::new(target, depth))))
            }
        };
        let (thread, before) = match self.debug().state().halted.as_ref() {
            Some(halted) => (halted.stop.thread, halted.before),
            None => return false,
        };
        // It started again here before.
        if self.debug().travel.restarts_at(before.is_none()) {
            if let Some(Due::Restart(depth)) = self.debug().travel.due() {
                self.restart_thread(thread, depth);
            }
        }
        self.resume(step)
    }

    /// Goes back to the statement before the one that a stopped thread is at,
    /// past the calls that it made, or to the start of the one that it failed
    /// in. The pumps after this run the program again from its start up to
    /// there, and what it does outside happens once. Answers why the program
    /// cannot go back.
    pub fn step_back(&mut self, thread: u32) -> Result<(), String> {
        let depth = self.with(thread, |run, _| run.stack.depth());
        self.go_back(thread, Seeks::Within(depth.unwrap_or(0)))
    }

    /// Goes back to the last stop of a breakpoint before this one, or to the
    /// first statement of the program.
    pub fn reverse_continue(&mut self, thread: u32) -> Result<(), String> {
        self.go_back(thread, Seeks::Breakpoint)
    }

    /// Why the program cannot go back, once it did something that a second run
    /// would not repeat.
    pub fn no_way_back(&self) -> Option<String> {
        self.debug().travel.off()
    }

    fn go_back(&mut self, thread: u32, seeks: Seeks) -> Result<(), String> {
        let debug = self.debug();
        if let Some(why) = debug.travel.off() {
            return Err(format!("Step back is off: {why}."));
        }
        let before = {
            let state = debug.state();
            let halted = state.halted.as_ref().filter(|h| h.stop.thread == thread);
            let Some(halted) = halted else {
                return Err(format!("thread {thread} is not stopped"));
            };
            if halted.point.is_none() {
                let what = "this thread is inside a call into the runtime (waiting for input), \
                            which cannot be unwound; step back once it stops at a statement";
                return Err(what.to_owned());
            }
            halted.before
        };
        let to = At {
            step: debug.travel.step(),
            inside: before.is_none(),
        };
        if to.step <= 1 && !to.inside {
            let what = "there is no history before this statement: it is the first the program ran";
            return Err(what.to_owned());
        }
        let clock = self.drive.world().now();
        debug.travel.go_back(to, before, seeks, clock);
        self.run_again();
        Ok(())
    }

    /// Starts the program again, with what the run before leaves of its input.
    fn run_again(&mut self) {
        starts(self.debug());
        self.debug().change(|state| state.pause = false);
        let world = self.drive.world().again(self.steps, self.clock.into());
        self.drive.stop();
        self.drive = driven(world, self.debuggee.clone(), self.clock);
    }

    /// Has the call that the replay says start again, where nothing stopped
    /// the program.
    fn restart_again(&self, depth: usize) {
        let halted = self.drive.world().schedule(|scheduler| {
            let mut runs = scheduler.runs();
            runs.find_map(|(run, _)| Some(run.own.thread.as_ref()?.id))
        });
        if let Some(thread) = halted {
            self.restart_thread(thread, depth);
        }
    }

    /// Starts the call again that so many are in progress in.
    fn restart_thread(&self, thread: u32, depth: usize) -> bool {
        let program = &self.debug().program;
        self.drive.world().schedule(|scheduler| {
            let run = scheduler.run_mut(|run| is_thread(run, thread));
            run.is_some_and(|run| {
                let above = run.stack.depth().saturating_sub(depth);
                restart::again(program, run, above)
            })
        })
    }

    fn resume(&self, step: Option<(u32, Ends)>) -> bool {
        let debug = self.debug();
        let mut state = debug.state();
        let was_stopped = state.halted.take().is_some();
        if was_stopped {
            state.resumed += 1;
            state.step = step.map(|(thread, ends)| Stepping { thread, ends });
            debug.watch(&state);
        }
        was_stopped
    }

    /// Has a call start again from its first statement with the same
    /// arguments, where the program stops next, and drops the calls above it.
    /// What they did outside the program stays done. Answers the function's
    /// name, or why the call cannot start again.
    pub fn restart(&mut self, frame: FrameId) -> Result<String, String> {
        let debug = self.debug();
        let program = &debug.program;
        let (is_over, at) = {
            let state = debug.state();
            let halted = state.halted.as_ref();
            let halted = halted.filter(|_| state.resumed == frame.stops);
            let Some(Halted { stop, before, .. }) = halted else {
                return Err("no such frame; the program resumed".to_owned());
            };
            let at = At {
                step: debug.travel.step(),
                inside: before.is_none(),
            };
            let is_over = stop.reason == Reason::MainError && stop.thread == frame.thread;
            (is_over, at)
        };
        let waits = "this thread is inside a call into the runtime (waiting for input, an actor \
                     or a task), which cannot be unwound; restart it once it stops at a statement";
        if self.with(frame.thread, |_, wait| wait.is_some()) != Some(false) {
            return Err(waits.to_owned());
        }
        if is_over {
            return Err("`main` has returned, so its frame cannot run again".to_owned());
        }
        let found = self.frames(frame.thread, |_, shown, _| {
            let above = restart::above(program, shown, frame.at)?;
            Ok((above, shown[frame.at].frame(program, frame).name))
        });
        let (above, name) = found.unwrap_or_else(|| Err(waits.to_owned()))?;
        let depth = self.with(frame.thread, |run, _| run.stack.depth());
        let depth = depth.unwrap_or(0).saturating_sub(above);
        if !self.restart_thread(frame.thread, depth) {
            return Err(waits.to_owned());
        }
        debug.travel.records_restart(at, depth);
        self.resume(Some((frame.thread, Ends::Restarted)));
        Ok(name)
    }

    /// The calls that the statement of a frame makes and a step can go into,
    /// in the order it makes them. Only the innermost frame of the thread that
    /// stopped has any.
    pub fn targets(&self, frame: FrameId) -> Vec<StepTarget> {
        let program = &self.debug().program;
        let id = |at| TargetId {
            thread: frame.thread,
            at,
            stops: frame.stops,
        };
        let found = self.find_targets(frame).into_iter().enumerate();
        let targets = found.map(|(at, target)| StepTarget {
            id: id(at),
            pos: Position::of(program, target.pos),
            label: target.label,
        });
        targets.collect()
    }

    fn find_targets(&self, frame: FrameId) -> Vec<Target> {
        let debug = self.debug();
        let (is_stopped, skips_library) = {
            let state = debug.state();
            let halted = state.halted.as_ref();
            let is_it = |h: &Halted| h.stop.thread == frame.thread && h.point.is_some();
            (halted.is_some_and(is_it), state.skips_library)
        };
        if !is_stopped || frame.at != 0 {
            return Vec::new();
        }
        self.call(frame, |defined, (at, _), cells, point| {
            let looking = Looking {
                program: &debug.program,
                defined,
                skips_library,
                at,
                cells,
                point,
            };
            looking.targets()
        })
    }

    /// Looks at the run of a thread, and at what it waits for.
    fn with<T>(&self, thread: u32, look: impl FnOnce(&Run, Option<&Wait>) -> T) -> Option<T> {
        self.drive.world().schedule(|scheduler| {
            let (run, wait) = scheduler.runs().find(|(run, _)| is_thread(run, thread))?;
            Some(look(run, wait))
        })
    }

    /// The threads that are in a call of the program's.
    pub fn threads(&self) -> Vec<DebugThread> {
        let mut threads: Vec<DebugThread> = self.drive.world().schedule(|scheduler| {
            let live = scheduler.runs().filter(|(run, _)| run.stack.depth() > 0);
            let threads = live.filter_map(|(run, _)| run.own.thread.as_ref());
            let shown = threads.map(|thread| DebugThread {
                id: thread.id,
                name: thread.name.clone(),
            });
            shown.collect()
        });
        threads.sort_by_key(|thread| thread.id);
        threads
    }

    /// Looks at the frames of a thread of a stopped program.
    fn frames<T>(&self, thread: u32, look: impl FnOnce(&Run, &[Shown<'_>], u64) -> T) -> Option<T> {
        let debug = self.debug();
        let (point, stops) = {
            let state = debug.state();
            let Halted { stop, point, .. } = state.halted.as_ref()?;
            (point.filter(|_| stop.thread == thread), state.resumed)
        };
        self.with(thread, |run, wait| {
            let shown = shown(&debug.program, &run.stack, &doing(point, wait));
            look(run, &shown, stops)
        })
    }

    /// The stack of a thread of a stopped program, the innermost call first.
    pub fn stack(&self, thread: u32) -> Vec<StackFrame> {
        let program = &self.debug().program;
        let frames = self.frames(thread, |_, shown, stops| {
            let id = |at| FrameId { thread, at, stops };
            let frames = shown.iter().enumerate();
            frames.map(|(at, s)| s.frame(program, id(at))).collect()
        });
        frames.unwrap_or_default()
    }

    /// The names that a frame can read, in the order they were bound. A frame
    /// of a stop that is over has none.
    pub fn variables(&self, frame: FrameId) -> Vec<Variable> {
        let program = &self.debug().program;
        self.call(frame, |defined, (at, _), cells, point| {
            variables(program, defined, at.func, cells, point)
        })
    }

    /// What an [`Evaluator`](crate::Evaluator) calls a function with in a
    /// frame. A frame that has no names has none.
    pub fn standing(&self, frame: FrameId) -> Option<Standing> {
        let world = self.drive.world();
        let of = self.call(frame, |_, (_, scope), _, _| {
            vec![Standing::of(world, scope)]
        });
        of.into_iter().next()
    }

    /// Looks at a frame that is a Nomi call's, and of this stop.
    fn call<T>(
        &self,
        frame: FrameId,
        look: impl FnOnce(&Defined, (&Activation, Option<&Scope>), &[Option<Value>], Point) -> Vec<T>,
    ) -> Vec<T> {
        let debug = self.debug();
        let seen = self.frames(frame.thread, |_, shown, stops| match shown.get(frame.at) {
            Some(Shown::Call {
                at,
                cells,
                scope,
                point,
            }) if stops == frame.stops => {
                look(&debug.defined(at.func), (at, *scope), cells, *point)
            }
            _ => Vec::new(),
        });
        seen.unwrap_or_default()
    }

    /// The stages of the pipeline that a frame is in, or of the one it was in
    /// last. Each has its source as its name, and the value it gave. A lazy
    /// one has the elements it gave in its latest run.
    pub fn pipeline(&self, frame: FrameId) -> Vec<Variable> {
        let debug = self.debug();
        self.call(frame, |defined, (at, _), cells, point| {
            debug.pipeline(defined, at, cells, point)
        })
    }

    /// The value of a name, or of a field in it: `account.owner.name`. `None`
    /// for any other expression, which an
    /// [`Evaluator`](crate::Evaluator) answers.
    pub fn read(&self, frame: FrameId, path: &str) -> Option<Inspected> {
        read_path(&self.variables(frame), path).map(|(_, value)| value)
    }

    /// The calls of `io.capture` and `io.replay` that a frame is inside, the
    /// innermost first.
    pub fn captured(&self, frame: FrameId) -> Vec<Captured> {
        let program = &self.debug().program;
        let captured = self.frames(frame.thread, |run, shown, stops| {
            if stops != frame.stops || !matches!(shown.get(frame.at), Some(Shown::Call { .. })) {
                return Vec::new();
            }
            let calls = shown[..frame.at].iter();
            let above = calls.filter(|s| matches!(s, Shown::Call { .. })).count();
            // Down to the frame itself.
            let mut left = above + 1;
            let seen = run.stack.seen();
            // Those that a call above the frame made are not around it.
            let mut inner = Vec::new();
            let mut sites = Vec::new();
            for (i, frame) in seen.iter().enumerate() {
                match frame {
                    Seen::Nomi(..) => left = left.saturating_sub(1),
                    Seen::Native(op) => {
                        let Some(capture) = op.capture() else {
                            continue;
                        };
                        if left > 0 {
                            inner.push(capture);
                        }
                        // The library's own `capture` or `replay` is between.
                        let calls = seen[i..].iter().filter_map(|seen| match seen {
                            Seen::Nomi(at, ..) => Some(*at),
                            _ => None,
                        });
                        let site = calls.map(|at| Point::of(program, at).pos).nth(1);
                        sites.push((capture, site));
                    }
                    Seen::Walk => {}
                }
            }
            let open = run.own.captures.calls();
            let around = open.iter().rev();
            let around = around.filter(|(c, _)| !inner.iter().any(|i| Shared::ptr_eq(i, c)));
            let captured = around.map(|(capture, view)| {
                let site = sites.iter().find(|(c, _)| Shared::ptr_eq(c, capture));
                let site = site.and_then(|(_, site)| *site).filter(|pos| pos.line > 0);
                let site = site.map(|pos| Position::of(program, pos));
                let mut label = match view.replay {
                    Some(_) => "io.replay".to_owned(),
                    None => "io.capture".to_owned(),
                };
                if let Some(site) = &site {
                    label.push_str(&format!(" at {}:{}", site.file_name(), site.line));
                }
                let view = view.clone();
                Captured { label, site, view }
            });
            captured.collect()
        });
        captured.unwrap_or_default()
    }

    /// Lets time pass by a [`Clock::Moved`].
    pub fn advance(&mut self, time: Duration) {
        self.drive.advance(time);
    }

    /// Ends the program where it stands. Nothing that it deferred runs.
    pub fn stop(&mut self) {
        self.drive.stop();
    }

    /// How the run ended, once, when it is over and was not stopped.
    pub fn ran(&mut self) -> Option<Ran> {
        let outcome = self.drive.take()?;
        let output = std::mem::take(&mut *locked(&self.kept));
        Some(Ran { outcome, output })
    }
}

/// Forgets the stop of a run before the next one starts.
fn starts(debug: &Debug) {
    debug.change(|state| {
        state.halted = None;
        state.step = None;
        state.threads = 0;
        state.resumed += 1;
    });
}

fn driven(world: World, debuggee: Debuggee, clock: Clock) -> Arc<Drive<Outcome>> {
    let world = Arc::new(world);
    let line = MainLine::new(world.clone());
    match debuggee {
        Debuggee::Main => Drive::start(world, run_whole_program(line)),
        Debuggee::Tests {
            main,
            only,
            reports,
        } => {
            let ran = run_to_report(line, clock, main, only, reports);
            Drive::start(world, ran)
        }
    }
}

fn is_thread(run: &Run, thread: u32) -> bool {
    run.own.thread.as_ref().is_some_and(|t| t.id == thread)
}

/// What a name, or a path of fields from one, reads among `names`: that name,
/// and the value. `None` for any other expression.
pub fn read_path<'a>(names: &'a [Variable], path: &str) -> Option<(&'a Variable, Inspected)> {
    let mut parts = path.trim().split('.');
    if !parts.clone().all(is_name) {
        return None;
    }
    let first = parts.next()?;
    let mut named = names.iter().filter(|name| name.name == first);
    let name = named.find(|name| name.text.is_none())?;
    let value = parts.try_fold(name.value.clone(), |value, part| {
        // The parts of a Map are named by its keys.
        let parts = (value.type_name() != "Map").then(|| value.children(0, value.len()))?;
        let part = parts.into_iter().find(|child| child.name == part)?;
        Some(part.value)
    })?;
    Some((name, value))
}

fn is_name(text: &str) -> bool {
    let is_part = |c: char| c == '_' || c.is_ascii_alphanumeric();
    let named = text.strip_suffix('?').unwrap_or(text);
    named.starts_with(|c: char| c == '_' || c.is_ascii_lowercase()) && named.chars().all(is_part)
}

fn doing(stopped: Option<Point>, wait: Option<&Wait>) -> Doing<'_> {
    match (stopped, wait) {
        (Some(point), _) => Doing::Stopped(point),
        (None, Some(wait)) => Doing::Waits(wait),
        (None, None) => Doing::Later,
    }
}
