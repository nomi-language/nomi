//! `nomi run`: compiles a program and runs it (cmd/nomi/main.go,
//! internal/vmcmd).

use std::path::Path;
use std::sync::Arc;

use nomi_check::diagnostic::Diagnostic;
use nomi_host::is_colored;
use nomi_vm::{run_on, write_standard, Clock, Host, Program};

use super::build::draws;
use super::files::{self, shown};
use super::program::For;
use super::watch::watch;
use super::{is_flag, program, refused, say, takes_all_calls, unknown_flag, web, Ended, Standard};

pub const USAGE: &str = "usage: nomi run [--profile[=<file>]] [file|dir] [args]
       nomi run --watch [file|dir] [args]
       nomi run --web [--port N] [--open] [--static <dir>] [file|dir]

With no file or directory, it runs the package the current directory is
in: the one entry point its nomi.toml lists. The program's arguments follow a
file or directory, as in nomi run . a b.";

pub(super) const WATCH: &str = "--watch";

const PROFILE: &str = "--profile";

/// What says in the environment how a run is profiled. The program and what it
/// starts are given it too.
const PROFILED: &str = "NOMI_PROFILE";

/// The flags that serve the program to a browser (`web::serve`).
const OF_THE_WEB: &[&str] = &["--web", "--open", "--port", "--static"];

pub(super) const WATCH_WITH_WEB: &str = "nomi run: --watch and --web cannot be combined; --web rebuilds and reloads on every change already";

/// What a program that `nomi build --no-vm` wrote starts with.
const IMAGE_FILE: &[u8] = b"NOMIC\0\0\0";

pub fn run(args: &[String]) -> Ended {
    let name = |x: &str| x.split('=').next().unwrap_or_default().to_string();
    let own = args.iter().take_while(|x| is_flag(x)).count();
    if args[..own].iter().any(|x| OF_THE_WEB.contains(&&*name(x))) {
        return web::serve::command(args);
    }
    let (flags, args) = args.split_at(own);
    let flags: Vec<_> = flags.iter().filter(|x| !takes_all_calls(x)).collect();
    let (profile, flags): (Vec<_>, Vec<_>) = flags.into_iter().partition(|x| name(x) == PROFILE);
    if let Some(flag) = profile.last() {
        let file = flag.split_once('=').map_or("", |(_, file)| file);
        std::env::set_var(PROFILED, if file.is_empty() { "1" } else { file });
    }
    let is_watched = flags.iter().any(|x| *x == WATCH);
    if let Some(flag) = flags.iter().find(|x| **x != WATCH) {
        return Err(unknown_flag("nomi run", flag, USAGE));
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
        say(Standard::Error, &why.text(is_colored(Standard::Error)));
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
        Ok((image, _)) => image,
        Err(why) => return failed(why),
    };
    if let Some(why) = draws("nomi run", &image, entry) {
        // A page takes no arguments.
        return match host.standard && host.args.is_empty() {
            true => web::serve::drawing(entry),
            false => Err(why),
        };
    }
    let region = image.region()?;
    let outcome = match Program::of(image.image, &region) {
        Err(halt) => halt.into(),
        Ok(program) => {
            drop(region);
            let profile = std::env::var_os(PROFILED).unwrap_or_default();
            let program = program.profiled(&profile.to_string_lossy(), below_here);
            run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome
        }
    };
    let (status, why) = outcome.end();
    if let Some(why) = why {
        say(Standard::Error, &why);
    }
    Ok(status as u8)
}

/// A file as a profile shows it: from the working directory when it is below
/// that, as the image names it then, and else by its last part.
fn below_here(file: &str) -> &str {
    let path = Path::new(file);
    match path.is_absolute() {
        true => path.file_name().and_then(|x| x.to_str()).unwrap_or(file),
        false => file,
    }
}
