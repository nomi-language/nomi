//! What a program printed.

use std::io::{ErrorKind, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use nomi_host::Standard;

use crate::world::locked;

/// Takes what a program writes, each write as it comes and whole. A program may
/// write any bytes.
pub type Sink = Box<dyn FnMut(Standard, &[u8]) + Send>;

/// The status a shell gives a process that wrote to a pipe nothing reads.
const BROKEN_PIPE: i32 = 128 + 13;

static DROPPED: AtomicBool = AtomicBool::new(false);

/// Whether what the process writes with [`write_standard`] is dropped from now
/// on, as it is while a command waits for a run that it stopped.
pub fn drop_standard(is_dropped: bool) {
    DROPPED.store(is_dropped, Ordering::SeqCst);
}

/// Writes to one of the process's streams, for a reader to see at once. A
/// pipe that nothing reads ends the process, as SIGPIPE ends one that Go
/// wrote. Another error is told to no one.
pub fn write_standard(on: Standard, octets: &[u8]) {
    if DROPPED.load(Ordering::SeqCst) {
        return;
    }
    let to: &mut dyn Write = match on {
        Standard::Output => &mut std::io::stdout(),
        Standard::Error => &mut std::io::stderr(),
    };
    let wrote = to.write_all(octets).and_then(|()| to.flush());
    if wrote.is_err_and(|e| e.kind() == ErrorKind::BrokenPipe) {
        std::process::exit(BROKEN_PIPE);
    }
}

/// The two streams, held until the run is over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    /// Both as one: stdout, then stderr under a label when anything
    /// reached it (`Transcript` in internal/expectation).
    pub fn transcript(&self) -> Vec<u8> {
        let label: &[u8] = match self.stderr.is_empty() {
            true => b"",
            false => b"--- stderr ---\n",
        };
        [&self.stdout, label, &self.stderr].concat()
    }

    pub(crate) fn write(&mut self, to: Standard, octets: &[u8]) {
        match to {
            Standard::Output => self.stdout.extend_from_slice(octets),
            Standard::Error => self.stderr.extend_from_slice(octets),
        }
    }

    /// An output, and what writes to it.
    pub(crate) fn kept() -> (Arc<Mutex<Output>>, Sink) {
        let kept = Arc::new(Mutex::new(Output::default()));
        let to = kept.clone();
        (
            kept,
            Box::new(move |on, octets| locked(&to).write(on, octets)),
        )
    }
}
