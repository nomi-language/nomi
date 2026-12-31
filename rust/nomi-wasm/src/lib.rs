//! WebAssembly modules, compiled and run: what `std::wasm` stands on
//! (internal/stdwasm).
//!
//! [`Compiler::compile`] reads a module's bytes (`contents`), which says what it imports
//! and exports and, in the Go engine's words, why bytes are no module, and has
//! wasmtime compile them. [`Module::instantiate`] makes a [`Live`] instance and
//! [`Live::call`] calls one of its functions. A [`Trap`] is how that fails.
//!
//! # Imports
//!
//! What a module imports is a function of the program, which only the engine
//! runs. So a call that comes to an import stops and is handed back as a
//! [`Called`], and [`Called::answer`] goes on with it whenever the program has
//! answered, on any thread.
//!
//! wasmtime runs such a call on a stack of its own, as a future that waits
//! where the import does. No runtime polls it: `run` does, once for each time
//! it goes on. Everything is in the [`Called`], so a call that nobody goes on
//! with ends when that is dropped. The instance moves into the call and comes
//! back with its results, and a call that fails leaves none.
//!
//! # Machine code
//!
//! A [`Compiler`] compiles the same bytes once. When it is given a directory,
//! wasmtime keeps the machine code there and reads it back in another process.
//!
//! # Limits
//!
//! An instance is given the most bytes its memory has. `memory.grow` past them
//! answers -1 inside the module, and a trap after that is
//! [`Trap::MemoryLimit`]. A call has 80 MiB of stack. Nothing limits how long
//! one runs.

mod contents;
mod run;
mod trap;

pub use contents::{Contents, Import, Kind, Signature, Type, PAGE};
pub use run::{Called, Compiler, Failed, Live, Module, Now};
pub use trap::Trap;
