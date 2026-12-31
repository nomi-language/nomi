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
    /// As `std::wasm` reads it (internal/stdwasm/wasm.go, "Failures").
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

/// What JavaScript's engines say of a trap (`engineTraps` in
/// internal/stdwasm/wasm.go): V8's words, then SpiderMonkey's, then
/// JavaScriptCore's. One that is no kind of its own is said in wazero's words.
#[cfg(target_family = "wasm")]
impl Trap {
    pub(crate) fn of_page(why: &str) -> Trap {
        // JavaScriptCore says what it ran after some of them.
        let what = why.split(" (evaluating").next().unwrap_or(why);
        let other = match what.trim_end_matches('.') {
            "unreachable" | "unreachable executed" | "Unreachable code should not be executed" => {
                return Trap::Unreachable
            }
            "memory access out of bounds"
            | "table index is out of bounds"
            | "index out of bounds"
            | "Out of bounds memory access"
            | "Out of bounds call_indirect" => return Trap::OutOfBounds,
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
            _ => why,
        };
        Trap::Other(other.to_owned())
    }
}
