//! `nomi-rs run <path> [args]` compiles the program that starts in the file
//! at `path` and runs it, with no Go. It is for checking the Rust compiler,
//! and is not a user's command.
//!
//! `nomi-rs build <path> <image>` writes the image instead. Both print each
//! function and test that is not in the image, with the reason, to the
//! error stream.
//!
//! It exits with the run's status, with 3 when the engine cannot run the
//! program, and with 2 when there is no image.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use nomi_build::input::Gap;
use nomi_check::arena::FileId;
use nomi_compile::load::{self, Unread};
use nomi_compile::{compile, Compiled, Refused};
use nomi_syntax::token::Pos;
use nomi_vm::{run_on, Clock, Host, Outcome, Program, Standard};

const USAGE: &str = "usage: nomi-rs run <path> [args]\n       nomi-rs build <path> <image>";

/// The depth of an expression is the depth of the calls that read it.
const STACK: usize = 256 << 20;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|x| x.to_string_lossy().into_owned())
        .collect();
    let made = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            match args[..] {
                ["run", path, ref args @ ..] => run(path, args),
                ["build", path, image] => build(path, image),
                _ => Err(USAGE.to_string()),
            }
        });
    let ran = match made.map(|thread| thread.join()) {
        Ok(Ok(ran)) => ran,
        Ok(Err(_)) => Err("the compiler panicked".to_string()),
        Err(why) => Err(why.to_string()),
    };
    match ran.map(|outcome| outcome.end()) {
        Ok((status, None)) => ExitCode::from(status as u8),
        Ok((status, Some(what))) => refuse(&what, status as u8),
        Err(what) => refuse(&what, 2),
    }
}

fn refuse(what: &str, status: u8) -> ExitCode {
    eprintln!("{what}");
    ExitCode::from(status)
}

fn run(path: &str, args: &[&str]) -> Result<Outcome, String> {
    let mut made = made(path)?;
    made.carry(nomi_compile::std::every_locale());
    let image = made.bytes()?;
    let program = match Program::load(&image) {
        Ok(program) => program,
        Err(halt) => return Ok(halt.into()),
    };
    let host = Host {
        input: Box::new(std::io::stdin()),
        args: args.iter().map(|&x| x.into()).collect(),
        output: Some(Box::new(write)),
        standard: true,
        stops_on_signals: true,
        ..Host::default()
    };
    Ok(run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome)
}

fn build(path: &str, image: &str) -> Result<Outcome, String> {
    let made = made(path)?;
    std::fs::write(image, made.bytes()?).map_err(|e| format!("{image}: {e}"))?;
    Ok(Outcome::Exited(0))
}

fn made(path: &str) -> Result<Compiled, String> {
    let std = nomi_compile::std::sources();
    let std = std.map_err(|why| format!("std: {}", why.at(Pos::default()).message))?;
    let loaded = load::program(&std, Path::new(path)).map_err(|why| match why {
        Unread::Refused(path, why) => {
            let why = why.at(Pos::default());
            let (path, pos) = (path.display(), why.pos);
            format!("{path}:{}:{}: {}", pos.line, pos.col, why.message)
        }
        Unread::Disk(why) => why,
    })?;
    let paths = loaded.paths.iter();
    let names: BTreeMap<FileId, String> = paths
        .map(|(&file, at)| (file, at.display().to_string()))
        .collect();
    let root = loaded.root.display().to_string();
    compile(&loaded.sources, &names, &root).map_err(|why| match why {
        Refused::Checker(lines) => lines.join("\n"),
        Refused::Builder(Gap(why)) => format!("no image: {why}"),
    })
}

/// Writes to one of the process's streams, for a reader to see at once.
fn write(on: Standard, octets: &[u8]) {
    let to: &mut dyn Write = match on {
        Standard::Output => &mut std::io::stdout(),
        Standard::Error => &mut std::io::stderr(),
    };
    let _ = to.write_all(octets).and_then(|()| to.flush());
}
