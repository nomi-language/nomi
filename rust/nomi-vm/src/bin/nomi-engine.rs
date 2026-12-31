//! The engine (`nomi_vm::engine`), with no compiler: what `std::compiler`
//! asks for is a thing it does not run. A built executable is this one too. It
//! keeps the machine code of WebAssembly modules in the artifact cache, as the
//! command does.

use std::process::ExitCode;

fn main() -> ExitCode {
    nomi_host::keep_modules_in(nomi_cache::artifacts::modules);
    nomi_vm::engine()
}
