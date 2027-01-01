//! How a call failed, and what is said of it where wasmtime has other words.

use wasmtime::{Error, WasmBacktrace};

use crate::contents::Contents;
use crate::run::Failed;
use crate::trap::Trap;

/// How a call failed, whose memory was refused more than its limit or was not.
pub(crate) fn failed(error: &Error, refused: bool) -> Failed {
    if error.is::<Stopped>() {
        return Failed::Stopped;
    }
    Failed::Trap(match &text(error)[..] {
        _ if refused => Trap::MemoryLimit,
        "unreachable" => Trap::Unreachable,
        MEMORY | TABLE => Trap::OutOfBounds,
        other => Trap::Other(other.to_owned()),
    })
}

const MEMORY: &str = "out of bounds memory access";
const TABLE: &str = "invalid table access";

/// What stopped the module.
fn text(error: &Error) -> String {
    use wasmtime::Trap as T;
    let text = match error.downcast_ref::<T>() {
        Some(T::UnreachableCodeReached) => "unreachable",
        Some(T::MemoryOutOfBounds) => MEMORY,
        Some(T::TableOutOfBounds | T::IndirectCallToNull) => TABLE,
        Some(T::BadSignature) => "indirect call type mismatch",
        Some(T::IntegerDivisionByZero) => "integer divide by zero",
        Some(T::IntegerOverflow) => "integer overflow",
        Some(T::BadConversionToInteger) => "invalid conversion to integer",
        Some(T::StackOverflow) => "stack overflow",
        _ => return error.root_cause().to_string(),
    };
    text.to_owned()
}

/// Stops a module whose import did not answer.
#[derive(Debug)]
pub(crate) struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("std::wasm: an import failed")
    }
}

impl std::error::Error for Stopped {}

/// Why an instance was not made.
pub(crate) fn uninstantiated(contents: &Contents, error: &Error, refused: bool) -> Failed {
    let trace = error.downcast_ref::<WasmBacktrace>();
    let ran = trace.is_some_and(|trace| !trace.frames().is_empty());
    // A stack that is full leaves no trace.
    let is_full = matches!(error.downcast_ref(), Some(wasmtime::Trap::StackOverflow));
    if ran || is_full || error.is::<Stopped>() {
        // The start function ran, and failed as in any call.
        return failed(error, refused);
    }
    Failed::Uninstantiated(match error.downcast_ref() {
        Some(wasmtime::Trap::TableOutOfBounds) => format!("element: {TABLE}"),
        Some(_) => format!("data[{}]: {MEMORY}", contents.outside.unwrap_or(0)),
        None => text(error),
    })
}
