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
//! An engine that `nomi build` attached a program to runs that program as `run`
//! does, and every argument is the program's.
//!
//! Each exits with the run's status, with 3 when the engine does not run the
//! program yet, and with 2 when it could not try.

use std::ffi::OsString;
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use nomi_vm::{
    attached_image, run_listed_tests, run_on, Clock, Host, Outcome, Pace, Program, Ran, Record,
    Standard,
};

const USAGE: &str = "usage: nomi-engine run <image> [args]\n       nomi-engine test <directory>\n       nomi-engine [--workers <n>] <record directory>";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let ran = match attached() {
        Ok(Some(image)) => run_attached(image, &args),
        Ok(None) => match command(&args) {
            Some(ran) => ran,
            None => return refuse(USAGE, 2),
        },
        Err(error) => Err(error),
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

/// Runs what the arguments ask for, or answers `None` when that is nothing.
fn command(args: &[OsString]) -> Option<Result<Outcome, String>> {
    Some(match args {
        [mode, image, args @ ..] if mode == "run" => {
            let path = Path::new(image);
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
            bytes.map(|bytes| run(bytes, args))
        }
        [mode, dir] if mode == "test" => run_listed_tests(Path::new(dir)).map(tested),
        [dir] => record(Path::new(dir), Clock::Real.into()),
        [option, workers, dir] if option == "--workers" => {
            let workers = workers.to_str().and_then(|n| n.parse().ok());
            let pace = Pace {
                workers: workers.filter(|&n| n > 0)?,
                ..Clock::Real.into()
            };
            record(Path::new(dir), pace)
        }
        _ => return None,
    })
}

/// The program `nomi build` attached to this executable. An executable that
/// cannot be found or read has none, as on a WASI host.
fn attached() -> Result<Option<Vec<u8>>, String> {
    let exe = std::env::current_exe().and_then(File::open);
    exe.map_or(Ok(None), |mut exe| attached_image(&mut exe))
}

fn run_attached(image: Vec<u8>, args: &[OsString]) -> Result<Outcome, String> {
    // The Go VM's executables profile themselves when it is set.
    const PROFILE: &str = "NOMI_PROFILE";
    let profile = std::env::var_os(PROFILE).unwrap_or_default();
    if !profile.is_empty() && profile != "0" {
        return Ok(Outcome::Unsupported(PROFILE.to_owned()));
    }
    Ok(run(image, args))
}

fn run(image: Vec<u8>, args: &[OsString]) -> Outcome {
    let program = match Program::load(&image) {
        Ok(program) => program,
        Err(halt) => return halt.into(),
    };
    drop(image);
    let host = Host {
        input: Box::new(std::io::stdin()),
        args: args.iter().map(|a| a.to_string_lossy().into()).collect(),
        output: Some(Box::new(write)),
        standard: true,
        stops_on_signals: true,
        ..Host::default()
    };
    run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome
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
