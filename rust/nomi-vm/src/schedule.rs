//! Who runs next. One worker takes the run at the head of the queue, goes on
//! with it for a slice of steps, and hears why it stopped.
//!
//! A run that waits is not in the queue. The scheduler holds it by a number,
//! and what it waits for holds the number: an event, the token that cancels
//! it, the timers. The first of them to come takes the run back to the end of
//! the queue, and the others find nothing under the number.
//!
//! So tasks take turns in the order they started and were woken. A program
//! must not rely on that, and the Go engine gives it no order at all.
//!
//! A timer can also put a value on a queue, which no run waits for as such.
//!
//! When nothing is queued, time passes until the next timer. With no timer
//! either, every task waits for another, and the main line is told so
//! (rt/deadlock.go).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nomi_image::{FuncId, Pos};
use nomi_rt::{Fault, Halt, Shared, Value};

use crate::frame::Ready;
use crate::machine::Stopped;
use crate::native::{Cx, Native, Next};
use crate::program::Program;
use crate::queue::Queue;
use crate::served::ConcurrentScope;
use crate::task::{Due, Ended, Own, Run, Task, Wait, WaitId, What, Who};
use crate::world::{locked, World};

/// How many steps a run takes before the next one has its turn.
const SLICE: u64 = 1_000;

/// How long a program that is over lets its tasks go on, and how long the
/// canceled ones then have to end (rt/programscope.go).
const SHUTDOWN: u64 = 5_000_000_000;
const UNWINDING: u64 = 1_000_000_000;

/// The clock a program runs by.
#[derive(Clone, Copy, Debug)]
pub enum Clock {
    /// The machine's.
    Real,
    /// One that stands still while anything can run, and then goes straight
    /// to the time that something waits for.
    Virtual,
}

#[derive(Default)]
pub(crate) struct Scheduler {
    ready: VecDeque<Box<Run>>,
    parked: BTreeMap<WaitId, (Box<Run>, Wait)>,
    /// What happens at a time. Two at one time happen in the order they were
    /// set.
    timers: BTreeMap<(u64, WaitId), Alarm>,
    /// The last number given to a wait or a timer.
    waits: WaitId,
    tasks: u64,
    time: Time,
}

enum Alarm {
    /// The wait of the same number is over.
    Wake,
    Put(Shared<Queue>, Value),
}

enum Time {
    Real(Instant),
    /// Nanoseconds since the start.
    Virtual(u64),
}

impl Default for Time {
    fn default() -> Time {
        Time::Virtual(0)
    }
}

impl Scheduler {
    pub(crate) fn set_clock(&mut self, clock: Clock) {
        self.time = match clock {
            Clock::Real => Time::Real(Instant::now()),
            Clock::Virtual => Time::Virtual(0),
        };
    }

    pub(crate) fn now(&self) -> u64 {
        match self.time {
            Time::Real(start) => u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX),
            Time::Virtual(now) => now,
        }
    }

    /// The number of the next task to start.
    pub(crate) fn number(&mut self) -> u64 {
        self.tasks += 1;
        self.tasks
    }

    pub(crate) fn queue(&mut self, run: Box<Run>) {
        self.ready.push_back(run);
    }

    pub(crate) fn park(&mut self, run: Box<Run>, wait: Wait) -> WaitId {
        self.waits += 1;
        if let Some(until) = wait.until {
            self.timers.insert((until, self.waits), Alarm::Wake);
        }
        self.parked.insert(self.waits, (run, wait));
        self.waits
    }

    pub(crate) fn put_after(&mut self, delay: u64, queue: Shared<Queue>, value: Value) {
        self.waits += 1;
        let time = self.now().saturating_add(delay);
        self.timers
            .insert((time, self.waits), Alarm::Put(queue, value));
    }

    pub(crate) fn unpark(
        &mut self,
        id: WaitId,
        with: Result<Value, Halt>,
    ) -> Option<(Box<Run>, Wait)> {
        let (mut run, wait) = self.parked.remove(&id)?;
        if let Some(until) = wait.until {
            self.timers.remove(&(until, id));
        }
        run.due = Due::Woken(with);
        Some((run, wait))
    }

    /// Forgets every run, and answers them for the caller to free.
    pub(crate) fn clear(&mut self) -> impl Sized {
        (
            std::mem::take(&mut self.timers),
            std::mem::take(&mut self.ready),
            std::mem::take(&mut self.parked),
        )
    }

    /// The next timer whose time has come. Virtual time passes when nothing
    /// is queued.
    fn over(&mut self) -> Option<(WaitId, Alarm)> {
        let (&(until, _), _) = self.timers.first_key_value()?;
        if let (Time::Virtual(now), true) = (&mut self.time, self.ready.is_empty()) {
            *now = until.max(*now);
        }
        if until > self.now() {
            return None;
        }
        let ((_, id), alarm) = self.timers.pop_first()?;
        Some((id, alarm))
    }

    /// How long until something can run, when nothing is queued.
    fn until_next(&self) -> Option<Duration> {
        let (&(until, _), _) = self.timers.first_key_value()?;
        Some(Duration::from_nanos(until.saturating_sub(self.now())))
    }

    /// What the program's tasks wait for, when its end could still come from
    /// outside. A virtual clock has no outside, and a test that nothing in it
    /// can end has failed.
    fn may_end_from_outside(&self) -> Vec<Wait> {
        let mut parked = self.parked.values();
        let on = match self.time {
            Time::Real(_) if !parked.any(|(run, _)| matches!(run.task.who, Who::Test)) => {
                self.parked.values()
            }
            _ => return Vec::new(),
        };
        on.map(|(_, wait)| wait.clone()).collect()
    }

    /// What each task waits for, when they all wait for each other
    /// (`reportLocked` in rt/deadlock.go).
    fn deadlock(&self, program: &Program) -> String {
        let mut waits: Vec<_> = self.parked.values().collect();
        waits.sort_by_key(|(run, _)| run.task.id);
        let mut report = "every task is waiting, so none can run again:".to_owned();
        for (run, wait) in waits {
            let who = match run.task.who {
                Who::Main => "main".to_owned(),
                Who::Test => "the test".to_owned(),
                Who::Spawned { at, background } => {
                    let kind = if background {
                        "background task"
                    } else {
                        "task"
                    };
                    format!("the {kind} spawned at {}", place(program, at))
                }
            };
            let line = format!("\n  {who} {}", wait.what.text());
            report.push_str(&line);
            if wait.what.has_place() {
                report.push_str(&format!(" at {}", place(program, wait.at)));
            }
        }
        report
    }
}

/// A place as a message names it: the file, from the working directory when it
/// is in there, and the line (`DisplayPath` in rt/trap.go).
pub(crate) fn place(program: &Program, at: Pos) -> String {
    let file = &**program.str(at.file);
    let below = std::env::current_dir().ok().and_then(|dir| {
        let path = std::path::Path::new(file).strip_prefix(dir).ok()?;
        path.to_str().map(str::to_owned)
    });
    format!("{}:{}", below.as_deref().unwrap_or(file), at.line)
}

/// Why a call did not answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Halt(Halt),
    /// The program took more steps than it was allowed.
    OverBudget,
    /// The main line was not over by its deadline.
    OverTime,
}

/// One run of a program: the calls its start and its end are made of, one
/// after another, and the tasks they start.
pub(crate) struct MainLine<'p> {
    pub(crate) world: World<'p>,
    /// What each call takes up from the one before it.
    pub(crate) own: Own,
    task: Shared<Task>,
    /// How many steps the program's tasks may still take together.
    steps_left: u64,
    /// When a call that is still going stops.
    pub(crate) deadline: Option<Instant>,
}

fn main_task(who: Who) -> Shared<Task> {
    Shared::new(Task::new(0, who, Shared::default()))
}

impl<'p> MainLine<'p> {
    /// A run by a virtual clock.
    pub(crate) fn new(program: &'p Program, steps: u64) -> MainLine<'p> {
        MainLine {
            world: World::new(program),
            own: Own::default(),
            task: main_task(Who::Main),
            steps_left: steps,
            deadline: None,
        }
    }

    pub(crate) fn start_test(&mut self, clock: Clock) {
        self.world.abandon_tasks();
        self.world.set_clock(clock);
        self.task = main_task(Who::Test);
    }

    /// Runs a function to its answer.
    pub(crate) fn call(&mut self, func: FuncId, args: Vec<Value>) -> Result<Value, Stop> {
        self.finish(Ready::Nomi(func.into(), args))
    }

    /// Runs a call to its answer, and meanwhile every task that can run.
    pub(crate) fn finish(&mut self, call: Ready) -> Result<Value, Stop> {
        let world = &self.world;
        world.queue(Box::new(Run {
            task: self.task.clone(),
            member_of: None,
            stack: Default::default(),
            own: std::mem::take(&mut self.own),
            due: Due::Start(call),
        }));
        loop {
            let mut run = next(world, self.deadline)?;
            if self.steps_left == 0 {
                return Err(Stop::OverBudget);
            }
            let (stopped, taken) = run.slice(world, SLICE.min(self.steps_left));
            self.steps_left -= taken;
            let ended = match stopped {
                Stopped::Quota(due) => {
                    run.due = due;
                    world.queue(run);
                    continue;
                }
                Stopped::Parked(wait) => {
                    world.park(run, wait);
                    continue;
                }
                Stopped::Ended(ended) => ended,
            };
            #[cfg(test)]
            assert_eq!(run.stack.len(), 0, "frames are left");
            if let Err(halt @ (Halt::Unsupported(_) | Halt::Malformed(_))) = ended {
                return Err(Stop::Halt(halt));
            }
            let Some(member) = run.member_of else {
                self.own = run.own;
                return ended.map_err(|halt| {
                    Stop::Halt(match halt {
                        // Nothing cancels a main line (`raiseCanceled` in
                        // rt/concurrent.go).
                        Halt::Canceled => Halt::Fault(Fault::new(
                            "concurrent: cancellation reached a frame with no task to unwind",
                        )),
                        halt => halt,
                    })
                });
            };
            let ended = match ended {
                Ok(value) => Ended::Completed(value),
                Err(Halt::Fault(fault)) => Ended::Failed(fault.to_string()),
                Err(_) => Ended::Canceled,
            };
            member.end(world, &run.task, ended);
        }
    }

    /// Shuts the program's scope down (`DrainProgram` in rt/programscope.go).
    /// A task that has not ended even so never runs again.
    pub(crate) fn drain(&mut self) -> Result<(), Stop> {
        let drain: crate::intrinsics::Intrinsic = Arc::new(|cx, _, _| {
            let scope = cx.world.scope();
            if let Some(draining) = scope.on.draining() {
                draining.happen(cx.world);
            }
            scope.on.close_streams(cx.world);
            cx.start(Drain {
                scope,
                phase: Phase::Finishing,
                until: cx.world.now().saturating_add(SHUTDOWN),
            })
        });
        self.finish(Ready::Native(drain, Pos::default(), Vec::new()))?;
        self.world.abandon_tasks();
        Ok(())
    }
}

/// The next run to go on, unless the deadline comes first. There is one while
/// the main line is queued or waits, since it is told when nothing can end its
/// wait.
fn next(world: &World<'_>, deadline: Option<Instant>) -> Result<Box<Run>, Stop> {
    loop {
        let left = deadline.map(|at| at.saturating_duration_since(Instant::now()));
        if left.is_some_and(|left| left.is_zero()) {
            return Err(Stop::OverTime);
        }
        let mut scheduler = locked(&world.scheduler);
        if let Some((id, alarm)) = scheduler.over() {
            drop(scheduler);
            match alarm {
                Alarm::Wake => world.wake(id, Ok(Value::Bool(false))),
                Alarm::Put(queue, value) => queue.push(world, value, false),
            }
            continue;
        }
        if let Some(run) = scheduler.ready.pop_front() {
            return Ok(run);
        }
        if let Some(rest) = scheduler.until_next() {
            drop(scheduler);
            std::thread::sleep(left.map_or(rest, |left| rest.min(left)));
            continue;
        }
        let waits = scheduler.may_end_from_outside();
        drop(scheduler);
        if waits.iter().any(Wait::ends_from_outside) {
            // The program goes on until its process is stopped.
            std::thread::park();
            continue;
        }
        let scheduler = locked(&world.scheduler);
        let report = scheduler.deadlock(world.program);
        let mut parked = scheduler.parked.iter();
        let main = parked.find(|(_, (run, _))| run.task.is_main());
        let main = main.map(|(&id, _)| id);
        drop(scheduler);
        let Some(main) = main else {
            let what = "the main line is neither queued nor waits";
            return Err(Stop::Halt(Halt::malformed(what)));
        };
        world.wake(main, Err(Halt::Fault(Fault::new(report))));
    }
}

/// The end of a program's scope in progress.
struct Drain {
    scope: Shared<ConcurrentScope>,
    phase: Phase,
    /// When the next phase begins, whatever has not ended.
    until: u64,
}

enum Phase {
    /// The tasks go on, all but the actors, which serve them.
    Finishing,
    /// Those that were left are canceled.
    Unwinding,
    /// The actors close one after another. This one has.
    Closing(Shared<Task>),
    /// The actors that were left are canceled.
    Leaving(Vec<Shared<Task>>),
}

impl Native for Drain {
    fn resume(&mut self, cx: &mut Cx<'_>, _: Option<Value>) -> Result<Next, Halt> {
        let (world, on) = (cx.world, &self.scope.on);
        let running = |task: &&Shared<Task>| task.outcome().is_none();
        loop {
            let now = world.now();
            let left = match &self.phase {
                Phase::Finishing | Phase::Unwinding => on.live.idle(),
                Phase::Closing(task) => Some(task).filter(running).map(|t| t.ended.clone()),
                Phase::Leaving(tasks) => tasks.iter().find(running).map(|t| t.ended.clone()),
            };
            if let (Some(left), true) = (&left, now < self.until) {
                let mut wait = Wait::of(left.clone(), What::Flush, Pos::default());
                wait.until = Some(self.until);
                return Ok(wait.ask());
            }
            let next = match &self.phase {
                Phase::Finishing => {
                    on.token.cancel(world);
                    self.until = now.saturating_add(UNWINDING);
                    Some(Phase::Unwinding)
                }
                Phase::Closing(_) if left.is_some() => {
                    self.until = now.saturating_add(UNWINDING);
                    Some(Phase::Leaving(on.give_up(world)))
                }
                Phase::Unwinding => {
                    self.until = now.saturating_add(SHUTDOWN);
                    on.close_next(world).map(Phase::Closing)
                }
                Phase::Closing(_) => on.close_next(world).map(Phase::Closing),
                Phase::Leaving(_) => None,
            };
            match next {
                Some(next) => self.phase = next,
                None => return Ok(Next::Done(Value::Unit)),
            }
        }
    }
}
