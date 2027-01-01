//! WebAssembly modules, compiled and run: what `std::wasm` stands on.
//!
//! [`Compiler::compile`] reads a module's bytes (`contents`), which says what
//! it imports and exports and, in wazero's words, why bytes are no module, and
//! has wasmtime compile them. [`Module::instantiate`] makes a [`Live`] instance
//! and [`Live::call`] calls one of its functions. A [`Trap`] is how that fails.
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
//! # On a page
//!
//! wasmtime does not build for WebAssembly. An engine that is itself a module
//! there has the page's own `WebAssembly` run these (`run/page.rs`), when the
//! page's script says it does. That runs a call to its end on one stack, so a
//! call that has begun is no [`Now::Called`] yet but a [`Now::Waits`]. Whoever
//! drives the program finds it with [`pending`] when no part of the program is
//! in the middle of anything, and an import that it comes to is answered while
//! it stands on the stack, by the program going on below it.
//!
//! # Without machine code
//!
//! Some systems let no program make machine code as it runs. The feature
//! `wasmtime`, which is on by default, leaves wasmtime out there. Such an engine
//! is as one that is a module on no page: [`Compiler::new`] says that it has no
//! compiler, and a program that compiles a module stops.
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
#[cfg_attr(
    any(target_family = "wasm", not(feature = "wasmtime")),
    path = "run/page.rs"
)]
mod run;
mod trap;

pub use contents::{Contents, Import, Kind, Signature, Type, PAGE};
pub use run::{answer_import, is_on_page, pending, Pending, Waits};
pub use run::{Called, Compiler, Failed, Live, Memory, Module, Now};
pub use trap::Trap;
