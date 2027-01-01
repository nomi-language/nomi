//! The engine (`nomi_vm::engine`) with the compiler, for a program that uses
//! `std::compiler`.

use std::process::ExitCode;

fn main() -> ExitCode {
    nomi_compile::compiler::register();
    nomi_vm::engine()
}
