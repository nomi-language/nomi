//! A run: everything one task holds between two steps, which whoever has it
//! can go on with.

use nomi_rt::Opaque;

use crate::assertion::Verdict;
use crate::capture::Captures;
use crate::frame::{Ready, Stack};

/// The scope a program's tasks run on.
pub(crate) struct ProgramScope;

impl Opaque for ProgramScope {
    fn type_name(&self) -> &str {
        "concurrency.ConcurrentScope"
    }
}

/// Work in progress. It is owned by whatever it waits in and by the worker
/// that runs it, never by two, and it holds nothing of the thread it ran on.
pub(crate) struct Run {
    pub(crate) stack: Stack,
    pub(crate) own: Own,
    /// The call it starts with, until it has started.
    pub(crate) first: Option<Ready>,
}

/// What a run holds beside its frames, which native code reaches.
#[derive(Default)]
pub(crate) struct Own {
    /// Why a test's body ends early, on its way to what started the body.
    pub(crate) verdict: Option<Verdict>,
    pub(crate) captures: Captures,
    /// The module-level bindings being computed that led here, the last one
    /// innermost. One of them read again depends on itself.
    pub(crate) forcing: Vec<usize>,
}

impl Run {
    pub(crate) fn new(own: Own, first: Ready) -> Run {
        Run {
            stack: Stack::default(),
            own,
            first: Some(first),
        }
    }
}

#[cfg(test)]
mod tests {
    use nomi_rt::{Halt, Handle, Value};

    use super::*;
    use crate::program::Program;
    use crate::world::World;

    fn send<T: Send>() {}
    fn shared<T: Send + Sync>() {}

    /// A worker on another thread can take up any run.
    #[test]
    fn a_run_can_move_between_threads_and_the_world_is_shared() {
        send::<Run>();
        send::<Own>();
        shared::<World<'static>>();
        shared::<Program>();
        shared::<Value>();
        shared::<Handle>();
        shared::<Halt>();
    }
}
