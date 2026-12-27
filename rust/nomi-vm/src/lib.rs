//! The interpreter: runs the functions of an IR image over nomi-rt values
//! (`internal/vm` in the Go tree).
//!
//! [`Program::load`] decodes an image and builds the tables a run reads: type
//! descriptors, the function each symbol names, the impls by type. [`run`]
//! runs its `main` to an [`Outcome`] and the text it printed.
//!
//! # Running
//!
//! The machine (`machine.rs`) runs the graph as it is: blocks, instructions
//! and terminators. It owns a stack of frames (`frame.rs`), and one loop runs
//! the next instruction of the innermost. A Nomi call is a frame, never a
//! Rust call, and a call that nothing follows replaces its frame (`tail.rs`).
//!
//! A function is linked when it first runs (`link.rs`). Linking settles for
//! each instruction what does not change between runs of it: the function a
//! call reaches, a constant's value, the descriptor of the record it builds.
//!
//! # Native operations
//!
//! Rendering and comparing can reach a program's own `Display`, `Debug` or
//! `Equatable` impl, and reading a module-level binding can run its
//! initializer. Such an operation is a frame too (`native.rs`): it asks for a
//! call, the same loop runs it, and the operation goes on with the answer.
//! Everything a run holds between two steps is in the machine's data.
//!
//! # How a run ends early
//!
//! A program's fault unwinds the frames, and each one it leaves may place it
//! at a line ([`nomi_rt::Fault`]). An instruction, construction, intrinsic or
//! host function that is not implemented stops the run with
//! [`Outcome::Unsupported`] when it is reached, and never before. An image the
//! compiler does not make stops it with [`Outcome::MachineError`].
//!
//! # Holding it to the Go engine
//!
//! `tests/records.rs` runs recorded programs and compares what they print
//! (docs/contributing/harnesses.md, "The interpreter"). `nomi-engine` runs
//! one of them.

mod arith;
mod collections;
mod compare;
mod frame;
mod function;
mod intrinsics;
mod json;
mod link;
mod machine;
mod make;
mod native;
mod once;
mod output;
mod parts;
mod program;
mod range;
mod record;
mod render;
mod run;
mod scope;
mod tail;
#[cfg(test)]
mod testing;
mod types;

pub use output::Output;
pub use program::Program;
pub use record::Record;
pub use run::{run, Outcome, Run};
