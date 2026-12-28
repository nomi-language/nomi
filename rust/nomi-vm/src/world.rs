//! What every task of a program's run reaches and none owns.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use nomi_rt::{Halt, Handle, Record, Shared, Str, Value};

use crate::frame::{Deferred, WalkId};
use crate::once::Cell;
use crate::output::Output;
use crate::program::Program;
use crate::schedule::{Clock, Scheduler};
use crate::task::{Run, TaskScope, Wait, WaitId};

pub(crate) struct World<'p> {
    pub(crate) program: &'p Program,
    /// The module-level bindings, by their place among the program's.
    pub(crate) bindings: Vec<Cell>,
    output: Mutex<Output>,
    /// The application struct the boot answered.
    app: Mutex<Option<Shared<Record>>>,
    /// What the boot deferred, which runs when the program is over, the last
    /// first.
    boot_cleanup: Mutex<Vec<Deferred>>,
    /// The embedded files the run has named, each by its handle.
    embedded: Mutex<Vec<EmbeddedFile>>,
    /// How many walks have started.
    walks: AtomicU64,
    /// The scope the program's tasks run on, until it is over.
    scope: Mutex<Shared<TaskScope>>,
    pub(crate) scheduler: Mutex<Scheduler>,
}

/// One file of an `embed`, as the program was compiled with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EmbeddedFile {
    pub(crate) path: Str,
    pub(crate) size: i64,
    /// Its SHA-256.
    pub(crate) sum: Str,
}

/// Locks state that no holder of the lock leaves half changed, so what a
/// thread that panicked left there is still good.
pub(crate) fn locked<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<'p> World<'p> {
    pub(crate) fn new(program: &'p Program) -> World<'p> {
        World {
            program,
            bindings: (0..program.bindings()).map(|_| Cell::default()).collect(),
            output: Mutex::default(),
            app: Mutex::default(),
            boot_cleanup: Mutex::default(),
            embedded: Mutex::default(),
            walks: AtomicU64::new(0),
            scope: Mutex::new(Shared::new(TaskScope::program())),
            scheduler: Mutex::default(),
        }
    }

    pub(crate) fn output(&self) -> MutexGuard<'_, Output> {
        locked(&self.output)
    }

    pub(crate) fn app(&self) -> Option<Shared<Record>> {
        locked(&self.app).clone()
    }

    pub(crate) fn publish(&self, app: Option<Shared<Record>>) {
        *locked(&self.app) = app;
    }

    pub(crate) fn boot_cleanup(&self) -> MutexGuard<'_, Vec<Deferred>> {
        locked(&self.boot_cleanup)
    }

    pub(crate) fn scope(&self) -> Shared<TaskScope> {
        locked(&self.scope).clone()
    }

    /// The program's scope as a value.
    pub(crate) fn scope_value(&self) -> Value {
        Value::Handle(Handle::new(self.scope()))
    }

    /// Gives up every task there is, for the next program or test to start
    /// with none.
    pub(crate) fn abandon_tasks(&self) {
        let tasks = locked(&self.scheduler).clear();
        drop(tasks);
        for binding in &self.bindings {
            binding.abandon();
        }
        *locked(&self.scope) = Shared::new(TaskScope::program());
    }

    /// Reports the failure of work that nothing waits for (`ReportFailure` in
    /// rt/programscope.go). No capture takes it.
    pub(crate) fn report(&self, what: &str, panicked: bool, message: &str) {
        let how = if panicked { "panicked" } else { "trapped" };
        let text = format!("nomi: {what} {how}: {message}\n");
        self.output().stderr.push_str(&text);
    }

    pub(crate) fn set_clock(&self, clock: Clock) {
        locked(&self.scheduler).set_clock(clock);
    }

    /// The program's time, in nanoseconds.
    pub(crate) fn now(&self) -> u64 {
        locked(&self.scheduler).now()
    }

    pub(crate) fn number_task(&self) -> u64 {
        locked(&self.scheduler).number()
    }

    /// Queues a run behind those that can go on.
    pub(crate) fn queue(&self, run: Box<Run>) {
        locked(&self.scheduler).queue(run);
    }

    /// Puts a run into what it waits for.
    pub(crate) fn park(&self, run: Box<Run>, wait: Wait) {
        let event = wait.event.clone();
        let stop = wait.stop.clone();
        let id = locked(&self.scheduler).park(run, wait);
        // One that has happened meanwhile wakes nothing by itself.
        if !event.is_none_or(|event| event.list(id)) {
            self.wake(id, Ok(Value::Bool(true)));
        }
        if !stop.is_none_or(|token| token.canceled.list(id)) {
            self.wake(id, Err(Halt::Canceled));
        }
    }

    /// Ends a wait, unless something else has.
    pub(crate) fn wake(&self, id: WaitId, with: Result<Value, Halt>) {
        let Some((run, wait)) = locked(&self.scheduler).unpark(id, with) else {
            return;
        };
        if let Some(event) = &wait.event {
            event.unlist(id);
        }
        if let Some(token) = &wait.stop {
            token.canceled.unlist(id);
        }
        self.queue(run);
    }

    /// A name no other walk of the run has.
    pub(crate) fn walk(&self) -> WalkId {
        self.walks.fetch_add(1, Ordering::Relaxed)
    }

    /// The handle of an embedded file: its place among those the run has
    /// named (rt/embedded.go).
    pub(crate) fn embed(&self, file: EmbeddedFile) -> usize {
        let mut embedded = locked(&self.embedded);
        let known = embedded.iter().position(|f| *f == file);
        known.unwrap_or_else(|| {
            embedded.push(file);
            embedded.len() - 1
        })
    }
}
