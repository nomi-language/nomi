//! How a call into an instance fails.

use wasmtime::{Error, WasmBacktrace};

use crate::contents::Contents;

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

    pub(crate) fn of(error: &Error) -> Trap {
        match &text(error)[..] {
            "unreachable" => Trap::Unreachable,
            MEMORY | TABLE => Trap::OutOfBounds,
            other => Trap::Other(other.to_owned()),
        }
    }
}

const MEMORY: &str = "out of bounds memory access";
const TABLE: &str = "invalid table access";

/// What stopped the module, as wazero says it.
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

/// Stops a module whose import, by its index, did not answer.
#[derive(Debug)]
pub(crate) struct Stopped(pub(crate) usize);

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("std::wasm: an import failed")
    }
}

impl std::error::Error for Stopped {}

/// The most functions a trace names.
pub(crate) const MOST_FRAMES: usize = 30;

/// Why an instance was not made, as wazero says it.
pub(crate) fn uninstantiated(contents: &Contents, error: &Error) -> String {
    let trace = error.downcast_ref::<WasmBacktrace>();
    let stopped = error.downcast_ref::<Stopped>();
    if stopped.is_none() && trace.is_none_or(|trace| trace.frames().is_empty()) {
        // No function ran.
        return match error.downcast_ref::<wasmtime::Trap>() {
            Some(wasmtime::Trap::TableOutOfBounds) => format!("element: {TABLE}"),
            Some(_) => format!("data[{}]: {MEMORY}", contents.outside.unwrap_or(0)),
            None => text(error),
        };
    }
    let start = contents.start.as_deref().unwrap_or_default();
    if let Some(wasmtime::Trap::StackOverflow) = error.downcast_ref() {
        // wazero has no trace of that one.
        return format!("start {start} failed: {}", text(error));
    }
    let import = stopped.and_then(|&Stopped(index)| contents.imports.get(index));
    let import = import.map(|of| format!("{}.{}{}", of.module, of.name, of.signature.traced()));
    let frames = trace.into_iter().flat_map(WasmBacktrace::frames);
    let frames = frames.map(|frame| {
        let index = frame.func_index();
        let name = contents.names.get(&index).filter(|name| !name.is_empty());
        let name = name.cloned().unwrap_or_else(|| format!("${index}"));
        let signature = contents.functions.get(index as usize);
        let signature = signature.map(|of| of.traced()).unwrap_or_default();
        format!(".{name}{signature}")
    });
    let mut lines: Vec<_> = import.into_iter().chain(frames).take(MOST_FRAMES).collect();
    if lines.len() == MOST_FRAMES {
        lines.push("... maybe followed by omitted frames".to_owned());
    }
    let what = match stopped {
        Some(stopped) => format!("{stopped} (recovered by wazero)"),
        None => format!("wasm error: {}", text(error)),
    };
    let lines = lines.join("\n\t");
    format!("start {start} failed: {what}\nwasm stack trace:\n\t{lines}")
}
