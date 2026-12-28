//! The `nomi` command with no Go (`nomi_compile::command`). It is for checking
//! the Rust compiler against the Go one, and is not a user's command.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1);
    let args = args.map(|x| x.to_string_lossy().into_owned());
    ExitCode::from(nomi_compile::command::run(args.collect()))
}
