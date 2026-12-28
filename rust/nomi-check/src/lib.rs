//! Nomi's checker.
//!
//! The Go checker (`internal/analysis`) is the specification.

pub mod arena;
pub mod declare;
pub mod diagnostic;
pub mod infer;
pub mod known;
pub mod names;
pub mod print;
pub mod program;
pub mod scope;
pub mod source;
pub mod subtype;
pub mod types;
pub mod variance;

/// Runs every stage there is over `sources`.
pub fn check(sources: &source::Sources) -> program::Program {
    let mut program = program::Program::default();
    scope::run(sources, &mut program);
    declare::run(sources, &mut program);
    variance::run(sources, &mut program);
    program
}
