//! What takes a program from its start to its end.
//!
//! A program's life is a [`Script`]: Rust code that has the program's main
//! line make one call after another (`run.rs`, `suite.rs`). It waits for the
//! answer of each, and [`Drive::pump`] runs tasks until there is one. A pump
//! never waits for time to pass. It says that nothing can run, and whoever
//! drives the program comes back when something can: a page from a timer of
//! its own, and [`Drive::finish`] after a rest. By the machine's clock
//! several threads do that at once, and each pump takes runs from the one
//! queue.

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use nomi_rt::{Halt, Shared, Value};

use crate::machine::Stopped;
use crate::schedule::{Alarm, Held, Pick, Scheduler, Stop};
use crate::task::{Ended, Own, Run};
use crate::world::{locked, World};

/// What a pump came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pumped {
    /// The program is over, or was stopped.
    Over,
    /// The steps are used, and there may be more to run.
    Quota,
    /// Nothing can run before this much of the program's time has passed.
    /// With `None` no time will help: only something outside the program can
    /// end what it waits for, such as the signal that stops a program whose
    /// actors serve until then.
    Idle(Option<Duration>),
}

pub(crate) type Script<T> = Pin<Box<dyn Future<Output = T> + Send>>;

pub(crate) struct Drive<T> {
    world: Shared<World>,
    /// `None` when it is over, or nothing is asked of the program.
    script: Mutex<Option<Script<T>>>,
    came_to: Mutex<Option<T>>,
}

/// What a worker's own calls have, as much as the first thread of a process
/// has on macOS and Linux.
const STACK: usize = 8 << 20;

impl<T: Send + 'static> Drive<T> {
    /// Starts a script, whose main line runs in `world`.
    pub(crate) fn start(
        world: Shared<World>,
        script: impl Future<Output = T> + Send + 'static,
    ) -> Shared<Drive<T>> {
        let drive = Drive::standing(world);
        drive.ask(script);
        drive
    }

    /// The drive of a program that nothing is asked of yet.
    pub(crate) fn standing(world: Shared<World>) -> Shared<Drive<T>> {
        world.is_shared_as(&world);
        let drive = Drive {
            world,
            script: Mutex::default(),
            came_to: Mutex::default(),
        };
        drive.stands();
        Shared::new(drive)
    }

    /// Lets the tasks that are left go on, with no script.
    pub(crate) fn stands(&self) {
        self.world.schedule(Scheduler::begin);
    }

    /// Starts a script when there is none.
    pub(crate) fn ask(&self, script: impl Future<Output = T> + Send + 'static) {
        *locked(&self.script) = Some(Box::pin(script));
        let mut held = None;
        self.go_on(&mut held);
        self.world
            .schedule(|scheduler| scheduler.release(&mut held));
    }

    /// Has the script take what its call answered, and make the next. The
    /// worker that does it is busy.
    fn go_on(&self, held: &mut Held) {
        let mut script = locked(&self.script);
        let Some(waits) = script.as_mut() else {
            return;
        };
        self.world.schedule(|scheduler| scheduler.hold(held));
        // It waits for nothing but an answer, after which this is called.
        let mut nobody = Context::from_waker(Waker::noop());
        if let Poll::Ready(came_to) = waits.as_mut().poll(&mut nobody) {
            *locked(&self.came_to) = Some(came_to);
            *script = None;
            self.world.end();
        }
        // The script may have given up every run, and then this is the one
        // worker that is busy.
        *held = Some(self.world.era());
    }

    pub(crate) fn world(&self) -> &World {
        &self.world
    }

    /// What the script came to, once.
    pub(crate) fn take(&self) -> Option<T> {
        locked(&self.came_to).take()
    }

    /// Lets nothing of the program run again.
    pub(crate) fn stop(&self) {
        *locked(&self.script) = None;
        self.world.abandon_tasks();
        self.world.end();
    }

    /// Moves a clock that only this moves.
    pub(crate) fn advance(&self, time: Duration) {
        self.world.schedule(|scheduler| scheduler.advance(time));
    }

    /// Runs what can run, for at most `quota` steps.
    pub(crate) fn pump(self: &Shared<Self>, quota: u64) -> Pumped {
        let world = &*self.world;
        let mut held = None;
        let mut left = quota;
        let came = loop {
            if let Some(call) = nomi_host::pending_wasm() {
                // While it runs, the program goes on below it.
                world.schedule(|scheduler| scheduler.release(&mut held));
                let drive = self.clone();
                call.run(move || drive.goes_on());
                continue;
            }
            let mut stood = Vec::new();
            let (picked, starts) = world.schedule(|scheduler| {
                let picked = scheduler.pick(&mut held, left);
                if let Pick::OverTime = picked {
                    stood = scheduler.main_stack(&world.program);
                }
                let mut starts = false;
                if let Pick::Run(..) = picked {
                    world.call(scheduler);
                    starts = scheduler.wants_thread();
                    if starts {
                        scheduler.threads.starts();
                    }
                }
                (picked, starts)
            });
            if starts {
                self.work_on_a_thread();
            }
            match picked {
                Pick::Run(run, quota) => {
                    // A wait that is over at once takes no step.
                    left = left.saturating_sub(self.turn(run, quota, &mut held).max(1));
                }
                Pick::Alarm(id, Alarm::Wake) => world.wake(id, Ok(Value::Bool(false))),
                Pick::Alarm(_, Alarm::Put(queue, value)) => queue.push(world, value, false),
                Pick::OverBudget => self.fail(held, Stop::OverBudget, &mut held),
                Pick::OverTime => self.fail(held, Stop::OverTime(stood), &mut held),
                Pick::Cancel => world.stopper.stop(),
                Pick::Quota => break Pumped::Quota,
                Pick::Later(time) => break Pumped::Idle(time),
                Pick::Over => break Pumped::Over,
                // Only what is asked of it next would go on.
                Pick::Stuck if locked(&self.script).is_none() => break Pumped::Idle(None),
                Pick::Stuck => {
                    let waits = world.schedule(|scheduler| scheduler.may_end_from_outside());
                    if waits.iter().any(|wait| wait.ends_from_outside()) {
                        break Pumped::Idle(None);
                    }
                    if !world.report_deadlock() {
                        let what = "the main line is neither queued nor waits";
                        self.fail(held, Stop::Halt(Halt::malformed(what)), &mut held);
                    }
                }
            }
        };
        world.schedule(|scheduler| scheduler.release(&mut held));
        came
    }

    /// Runs what can run for a while, or waits for a time to come. Answers
    /// false when neither can be.
    fn goes_on(self: &Shared<Self>) -> bool {
        const WHILE: u64 = 10_000;
        match self.pump(WHILE) {
            Pumped::Over => false,
            Pumped::Quota => true,
            Pumped::Idle(_) => {
                let has_time = self.world.schedule(|scheduler| scheduler.next_time());
                has_time.map(|_| self.world.rest()).is_some()
            }
        }
    }

    /// Goes on with a run until it waits, ends or has had this many steps.
    /// Answers how many it took.
    fn turn(&self, mut run: Box<Run>, quota: u64, held: &mut Held) -> u64 {
        let world = &*self.world;
        let (stopped, taken) = run.slice(world, quota);
        world.schedule(|scheduler| scheduler.took(&mut run, quota, taken));
        match stopped {
            Stopped::Quota(due) => {
                run.due = due;
                let late = world.schedule(|scheduler| scheduler.requeue(run));
                drop(late);
            }
            Stopped::Halted(due) => {
                run.due = due;
                let late = world.schedule(|scheduler| scheduler.halt(run));
                drop(late);
                // Nothing runs until the debugger lets it.
                return u64::MAX;
            }
            Stopped::Parked(wait) => world.park(run, wait),
            Stopped::Ended(ended) => {
                if let (Some(debug), Some(thread)) = (&world.debug, &run.own.thread) {
                    debug.ends(thread);
                }
                #[cfg(test)]
                assert_eq!(run.stack.len(), 0, "frames are left");
                self.end(*run, ended, held);
            }
        }
        taken
    }

    fn end(&self, run: Run, ended: Result<Value, Halt>, held: &mut Held) {
        let world = &*self.world;
        if run.era != world.era() {
            return;
        }
        if let Err(halt @ (Halt::Unsupported(_) | Halt::Malformed(_))) = ended {
            // The engine cannot go on, whichever task it met this in.
            return self.fail(Some(run.era), Stop::Halt(halt), held);
        }
        let Some(member) = run.member_of else {
            let ended = ended.map_err(|halt| Stop::of_main(world, halt));
            world.answer_main(run.era, Some(run.task), ended, run.own);
            return self.go_on(held);
        };
        let ended = match ended {
            Ok(value) => Ended::Completed(value),
            Err(Halt::Fault(fault)) => Ended::Failed(fault.to_string()),
            Err(_) => Ended::Canceled,
        };
        member.end(world, &run.task, ended);
    }

    /// Ends the call that the main line of this era made, since the engine
    /// cannot go on with it. Another worker may have ended it before, and the
    /// next test may run by now.
    fn fail(&self, era: Held, stop: Stop, held: &mut Held) {
        if let Some(era) = era {
            self.world.answer_main(era, None, Err(stop), Own::default());
        }
        self.go_on(held);
    }

    /// Runs the program to its end, on this thread, or by the machine's clock
    /// on as many as `workers` of its own. This one then only waits, so a task
    /// that reads the program's input does not hold up the end.
    pub(crate) fn finish(self: &Shared<Self>, workers: usize) {
        // A signal could not stop a program whose one thread reads its input.
        if workers > 1 || self.world.stops_on_signals {
            self.world
                .schedule(|scheduler| scheduler.threads.starts_first(workers));
            if self.work_on_a_thread() {
                self.world.wait_for_end();
                return self.world.hush();
            }
        }
        self.work();
    }

    fn work(self: &Shared<Self>) {
        while self.pump(u64::MAX) != Pumped::Over {
            self.world.rest();
        }
    }

    /// Starts a worker, which is counted already. A system that has no thread
    /// for it goes on with those there are.
    fn work_on_a_thread(self: &Shared<Self>) -> bool {
        /// Says that the thread is gone, and ends the program when it broke
        /// down, which nothing else would.
        struct Leaves<'a>(&'a World);
        impl Drop for Leaves<'_> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    self.0.end();
                }
                self.0.leave();
            }
        }
        let drive = self.clone();
        let thread = std::thread::Builder::new().stack_size(STACK);
        let started = thread.spawn(move || {
            let _leaves = Leaves(&drive.world);
            drive
                .world
                .schedule(|scheduler| scheduler.threads.has_started());
            drive.world.rest();
            drive.work();
        });
        if started.is_err() {
            self.world
                .schedule(|scheduler| scheduler.threads.has_not_started());
        }
        started.is_ok()
    }
}

#[cfg(test)]
mod tests;
