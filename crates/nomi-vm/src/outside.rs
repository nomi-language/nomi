//! A run's wait for something outside the program, such as a socket
//! (`nomi_host::Outside`).
//!
//! What it waits for holds the run's waker, which is a [`Signal`], and wakes it
//! from a thread of its own. A wake that comes when the run does not wait ends
//! the next wait at once. That may be for nothing, since the operation looks for
//! itself and waits again.

use std::sync::{Arc, Mutex, Weak};
use std::task::Wake;

use nomi_rt::{Shared, Value};

use crate::task::{Source, WaitId};
use crate::world::{locked, World};

/// What wakes one run.
pub(crate) struct Signal {
    world: Weak<World>,
    state: Mutex<State>,
}

enum State {
    Quiet,
    /// It was woken, and no wait has had that yet.
    Woken,
    Waited(WaitId),
}

impl Signal {
    pub(crate) fn of(world: &World) -> Shared<Signal> {
        Shared::new(Signal {
            world: world.shared(),
            state: Mutex::new(State::Quiet),
        })
    }
}

impl Source for Signal {
    fn list(&self, world: &World, id: WaitId) {
        let mut state = locked(&self.state);
        if let State::Woken = *state {
            *state = State::Quiet;
            drop(state);
            world.answer(id, Value::Bool(true));
        } else {
            *state = State::Waited(id);
        }
    }

    fn unlist(&self, id: WaitId) {
        let mut state = locked(&self.state);
        if matches!(*state, State::Waited(waiting) if waiting == id) {
            *state = State::Quiet;
        }
    }

    fn ends_from_outside(&self) -> bool {
        true
    }
}

impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let mut state = locked(&self.state);
        let State::Waited(id) = *state else {
            *state = State::Woken;
            return;
        };
        *state = State::Quiet;
        drop(state);
        if let Some(world) = self.world.upgrade() {
            world.answer(id, Value::Bool(true));
            world.call_from_outside();
        }
    }
}
