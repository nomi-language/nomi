//! One run of a program that is debugged.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::frames::{shown, variables, Doing, FrameId, Position, Shown, StackFrame, Variable};
use super::{Debug, Debugger, Ends, Halted, Reason, Stepping, Stop};
use crate::drive::{Drive, Pumped};
use crate::output::Output;
use crate::run::{run_whole_program, Outcome, Ran};
use crate::schedule::{Clock, MainLine};
use crate::suite::run_to_report;
use crate::task::{Run, Wait};
use crate::world::{locked, Host, World};

/// What of a program a session runs.
#[derive(Clone, Debug)]
pub enum Debuggee {
    Main,
    /// Its tests, after its `main` when that is set, and then their report.
    /// `only` names the ones to run.
    Tests {
        main: bool,
        only: Option<Vec<String>>,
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
    drive: Arc<Drive<Outcome>>,
    kept: Arc<Mutex<Output>>,
}

impl DebugSession {
    /// Starts the debugger's program, which may take `steps` steps. A
    /// statement is one more step than in a run without a debugger. None of it
    /// runs before the first pump.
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
        debug.change(|state| {
            state.halted = None;
            state.step = None;
            state.threads = 0;
            state.resumed += 1;
        });
        let mut world = World::new(debug.program.clone(), steps, clock.into(), host);
        world.debug = Some(debug.clone());
        let world = Arc::new(world);
        let line = MainLine::new(world.clone());
        let drive = match debuggee {
            Debuggee::Main => Drive::start(world, run_whole_program(line)),
            Debuggee::Tests { main, only } => {
                Drive::start(world, run_to_report(line, clock, main, only))
            }
        };
        DebugSession {
            debugger: debugger.clone(),
            drive,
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
        let pumped = self.drive.pump(quota);
        if let Pumped::Idle(_) = pumped {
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
    /// first of them where it does.
    fn pause_what_waits(&self) {
        let debug = self.debug();
        if !debug.state().pause {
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

    /// Lets a stopped program go on. It runs in the pumps after this.
    pub fn go_on(&mut self, how: Resume) {
        let depth = |thread| self.with(thread, |run, _| run.stack.depth());
        let step = match how {
            Resume::Continue => None,
            Resume::In(thread) => Some((thread, Ends::Anywhere)),
            Resume::Over(thread) => depth(thread).map(|at| (thread, Ends::Within(at))),
            Resume::Out(thread) => {
                depth(thread).map(|at| (thread, Ends::Within(at.saturating_sub(1))))
            }
        };
        let debug = self.debug();
        let mut state = debug.state();
        if state.halted.take().is_some() {
            state.resumed += 1;
            state.step = step.map(|(thread, ends)| Stepping { thread, ends });
            debug.watch(&state);
        }
    }

    /// Looks at the run of a thread, and at what it waits for.
    fn with<T>(&self, thread: u32, look: impl FnOnce(&Run, Option<&Wait>) -> T) -> Option<T> {
        self.drive.world().schedule(|scheduler| {
            let is_it = |run: &Run| run.own.thread.as_ref().is_some_and(|t| t.id == thread);
            let (run, wait) = scheduler.runs().find(|(run, _)| is_it(run))?;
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
    fn frames<T>(&self, thread: u32, look: impl FnOnce(&[Shown<'_>], u64) -> T) -> Option<T> {
        let debug = self.debug();
        let (point, stops) = {
            let state = debug.state();
            let Halted { stop, point } = state.halted.as_ref()?;
            (point.filter(|_| stop.thread == thread), state.resumed)
        };
        self.with(thread, |run, wait| {
            let shown = shown(&debug.program, &run.stack, &doing(point, wait));
            look(&shown, stops)
        })
    }

    /// The stack of a thread of a stopped program, the innermost call first.
    pub fn stack(&self, thread: u32) -> Vec<StackFrame> {
        let program = &self.debug().program;
        let frames = self.frames(thread, |shown, stops| {
            let id = |at| FrameId { thread, at, stops };
            let frames = shown.iter().enumerate();
            frames.map(|(at, s)| s.frame(program, id(at))).collect()
        });
        frames.unwrap_or_default()
    }

    /// The names that a frame can read, in the order they were bound. A frame
    /// of a stop that is over has none.
    pub fn variables(&self, frame: FrameId) -> Vec<Variable> {
        let debug = self.debug();
        let names = self.frames(frame.thread, |shown, stops| match shown.get(frame.at) {
            Some(Shown::Call { at, cells, point }) if stops == frame.stops => {
                let defined = debug.defined(at.func);
                variables(&debug.program, &defined, at.func, cells, *point)
            }
            _ => Vec::new(),
        });
        names.unwrap_or_default()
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

fn doing(stopped: Option<super::frames::Point>, wait: Option<&Wait>) -> Doing<'_> {
    match (stopped, wait) {
        (Some(point), _) => Doing::Stopped(point),
        (None, Some(wait)) => Doing::Waits(wait),
        (None, None) => Doing::Later,
    }
}
