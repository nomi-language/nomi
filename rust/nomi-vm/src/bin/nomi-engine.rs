//! The engine (`nomi_vm::engine`), with no compiler: what `std::compiler`
//! asks for is a thing it does not run.

use std::process::ExitCode;

fn main() -> ExitCode {
    nomi_vm::engine()
}
