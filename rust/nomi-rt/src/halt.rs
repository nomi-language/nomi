//! How a run stops, and what a resumable operation asks for.

use std::fmt;

use crate::Value;

/// What a resumable operation needs next.
#[derive(Debug)]
pub enum Step<T, F> {
    /// The operation is over, with this answer.
    Done(T),
    /// The engine runs this function with these arguments and resumes the
    /// operation with its answer.
    Call(F, Vec<Value>),
}

/// Why a run cannot go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The program failed, as the language says it does.
    Fault(Fault),
    /// The task was canceled. It leaves its calls as a fault does, and says
    /// nothing.
    Canceled,
    /// The engine does not run this yet. The text names the missing thing in
    /// a stable form, such as `instr Iter` or `make Map`.
    Unsupported(String),
    /// The image is not one the compiler makes.
    Malformed(String),
    /// What is worked out while a program is compiled is more than its value.
    Impure(Impure),
}

/// What only a program that runs may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Impure {
    /// A function calls one that acts on the world, each by its printed name.
    Calls { func: String, acts: String },
    /// It reads this app field.
    Reads(String),
}

impl Halt {
    pub fn unsupported(what: impl Into<String>) -> Halt {
        Halt::Unsupported(what.into())
    }

    pub fn malformed(what: impl Into<String>) -> Halt {
        Halt::Malformed(what.into())
    }
}

impl From<nomi_num::Fault> for Halt {
    fn from(fault: nomi_num::Fault) -> Halt {
        Halt::Fault(Fault::new(fault.message()))
    }
}

/// A Nomi runtime fault: a zero divisor, a `case` no arm matches, a `must`
/// on a None.
///
/// A fault names the program's line, never one of the standard library's.
/// As it leaves each activation, [`Fault::pass`] tells it the site it
/// passes, and the first site in the program settles its line
/// (`internal/vm/stdlibfault.go`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    message: String,
    /// 0 when the fault names no line.
    line: i32,
    placement: Placement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placement {
    /// It has passed no site.
    Raised,
    /// It arose in the standard library and has not reached the program.
    InStdlib,
    /// Its line is settled.
    Placed,
}

impl Fault {
    /// A fault that names no line of its own. It takes the first program
    /// site's.
    pub fn new(message: impl Into<String>) -> Fault {
        Fault::at(0, message)
    }

    /// A fault raised at `line`.
    pub fn at(line: i32, message: impl Into<String>) -> Fault {
        Fault {
            message: message.into(),
            line,
            placement: Placement::Raised,
        }
    }

    /// The fault of a task that awaited one which failed: the failed task's own
    /// text, which names its line.
    pub fn settled(text: impl Into<String>) -> Fault {
        Fault {
            placement: Placement::Placed,
            ..Fault::new(text)
        }
    }

    /// Records that the fault leaves through a site at `line`, in the
    /// standard library when `stdlib` is set. `todo` says the site is a
    /// `todo`, whose text already names its file and line.
    pub fn pass(&mut self, line: i32, stdlib: bool, todo: bool) {
        let raised = self.placement == Placement::Raised;
        if self.placement == Placement::Placed {
            return;
        }
        if stdlib {
            self.placement = Placement::InStdlib;
            return;
        }
        self.placement = Placement::Placed;
        // Where it arose, a fault keeps the line it named.
        if !raised || (self.line == 0 && !todo) {
            self.line = line;
        }
    }

    /// Places a fault that is not placed yet at `line`: the program's call
    /// into the standard library that a tail call left no activation for.
    pub fn place(&mut self, line: i32) {
        if self.placement != Placement::Placed {
            self.placement = Placement::Placed;
            self.line = line;
        }
    }
}

impl Fault {
    /// The fault of a call deferred at `line` that failed with this one
    /// (`DeferredCleanupError` in rt/startup.go).
    pub fn of_cleanup(&self, line: i32) -> Fault {
        Fault::at(line, format!("deferred cleanup failed: {self}"))
    }

    /// This fault, then that of a cleanup which ran after it. Its text is
    /// settled.
    pub fn and_cleanup(&self, cleanup: &Fault) -> Fault {
        Fault::settled(format!("{self}; cleanup error: {cleanup}"))
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: ", self.line)?;
        }
        f.write_str(&self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(fault: Fault, sites: &[(i32, bool)]) -> String {
        let mut fault = fault;
        for &(line, stdlib) in sites {
            fault.pass(line, stdlib, false);
        }
        fault.to_string()
    }

    #[test]
    fn a_fault_in_the_program_keeps_its_line() {
        let raised = Fault::at(3, "division by zero");
        assert_eq!(
            text(raised, &[(3, false), (9, true), (12, false)]),
            "line 3: division by zero"
        );
    }

    #[test]
    fn a_fault_with_no_line_takes_the_site_it_arose_at() {
        let raised = Fault::new("cyclic");
        assert_eq!(text(raised, &[(4, false), (8, false)]), "line 4: cyclic");
    }

    #[test]
    fn a_fault_in_the_stdlib_takes_the_programs_call() {
        let raised = Fault::at(200, "division by zero");
        assert_eq!(
            text(
                raised.clone(),
                &[(200, true), (31, true), (5, false), (9, false)]
            ),
            "line 5: division by zero"
        );
        // One that never reaches the program keeps the line it arose at.
        assert_eq!(text(raised, &[(200, true)]), "line 200: division by zero");
    }

    #[test]
    fn a_todo_takes_a_line_only_from_the_stdlib() {
        let raised = Fault::new("todo reached at a.nomi:2");
        let mut in_program = raised.clone();
        in_program.pass(2, false, true);
        assert_eq!(in_program.to_string(), "todo reached at a.nomi:2");
        let mut in_stdlib = raised;
        in_stdlib.pass(2, true, true);
        in_stdlib.pass(7, false, false);
        assert_eq!(in_stdlib.to_string(), "line 7: todo reached at a.nomi:2");
    }

    #[test]
    fn a_cleanups_fault_names_its_defer() {
        let mut cleanup = Fault::at(9, "closed twice").of_cleanup(4);
        assert_eq!(
            cleanup.to_string(),
            "line 4: deferred cleanup failed: line 9: closed twice"
        );
        cleanup.pass(12, false, false);
        let mut both = Fault::at(3, "x").and_cleanup(&cleanup);
        both.pass(20, false, false);
        assert_eq!(
            both.to_string(),
            "line 3: x; cleanup error: line 4: deferred cleanup failed: line 9: closed twice"
        );
    }

    #[test]
    fn a_tail_entry_places_only_an_unplaced_fault() {
        let mut fault = Fault::at(200, "x");
        fault.pass(200, true, false);
        fault.place(6);
        fault.place(7);
        assert_eq!(fault.to_string(), "line 6: x");
    }
}
