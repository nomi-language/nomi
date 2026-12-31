//! How whoever started a run ends it early, as `nomi run --watch` does when a
//! file changes (`StopOn` in internal/vm/evaluate.go).
//!
//! It cancels the main line, as the program cancels a task: a wait ends at
//! once, a computation stops at its next call or turn of a loop, and each call
//! that is left runs what it deferred. The program then ends as one whose
//! `main` is over does: its scope drains, and what the boot deferred runs. None
//! of that can be stopped again.
//!
//! What the program writes goes to its output until its end. A read that waits
//! for the program's input is not ended, since only the input can do that.

use std::sync::{Mutex, Weak};

use nomi_rt::Shared;

use crate::task::Token;
use crate::world::{locked, World};

/// Stops the runs it is given to, each of which starts after the one before it
/// has ended. A run that starts after the stop stops at once.
#[derive(Clone, Default)]
pub struct Stopper(Shared<Inner>);

#[derive(Default)]
struct Inner {
    /// What the main line of each run is canceled by.
    token: Mutex<Shared<Token>>,
    /// The run that goes on.
    world: Mutex<Weak<World>>,
}

impl Stopper {
    /// Has the run stop. It has ended when what started it returns.
    pub fn stop(&self) {
        // A run that starts now waits for this, and then finds the token
        // canceled.
        let world = locked(&self.0.world);
        match world.upgrade() {
            Some(world) => {
                self.token().cancel(&world);
                world.call_for_help();
            }
            None => self.token().cancel_before_a_run(),
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.token().is_canceled()
    }

    /// Lets what starts from now on run, though what ran before was stopped.
    pub(crate) fn renew(&self) {
        *locked(&self.0.token) = Shared::default();
    }

    /// The run in `world` is the one to stop.
    pub(crate) fn starts(&self, world: Weak<World>) {
        *locked(&self.0.world) = world;
    }

    pub(crate) fn token(&self) -> Shared<Token> {
        locked(&self.0.token).clone()
    }
}

#[cfg(test)]
mod tests;
