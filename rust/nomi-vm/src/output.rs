//! What a program printed.

use std::sync::{Arc, Mutex};

use nomi_host::Standard;

use crate::world::locked;

/// Takes the text a program writes, each write as it comes and whole.
pub type Sink = Box<dyn FnMut(Standard, &str) + Send>;

/// The two streams, held until the run is over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// One text for both: stdout, then stderr under a label when anything
    /// reached it (`Transcript` in internal/expectation).
    pub fn transcript(&self) -> String {
        match &*self.stderr {
            "" => self.stdout.clone(),
            stderr => format!("{}--- stderr ---\n{stderr}", self.stdout),
        }
    }

    pub(crate) fn write(&mut self, to: Standard, text: &str) {
        match to {
            Standard::Output => self.stdout.push_str(text),
            Standard::Error => self.stderr.push_str(text),
        }
    }

    /// An output, and what writes to it.
    pub(crate) fn kept() -> (Arc<Mutex<Output>>, Sink) {
        let kept = Arc::new(Mutex::new(Output::default()));
        let to = kept.clone();
        (kept, Box::new(move |on, text| locked(&to).write(on, text)))
    }
}
