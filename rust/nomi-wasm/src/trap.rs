//! How a call into an instance fails.

/// How a call into an instance failed while it ran.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Trap {
    Unreachable,
    OutOfBounds,
    /// It failed after its memory asked for more than it may have.
    MemoryLimit,
    /// An import, `module.name`, did not answer.
    ImportFailed {
        name: String,
        message: String,
    },
    Other(String),
}

impl Trap {
    /// As `std::wasm` reads it.
    pub fn fields(&self) -> Vec<String> {
        let kind = match self {
            Trap::Unreachable => "unreachable",
            Trap::OutOfBounds => "out_of_bounds",
            Trap::MemoryLimit => "memory_limit",
            Trap::ImportFailed { .. } => "import_failed",
            Trap::Other(_) => "other",
        };
        let mut fields = vec![kind.to_owned()];
        match self {
            Trap::ImportFailed { name, message } => fields.extend([name.clone(), message.clone()]),
            Trap::Other(text) => fields.push(text.clone()),
            _ => {}
        }
        fields
    }
}

/// What JavaScript's engines say of a trap: V8's words, then SpiderMonkey's,
/// then JavaScriptCore's. One that is no kind of its own is said in the words
/// of `run`.
#[cfg(any(target_family = "wasm", not(feature = "wasmtime")))]
impl Trap {
    pub(crate) fn of_page(why: &str) -> Trap {
        Trap::known_of_page(why).unwrap_or_else(|| Trap::Other(why.to_owned()))
    }

    /// The one that they say it of, if they do.
    pub(crate) fn known_of_page(why: &str) -> Option<Trap> {
        // JavaScriptCore says what it ran after some of them.
        let what = why.split(" (evaluating").next().unwrap_or(why);
        let other = match what.trim_end_matches('.') {
            "unreachable" | "unreachable executed" | "Unreachable code should not be executed" => {
                return Some(Trap::Unreachable)
            }
            "memory access out of bounds"
            | "table index is out of bounds"
            | "index out of bounds"
            | "Out of bounds memory access"
            | "Out of bounds call_indirect" => return Some(Trap::OutOfBounds),
            "divide by zero" | "remainder by zero" | "Division by zero" => "integer divide by zero",
            "divide result unrepresentable" | "Integer overflow" => "integer overflow",
            "float unrepresentable in integer range" | "Out of bounds Trunc operation" => {
                "invalid conversion to integer"
            }
            "null function or function signature mismatch"
            | "indirect call to null"
            | "indirect call signature mismatch"
            | "call_indirect to a null table entry"
            | "call_indirect to a signature that does not match" => "indirect call type mismatch",
            "Maximum call stack size exceeded" | "too much recursion" => "stack overflow",
            _ => return None,
        };
        Some(Trap::Other(other.to_owned()))
    }
}
