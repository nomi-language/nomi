//! `nomi run`: compiles a program and runs it.

use std::path::Path;
use std::sync::Arc;

use nomi_check::diagnostic::Diagnostic;
use nomi_host::{is_colored, standard_input};
use nomi_project::files::slashed;
use nomi_syntax::highlight;
use nomi_vm::{
    compiled_image, compiled_program, run_on, write_standard, Clock, Host, Outcome, Program,
    COMPILED,
};

use super::build::draws;
use super::files::{self, shown};
use super::program::For;
use super::watch::watch;
use super::{engine, is_flag, program, say, takes_all_calls, unknown_flag, web, Ended, Standard};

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

/// `nomi run --watch`.
fn watched(path: &str, args: &[String]) -> Ended {
    if files::starts_with(Path::new(path), &COMPILED) {
        let path = slashed(Path::new(path));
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
    let host = Host {
        input: standard_input(),
        args: args.to_vec(),
        output: Some(Box::new(write_standard)),
        standard: true,
        highlight: Some(highlight::source),
        stops_on_signals: true,
        ..Host::default()
    };
    if !files::starts_with(Path::new(path), &COMPILED) {
        return run_in(&files::program("run", USAGE, path)?, host);
    }
    let own = |why| format!("nomi run: {why}");
    let read = std::fs::read(path);
    let data = read.map_err(|e| own(files::refusal("open", Path::new(path), &e)))?;
    let image = compiled_image(&slashed(Path::new(path)), &data).map_err(own)?;
    let program = compiled_program(image, None).map_err(|why| format!("nomi: {why}"))?;
    drop(data);
    Ok(run_whole(program, host))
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
    if let Some(why) = draws(("nomi run", &engine::host()), &image, entry) {
        // A page takes no arguments.
        return match host.standard && host.args.is_empty() {
            true => web::serve::drawing(entry),
            false => Err(why),
        };
    }
    let region = image.region()?;
    let program = Program::of(image.image, &region);
    drop(region);
    Ok(match program {
        Ok(program) => run_whole(program, host),
        Err(halt) => ended(halt.into()),
    })
}

/// Runs `program` and answers its status.
fn run_whole(program: Program, host: Host) -> u8 {
    let profile = std::env::var_os(PROFILED).unwrap_or_default();
    let program = program.profiled(&profile.to_string_lossy(), below_here);
    ended(run_on(&Arc::new(program), u64::MAX, Clock::Real, host).outcome)
}

/// Says why a program failed, and answers its status.
fn ended(outcome: Outcome) -> u8 {
    let (status, why) = outcome.end();
    if let Some(why) = why {
        say(Standard::Error, &why);
    }
    status as u8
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
