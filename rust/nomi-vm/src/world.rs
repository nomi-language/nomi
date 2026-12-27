//! What every task of a program's run reaches and none owns.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use nomi_rt::{Handle, Record, Shared, Str, Value};

use crate::frame::{Deferred, WalkId};
use crate::once::Cell;
use crate::output::Output;
use crate::program::Program;
use crate::task::ProgramScope;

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
    /// The scope the program's tasks run on.
    pub(crate) scope: Value,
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
            scope: Value::Handle(Handle::new(Shared::new(ProgramScope))),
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
