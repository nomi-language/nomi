use std::fmt;

/// A runtime fault of a number operation: a zero divisor, a scale past a
/// Decimal's, a power too large to hold.
///
/// Its text is the Go runtime's without the `line N: ` that opens a reported
/// fault, since only the caller knows the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    message: String,
}

impl Fault {
    pub(crate) fn new(message: impl Into<String>) -> Fault {
        Fault {
            message: message.into(),
        }
    }

    /// The fault of `/` and of a remainder, on Int and on Decimal, for a
    /// zero divisor.
    pub(crate) fn division_by_zero() -> Fault {
        Fault::new("division by zero")
    }

    /// The fault's text.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Fault {}
