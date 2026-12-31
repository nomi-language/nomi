//! The command of the engine's binaries.
//!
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
//! `nomi-engine debug <image> [args]` runs a program's image, or its tests,
//! for a debugger, which talks to it over file descriptors 3 and 4
//! (this crate's documentation, "The debugger's protocol").
//!
//! An engine that `nomi build` attached a program to runs that program as `run`
//! does, and every argument is the program's. `NOMI_PROFILE` profiles it. Built
//! for WebAssembly the engine is `nomi-engine.wasm`, a command of a WASI runtime,
//! which has the program in its memory.
//!
//! `nomi-engine-compiler` is the same command in a binary that has the
//! compiler, which it registers first ([`nomi_host::compile_with`]).
//!
//! Each exits with the run's status, with 3 when the engine does not run the
//! program yet, and with 2 when it could not try.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use crate::debug::base;
use crate::{
    attached_image, attached_to_module, compiled_image, compiled_program, run_listed_tests, run_on,
    write_standard, Clock, Host, Outcome, Pace, Program, Ran, Record, Standard, COMPILED,
};
#[cfg(unix)]
use crate::{debug_over, Wires};

const USAGE: &str = "usage: nomi-engine run <image> [args]\n       nomi-engine <program.nomic> [args]\n       nomi-engine debug <image> [args]\n       nomi-engine test <directory>\n       nomi-engine [--workers <n>] <record directory>";

/// Does what the words after the program's name ask for, or runs the program
/// attached to this executable, and answers the status to exit with.
pub fn engine() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let ran = match attached() {
        Ok(Some(image)) => run_attached(image, &args),
        Ok(None) => match command(&args) {
            Some(ran) => ran,
            None => return refuse(USAGE, 2),
        },
        Err(error) => Err(error),
    };
    match ran.map(|outcome| outcome.end()) {
        Ok((status, None)) => ExitCode::from(status as u8),
        Ok((status, Some(what))) => refuse(&what, status as u8),
        Err(error) => refuse(&error, 2),
    }
}

/// Runs what the arguments ask for, or answers `None` when that is nothing.
fn command(args: &[OsString]) -> Option<Result<Outcome, String>> {
    Some(match args {
        [mode, image, args @ ..] if mode == "run" => read(image).map(|image| run(image, args, "")),
        [mode, image, args @ ..] if mode == "debug" => {
            read(image).and_then(|image| debug(&image, args))
        }
        [mode, dir] if mode == "test" => run_listed_tests(Path::new(dir)).map(tested),
        [path, args @ ..] if is_compiled(path) => compiled(path, args),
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

fn read(image: &OsString) -> Result<Vec<u8>, String> {
    let path = Path::new(image);
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether the file at `path` is what `nomi build --no-vm` writes.
fn is_compiled(path: &OsString) -> bool {
    let mut head = Vec::new();
    let read = File::open(path).and_then(|x| x.take(8).read_to_end(&mut head));
    read.is_ok() && head == COMPILED
}

fn compiled(path: &OsString, args: &[OsString]) -> Result<Outcome, String> {
    let program = compiled_program(
        compiled_image(&path.to_string_lossy(), &read(path)?)?,
        false,
    )?;
    Ok(run_program(program, args))
}

/// The program `nomi build` attached to this executable. An executable that
/// cannot be found or read has none.
fn attached() -> Result<Option<Vec<u8>>, String> {
    if cfg!(target_family = "wasm") {
        return Ok(attached_to_module().map(<[u8]>::to_vec));
    }
    let exe = std::env::current_exe().and_then(File::open);
    exe.map_or(Ok(None), |mut exe| attached_image(&mut exe))
}

fn run_attached(image: Vec<u8>, args: &[OsString]) -> Result<Outcome, String> {
    let profile = std::env::var_os("NOMI_PROFILE").unwrap_or_default();
    Ok(run(image, args, &profile.to_string_lossy()))
}

fn run(image: Vec<u8>, args: &[OsString], profile: &str) -> Outcome {
    let program = match Program::load(&image) {
        Ok(program) => program.profiled(profile, base),
        Err(halt) => return halt.into(),
    };
    drop(image);
    run_program(program, args)
}

fn run_program(program: Program, args: &[OsString]) -> Outcome {
    let host = Host {
        standard: true,
        stops_on_signals: true,
        ..host(args)
    };
    run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome
}

fn host(args: &[OsString]) -> Host {
    Host {
        input: Box::new(std::io::stdin()),
        args: args.iter().map(|a| a.to_string_lossy().into()).collect(),
        output: Some(Box::new(write_standard)),
        ..Host::default()
    }
}

/// Runs a program under the debugger at the other ends of descriptors 3 and 4.
#[cfg(unix)]
fn debug(image: &[u8], args: &[OsString]) -> Result<Outcome, String> {
    let open = |at: &str, write: bool| {
        let file = File::options().read(!write).write(write).open(at);
        file.map_err(|e| format!("no debugger on {at}: {e}"))
    };
    let wires = Wires {
        requests: Box::new(open("/dev/fd/3", false)?),
        events: Box::new(open("/dev/fd/4", true)?),
    };
    match Program::load(image) {
        Ok(program) => debug_over(program, host(args), wires),
        Err(halt) => Ok(halt.into()),
    }
}

/// A process is given no other descriptors here than its standard streams.
#[cfg(not(unix))]
fn debug(_: &[u8], _: &[OsString]) -> Result<Outcome, String> {
    Err("a program is debugged on Unix systems only".to_owned())
}

/// Writes what the tests' run printed. Without a report there is only what
/// something outside every test printed.
fn tested(ran: Ran) -> Outcome {
    write_standard(Standard::Output, &ran.output.stdout);
    write_standard(Standard::Error, &ran.output.stderr);
    ran.outcome
}

fn record(dir: &Path, pace: Pace) -> Result<Outcome, String> {
    let Ran { outcome, output } = Record::read(dir)?.run(u64::MAX, pace)?;
    if let Outcome::Exited(_) = outcome {
        write_standard(Standard::Output, &output.transcript());
    }
    Ok(outcome)
}

fn refuse(message: &str, status: u8) -> ExitCode {
    let line = format!("nomi-engine: {message}\n");
    write_standard(Standard::Error, line.as_bytes());
    ExitCode::from(status)
}
