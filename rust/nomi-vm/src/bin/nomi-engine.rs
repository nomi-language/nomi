//! `nomi-engine run <image> [args]` runs a program's image as `nomi run`
//! does: over this process's standard streams, environment, working directory
//! and clock. The arguments are the program's.
//!
//! `nomi-engine test <directory>` runs the tests of the images that the
//! directory's manifest lists, over the same, and prints their report as
//! `nomi test` does.
//!
//! `nomi-engine <record directory>` runs one recorded program or test report,
//! as its manifest says, and writes the transcript to stdout.
//!
//! Each exits with the run's status, with 3 when the engine does not run the
//! program yet, and with 2 when it could not try.

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;

use nomi_vm::{run_listed_tests, run_on, Clock, Host, Outcome, Program, Ran, Record, Streams};

const USAGE: &str = "usage: nomi-engine run <image> [args]\n       nomi-engine test <directory>\n       nomi-engine <record directory>";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let ran = match &args[..] {
        [mode, image, args @ ..] if mode == "run" => run(Path::new(image), args),
        [mode, dir] if mode == "test" => run_listed_tests(Path::new(dir)).map(tested),
        [dir] => record(Path::new(dir)),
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
        streams: Some(Streams {
            out: Box::new(Standard(std::io::stdout())),
            err: Box::new(Standard(std::io::stderr())),
        }),
        ..Host::default()
    };
    Ok(run_on(&program, u64::MAX, Clock::Real, host).outcome)
}

/// Writes what the tests' run printed. Without a report there is only what
/// something outside every test printed.
fn tested(ran: Ran) -> Outcome {
    print!("{}", ran.output.stdout);
    eprint!("{}", ran.output.stderr);
    ran.outcome
}

fn record(dir: &Path) -> Result<Outcome, String> {
    let Ran { outcome, output } = Record::read(dir)?.run(u64::MAX, Clock::Real)?;
    if let Outcome::Exited(_) = outcome {
        print!("{}", output.transcript());
    }
    Ok(outcome)
}

/// The status a shell gives a process that wrote to a pipe nothing reads.
const BROKEN_PIPE: i32 = 128 + 13;

/// One of the process's streams. A pipe that nothing reads ends the process,
/// as SIGPIPE ends one that Go wrote.
struct Standard<W>(W);

impl<W: Write> Write for Standard<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        ended(self.0.write(bytes))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        ended(self.0.flush())
    }
}

fn ended<T>(wrote: std::io::Result<T>) -> std::io::Result<T> {
    match wrote {
        Err(e) if e.kind() == ErrorKind::BrokenPipe => std::process::exit(BROKEN_PIPE),
        wrote => wrote,
    }
}

fn refuse(message: &str, status: u8) -> ExitCode {
    eprintln!("nomi-engine: {message}");
    ExitCode::from(status)
}
