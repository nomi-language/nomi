//! `nomi run`: compiles a program and runs it (cmd/nomi/main.go,
//! internal/vmcmd).

use std::path::Path;
use std::sync::Arc;

use nomi_check::diagnostic::Diagnostic;
use nomi_vm::{run_on, write_standard, Clock, Host, Program};

use super::files::{self, shown};
use super::program::For;
use super::watch::watch;
use super::{is_flag, program, refused, say, takes_all_calls, unknown_flag, Ended, Standard};

pub const USAGE: &str = "usage: nomi run [--profile[=<file>]] [file|dir] [args]
       nomi run --watch [file|dir] [args]
       nomi run --web [--port N] [--open] [--static <dir>] [file|dir]

With no file or directory, it runs the package the current directory is
in: the one entry point its nomi.toml lists. The program's arguments follow a
file or directory, as in nomi run . a b.";

const WATCH: &str = "--watch";

/// The flags of the Go command that are not here.
const ABSENT: &[&str] = &["--profile"];

/// So are those that serve the program to a browser.
const OF_THE_WEB: &[&str] = &["--web", "--open", "--port", "--static"];

const WATCH_WITH_WEB: &str = "nomi run: --watch and --web cannot be combined; --web rebuilds and reloads on every change already";

/// What a program that `nomi build --no-vm` wrote starts with.
const IMAGE_FILE: &[u8] = b"NOMIC\0\0\0";

pub fn run(args: &[String]) -> Ended {
    let own = args.iter().take_while(|x| is_flag(x)).count();
    let (flags, args) = args.split_at(own);
    let flags: Vec<_> = flags.iter().filter(|x| !takes_all_calls(x)).collect();
    let is_watched = flags.iter().any(|x| *x == WATCH);
    let name = |x: &str| x.split('=').next().unwrap_or_default().to_string();
    if is_watched && flags.iter().any(|x| OF_THE_WEB.contains(&&*name(x))) {
        return Err(WATCH_WITH_WEB.into());
    }
    if let Some(flag) = flags.iter().find(|x| **x != WATCH) {
        let name = name(flag);
        return Err(
            match ABSENT.contains(&&*name) || OF_THE_WEB.contains(&&*name) {
                true => refused("nomi run", &name),
                false => unknown_flag("nomi run", flag, USAGE),
            },
        );
    }
    let here = files::here();
    let (path, args) = match args.split_first() {
        Some((path, args)) => (path, args),
        None => (&here, args),
    };
    match is_watched {
        true => watched(path, args),
        false => program(path, args),
    }
}

/// `nomi run --watch` (`runWatch` in cmd/nomi/watch_cmd.go).
fn watched(path: &str, args: &[String]) -> Ended {
    if files::starts_with(Path::new(path), IMAGE_FILE) {
        return Err(format!("nomi run --watch: {path} is a compiled program, with no source to watch; watch the .nomi file it was built from"));
    }
    let entry = files::program("run", USAGE, path)?;
    watch(
        || vec![entry.clone()],
        || files::of_a_program(&entry),
        |stopper, input| {
            let host = Host {
                input,
                args: args.to_vec(),
                output: Some(Box::new(write_standard)),
                stopper: stopper.clone(),
                ..Host::default()
            };
            run_in(&entry, host)
        },
    )
}

/// Runs the program that `path` names, with the arguments `args`.
pub fn program(path: &str, args: &[String]) -> Ended {
    if std::env::var_os("NOMI_PROFILE").is_some_and(|x| !x.is_empty()) {
        return Err(refused("nomi run", "--profile"));
    }
    if files::starts_with(Path::new(path), IMAGE_FILE) {
        return Err(refused("nomi run", "a compiled program (.nomic)"));
    }
    let entry = files::program("run", USAGE, path)?;
    let host = Host {
        input: Box::new(std::io::stdin()),
        args: args.to_vec(),
        output: Some(Box::new(write_standard)),
        standard: true,
        stops_on_signals: true,
        ..Host::default()
    };
    run_in(&entry, host)
}

/// Runs the program that starts in the file `entry`, with `host` around it.
fn run_in(entry: &Path, host: Host) -> Ended {
    let failed = |why: program::Unmade| {
        say(Standard::Error, &why.text());
        Ok(why.status())
    };
    let checked = program::read(entry).and_then(program::checked);
    let checked = match checked {
        Ok(checked) => checked,
        Err(why) => return failed(why),
    };
    program::warn(&checked.warnings(Diagnostic::is_of_a_run));
    let main = checked.loaded.require_main("run");
    main.map_err(|why| format!("nomi run: {why}"))?;
    let image = match checked.image(&|x| shown(x), For::Run) {
        Ok((image, _)) => image.bytes()?,
        Err(why) => return failed(why),
    };
    let outcome = match Program::load(&image) {
        Err(halt) => halt.into(),
        Ok(program) => {
            drop(image);
            run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome
        }
    };
    let (status, why) = outcome.end();
    if let Some(why) = why {
        say(Standard::Error, &why);
    }
    Ok(status as u8)
}
