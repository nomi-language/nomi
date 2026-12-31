//! The programs of the specification: each block of `docs/spec.md` that has a
//! `main` at the start of a line and leaves nothing out. What one prints is in
//! its comments, which nothing reads, so there is no record of it. It is to
//! compile and to end well, and to print the same however it is run
//! (vmhost/spec_programs_test.go):
//!
//! - by `nomi run`;
//! - under a debugger that has no breakpoint, whose code is linked with a step
//!   before each statement and each name in a cell of its own;
//! - from the image that `nomi build` attaches to an executable, which has only
//!   what `main` reaches. The image is run here and not by the engine's binary,
//!   which a test of this package does not build. A program with a `todo` or a
//!   `dbg` is one that `nomi build` refuses.
//!
//! The other blocks are parts of programs, and are held to parse
//! (`rust/nomi-repo`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use nomi_compile::command::program::{checked, read, For};
use nomi_docgen::markdown::{fences, Fence};
use nomi_host::FileSystem;
use nomi_vm::{run_on, Clock, Host, Program as Linked, Ran};
use nomi_vm::{DebugSession, Debugged, Debuggee, Debugger, Exceptions, Pumped};

use crate::commands::Commands;
use crate::pages::shown::has;
use crate::records::{Program, Record};
use crate::tour::in_a_directory;

/// What a program is called, in the directory it is run in.
const MAIN: &str = "main.nomi";

/// How the refusal of a program with a `todo` or a `dbg` starts.
const LEFTOVERS: &str = r"nomi build: \d+ (todo|dbg)s?\b";

/// How long a program that is debugged may wait for something that no time
/// brings.
const LIMIT: Duration = Duration::from_secs(60);

/// How many steps run between two looks at a program that is debugged.
const STEPS: u64 = 100_000;

/// What came of the programs.
pub struct Counts {
    pub all: usize,
    /// Those that `nomi build` takes.
    pub built: usize,
    /// Those that are not as they are to be, each printed.
    pub wrong: usize,
}

/// The programs of the specification's text.
fn programs(text: &str) -> Vec<Fence<'_>> {
    let mut blocks = fences(text);
    blocks.retain(|x| {
        let has_main = x.text.lines().any(|x| x.starts_with("fn main("));
        x.language() == "nomi" && has_main && !x.text.contains("...")
    });
    blocks
}

pub fn run(commands: &Commands, repository: &Path) -> Result<Counts, String> {
    let text = fs::read_to_string(repository.join("docs/spec.md"));
    let text = text.map_err(|why| format!("docs/spec.md: {why}"))?;
    let blocks = programs(&text);
    let ran = crate::each(&blocks, |block| hold(commands, &block.text));
    let mut counts = Counts {
        all: blocks.len(),
        built: 0,
        wrong: 0,
    };
    for (block, ran) in blocks.iter().zip(ran) {
        match ran {
            Ok(is_built) => counts.built += usize::from(is_built),
            Err(why) => {
                counts.wrong += 1;
                println!("docs/spec.md:{}: {why}", block.line);
            }
        }
    }
    Ok(counts)
}

/// Runs a program each way. Answers whether it is one that is built.
fn hold(commands: &Commands, text: &str) -> Result<bool, String> {
    let files = BTreeMap::from([(MAIN.to_string(), text.to_string())]);
    let command = |words: String| commands.program(&Program::new(words, &files));
    let plain = command(format!("run {MAIN}"))?;
    if plain.exit != 0 || plain.gap().is_some() {
        return Err(format!("does not run: {}", plain.transcript));
    }
    let same = |how: &str, ran: Result<Ran, String>| {
        let ran = ran.and_then(recorded);
        let ran = ran.map_err(|why| format!("{how}, it does not run: {why}"))?;
        match ran.exit == plain.exit && ran.transcript == plain.transcript {
            true => Ok(()),
            false => Err(format!(
                "{how}, it ends with {} and prints\n{}\nand by `nomi run`, with {} and\n{}",
                ran.exit, ran.transcript, plain.exit, plain.transcript
            )),
        }
    };
    in_a_directory(|root| {
        let path = root.join(MAIN);
        fs::write(&path, text).map_err(|why| format!("{MAIN}: {why}"))?;
        same("under a debugger", debugged(&path, host(root)))?;
        let image = root.join("main.image");
        let built = command(format!("build --image -o {} {MAIN}", image.display()))?;
        if built.exit != 0 {
            return match has(LEFTOVERS, &built.transcript) {
                true => Ok(false),
                false => Err(format!("is not built: {}", built.transcript)),
            };
        }
        let image = fs::read(&image).map_err(|why| format!("its image: {why}"))?;
        same("from a built image", from(&image, host(root)))?;
        Ok(true)
    })
}

/// What is around a program that is run in the directory `root`.
fn host(root: &Path) -> Host {
    Host {
        files: FileSystem::disk(Some(root.display().to_string())),
        ..Host::default()
    }
}

/// The record of a run, as a command that made it would print it.
fn recorded(ran: Ran) -> Result<Record, String> {
    let (exit, why) = ran.outcome.end();
    let mut stderr = ran.output.stderr;
    if let Some(why) = why {
        stderr.extend(format!("{why}\n").bytes());
    }
    Record::new(exit, 0, &ran.output.stdout, &stderr)
}

fn from(image: &[u8], host: Host) -> Result<Ran, String> {
    let program = Linked::load(image).map_err(|why| format!("{why:?}"))?;
    Ok(run_on(&Arc::new(program), u64::MAX, Clock::Real, host))
}

/// The run of the program at `path`, compiled as `nomi run` does, under a
/// debugger that stops it nowhere.
fn debugged(path: &Path, host: Host) -> Result<Ran, String> {
    let made = read(path).and_then(checked);
    let made = made.and_then(|x| x.image(&|_| MAIN.to_string(), For::Run));
    let (image, _) = made.map_err(|why| why.lines())?;
    let region = image.region()?;
    let program = Linked::of(image.image, &region).map_err(|why| format!("{why:?}"))?;
    let debugger = Debugger::new(program);
    debugger.set_exceptions(Exceptions {
        faults: false,
        assertions: false,
        main_errors: false,
        task_failures: false,
    });
    let (wakes, woken) = channel();
    debugger.on_wake(move || {
        let _ = wakes.send(());
    });
    let mut run = DebugSession::start(&debugger, Debuggee::Main, u64::MAX, Clock::Real, host);
    loop {
        match run.pump(STEPS) {
            Debugged::Stopped(stop) => return Err(format!("it stops: {}", stop.reason)),
            Debugged::Ran(Pumped::Quota) => {}
            Debugged::Ran(Pumped::Over) => return run.ran().ok_or("it has no end".to_string()),
            Debugged::Ran(Pumped::Idle(time)) => {
                let is_woken = woken.recv_timeout(time.unwrap_or(LIMIT)).is_ok();
                if time.is_none() && !is_woken {
                    return Err("it waits, and nothing comes".to_string());
                }
            }
        }
    }
}
