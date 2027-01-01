//! `nomi-dap` is a debug adapter on this process's standard streams, as
//! `nomi dap` is. `nomi-dap dap-terminal <address>` is what it has a client
//! run in a terminal.

use std::process::ExitCode;

fn main() -> ExitCode {
    nomi_compile::compiler::register();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ended = match &args[..] {
        [] => nomi_dap::serve(),
        [command, address] if command == nomi_dap::TERMINAL => nomi_dap::carry(address),
        _ => Err("usage: nomi-dap".to_string()),
    };
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("nomi-dap: {why}");
            ExitCode::FAILURE
        }
    }
}
