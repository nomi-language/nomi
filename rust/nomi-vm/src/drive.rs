//! What takes a program from its start to its end.
//!
//! A program's life is a [`Script`]: Rust code that has the program's main
//! line make one call after another (`run.rs`, `suite.rs`). It waits for the
//! answer of each, and [`Drive::pump`] runs tasks until there is one. A pump
//! never waits for time to pass. It says that nothing can run, and whoever
//! drives the program comes back when something can: a page from a timer of
//! its own, and [`Drive::finish`] after a sleep.

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use nomi_rt::{Halt, Shared};

use crate::machine::Stopped;
use crate::schedule::{Alarm, Pick, Stop};
use crate::task::Ended;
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
    /// `None` when it is over.
    script: Mutex<Option<Script<T>>>,
    came_to: Mutex<Option<T>>,
}

impl<T> Drive<T> {
    /// Starts a script, whose main line runs in `world`.
    pub(crate) fn start(
        world: Shared<World>,
        script: impl Future<Output = T> + Send + 'static,
    ) -> Drive<T> {
        let drive = Drive {
            world,
            script: Mutex::new(Some(Box::pin(script))),
            came_to: Mutex::default(),
        };
        drive.go_on();
        drive
    }

    /// Has the script take what its call answered, and make the next.
    fn go_on(&self) {
        let mut script = locked(&self.script);
        let Some(waits) = script.as_mut() else {
            return;
        };
        // It waits for nothing but an answer, after which this is called.
        let mut nobody = Context::from_waker(Waker::noop());
        if let Poll::Ready(came_to) = waits.as_mut().poll(&mut nobody) {
            *locked(&self.came_to) = Some(came_to);
            *script = None;
        }
    }

    fn is_over(&self) -> bool {
        locked(&self.script).is_none()
    }

    /// What the script came to, once.
    pub(crate) fn take(&self) -> Option<T> {
        locked(&self.came_to).take()
    }

    /// Lets nothing of the program run again.
    pub(crate) fn stop(&self) {
        *locked(&self.script) = None;
        self.world.abandon_tasks();
    }

    /// Moves a clock that only this moves.
    pub(crate) fn advance(&self, time: Duration) {
        locked(&self.world.scheduler).advance(time);
    }

    /// Runs what can run, for at most `quota` steps.
    pub(crate) fn pump(&self, quota: u64) -> Pumped {
        let world = &*self.world;
        let mut left = quota;
        while !self.is_over() {
            if left == 0 {
                return Pumped::Quota;
            }
            let picked = locked(&world.scheduler).pick(left);
            match picked {
                Pick::Run(mut run, quota) => {
                    let (stopped, taken) = run.slice(world, quota);
                    locked(&world.scheduler).took(&mut run, quota, taken);
                    // A wait that is over at once takes no step.
                    left = left.saturating_sub(taken.max(1));
                    match stopped {
                        Stopped::Quota(due) => {
                            run.due = due;
                            locked(&world.scheduler).requeue(run);
                        }
                        Stopped::Parked(wait) => world.park(run, wait),
                        Stopped::Ended(ended) => {
                            #[cfg(test)]
                            assert_eq!(run.stack.len(), 0, "frames are left");
                            self.end(run, ended);
                        }
                    }
                }
                Pick::Alarm(id, Alarm::Wake) => world.wake(id, Ok(nomi_rt::Value::Bool(false))),
                Pick::Alarm(_, Alarm::Put(queue, value)) => queue.push(world, value, false),
                Pick::OverBudget => {
                    world.answer_main(Err(Stop::OverBudget), Default::default());
                    self.go_on();
                }
                Pick::Later(time) => return Pumped::Idle(Some(time)),
                Pick::Never => {
                    let waits = locked(&world.scheduler).may_end_from_outside();
                    if waits.iter().any(|wait| wait.ends_from_outside()) {
                        return Pumped::Idle(None);
                    }
                    if !world.report_deadlock() {
                        let what = "the main line is neither queued nor waits";
                        let halt = Halt::malformed(what);
                        world.answer_main(Err(Stop::Halt(halt)), Default::default());
                        self.go_on();
                    }
                }
            }
        }
        Pumped::Over
    }

    fn end(&self, run: Box<crate::task::Run>, ended: Result<nomi_rt::Value, Halt>) {
        let world = &*self.world;
        let ended = match (ended, &run.member_of) {
            // The engine cannot go on, whichever task it met this in.
            (Err(halt @ (Halt::Unsupported(_) | Halt::Malformed(_))), _) => {
                world.answer_main(Err(Stop::Halt(halt)), Default::default());
                return self.go_on();
            }
            (ended, None) => {
                world.answer_main(ended.map_err(Stop::of_main), run.own);
                return self.go_on();
            }
            (Ok(value), _) => Ended::Completed(value),
            (Err(Halt::Fault(fault)), _) => Ended::Failed(fault.to_string()),
            (Err(_), _) => Ended::Canceled,
        };
        if let Some(member) = &run.member_of {
            member.end(world, &run.task, ended);
        }
    }

    /// Runs the program to its end.
    pub(crate) fn finish(&self) {
        loop {
            match self.pump(u64::MAX) {
                Pumped::Over => return,
                Pumped::Quota => {}
                Pumped::Idle(Some(time)) => std::thread::sleep(time),
                // The program goes on until its process is stopped.
                Pumped::Idle(None) => std::thread::park(),
            }
        }
    }
}

#[cfg(test)]
mod tests;
