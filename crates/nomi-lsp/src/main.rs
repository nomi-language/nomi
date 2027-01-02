use std::process::ExitCode;

fn main() -> ExitCode {
    match nomi_lsp::serve() {
        Ok(status) => status.into(),
        Err(why) => {
            eprintln!("nomi-lsp: {why}");
            ExitCode::FAILURE
        }
    }
}
