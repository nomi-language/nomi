//! How often calls of the host have asked something of the system so far, of
//! the kinds that a machine in a browser cannot do (internal/osreach).
//!
//! A call that a test's fake answers never asks. So the counts tell a program
//! that needed a kind from one that only could have.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asked {
    /// A connection, or the address of a name.
    Connect,
    /// A socket that others can reach.
    Listen,
    /// A program to start.
    Processes,
}

static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

impl Asked {
    pub(crate) fn note(self) {
        COUNTS[self as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// How often this process has asked for it.
    pub fn count(self) -> u64 {
        COUNTS[self as usize].load(Ordering::Relaxed)
    }
}
