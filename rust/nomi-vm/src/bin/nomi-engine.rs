//! `nomi-engine run <image> [args]` runs a program's image as `nomi run`
//! does: over this process's standard streams, environment, working directory
//! and clock. The arguments are the program's. SIGINT and SIGTERM shut the
//! program down.
//!
//! `nomi-engine test <directory>` runs the tests of the images that the
//! directory's manifest lists, over the same, and prints their report as
//! `nomi test` does.
//!
//! `nomi-engine [--workers <n>] <record directory>` runs one recorded program
//! or test report, as its manifest says, and writes the transcript to stdout.
//! It has a worker for each core, or as many as `--workers` says.
//!
//! Each exits with the run's status, with 3 when the engine does not run the
//! program yet, and with 2 when it could not try.

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use nomi_vm::{
    run_listed_tests, run_on, Clock, Host, Outcome, Pace, Program, Ran, Record, Standard,
};

const USAGE: &str = "usage: nomi-engine run <image> [args]\n       nomi-engine test <directory>\n       nomi-engine [--workers <n>] <record directory>";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let ran = match &args[..] {
        [mode, image, args @ ..] if mode == "run" => run(Path::new(image), args),
        [mode, dir] if mode == "test" => run_listed_tests(Path::new(dir)).map(tested),
        [dir] => record(Path::new(dir), Clock::Real.into()),
        [option, workers, dir] if option == "--workers" => {
            let workers = workers.to_str().and_then(|n| n.parse().ok());
            let Some(workers) = workers.filter(|&n| n > 0) else {
                return refuse(USAGE, 2);
            };
            let pace = Pace {
                workers,
                ..Clock::Real.into()
            };
            record(Path::new(dir), pace)
        }
        _ => return refuse(USAGE, 2),
    };
    let what = match ran {
        Ok(Outcome::Exited(status)) => return ExitCode::from(status as u8),
        Ok(Outcome::Unsupported(what)) => return refuse(&format!("unsupported: {what}"), 3),
        Ok(Outcome::MachineError(what)) => format!("machine error: {what}"),
        Ok(Outcome::OverBudget) => "over budget".to_owned(),
        Err(error) => error,
    };
    refuse(&what, 2)
}

fn run(image: &Path, args: &[OsString]) -> Result<Outcome, String> {
    let bytes = std::fs::read(image).map_err(|e| format!("{}: {e}", image.display()))?;
    let program = match Program::load(&bytes) {
        Ok(program) => program,
        Err(halt) => return Ok(halt.into()),
    };
    let host = Host {
        input: Box::new(std::io::stdin()),
        args: args.iter().map(|a| a.to_string_lossy().into()).collect(),
        output: Some(Box::new(write)),
        standard: true,
        stops_on_signals: true,
        ..Host::default()
    };
    Ok(run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome)
}

/// Writes what the tests' run printed. Without a report there is only what
/// something outside every test printed.
fn tested(ran: Ran) -> Outcome {
    write(Standard::Output, &ran.output.stdout);
    write(Standard::Error, &ran.output.stderr);
    ran.outcome
}

fn record(dir: &Path, pace: Pace) -> Result<Outcome, String> {
    let Ran { outcome, output } = Record::read(dir)?.run(u64::MAX, pace)?;
    if let Outcome::Exited(_) = outcome {
        write(Standard::Output, &output.transcript());
    }
    Ok(outcome)
}

/// The status a shell gives a process that wrote to a pipe nothing reads.
const BROKEN_PIPE: i32 = 128 + 13;

/// Writes to one of the process's streams, for a reader to see at once. A
/// pipe that nothing reads ends the process, as SIGPIPE ends one that Go
/// wrote. A program is not told of another error.
fn write(on: Standard, octets: &[u8]) {
    let to: &mut dyn Write = match on {
        Standard::Output => &mut std::io::stdout(),
        Standard::Error => &mut std::io::stderr(),
    };
    let wrote = to.write_all(octets).and_then(|()| to.flush());
    if wrote.is_err_and(|e| e.kind() == ErrorKind::BrokenPipe) {
        std::process::exit(BROKEN_PIPE);
    }
}

fn refuse(message: &str, status: u8) -> ExitCode {
    let line = format!("nomi-engine: {message}\n");
    write(Standard::Error, line.as_bytes());
    ExitCode::from(status)
}
