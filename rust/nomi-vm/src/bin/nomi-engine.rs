//! `nomi-engine <record directory>` runs one recorded program or test report,
//! as its manifest says, and writes the transcript to stdout. It exits with the
//! run's status, with 3 when the engine does not run the record yet, and with
//! 2 when it could not try.

use std::path::Path;
use std::process::ExitCode;

use nomi_vm::{Clock, Outcome, Record};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [dir] = &args[..] else {
        return refuse("usage: nomi-engine <record directory>", 2);
    };
    let ran = Record::read(Path::new(dir)).and_then(|record| record.run(u64::MAX, Clock::Real));
    let ran = match ran {
        Ok(ran) => ran,
        Err(error) => return refuse(&error, 2),
    };
    match ran.outcome {
        Outcome::Exited(status) => {
            print!("{}", ran.output.transcript());
            ExitCode::from(status as u8)
        }
        Outcome::Unsupported(what) => refuse(&format!("unsupported: {what}"), 3),
        Outcome::MachineError(what) => refuse(&format!("machine error: {what}"), 2),
        Outcome::OverBudget => refuse("over budget", 2),
    }
}

fn refuse(message: &str, status: u8) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(status)
}
