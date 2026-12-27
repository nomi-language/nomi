//! What a program printed.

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
}
