//! What a program printed.

use std::sync::{Arc, Mutex};

use nomi_host::Standard;

use crate::world::locked;

/// Takes what a program writes, each write as it comes and whole. A program may
/// write any bytes.
pub type Sink = Box<dyn FnMut(Standard, &[u8]) + Send>;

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
