//! `nomi build`: writes a program as an executable, which is the engine's with
//! the program's image after it. `engine` finds the engine of its target.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use nomi_check::arena::FileId;
use nomi_check::rules::leftovers::{leftovers, Leftover};
use nomi_effects::{class_uses, unsupported, Class};
use nomi_host::is_colored;
use nomi_project::files::slashed;
use nomi_text::quote::quote;
use nomi_vm::{attached_trailer, compiled_head};

use super::engine::{host, suffix, Engine, SYSTEMS, WASM};
use super::files::{self, shown};
use super::program::{self, Checked, For, Unmade};
use super::{is_flag, refused, say, takes_all_calls, unknown_flag, wasi, web};
use super::{Ended, Standard, Words};
use crate::load::Loaded;
use crate::typescript::for_page;
use crate::Compiled;

pub const USAGE: &str = "usage: nomi build [file|dir] [-o <out>] [--target <os>/<arch> | --web [--static <dir>] | --no-vm] [--allow-unsupported <class>]

With no file or directory, it builds the package the current directory is
in: the one entry point its nomi.toml lists.";

/// What `--allow-unsupported` names. No system lacks any of them.
const CLASSES: [&str; 5] = ["files", "processes", "network", "connect", "listen"];

struct Options {
    path: String,
    out: Option<String>,
    form: Form,
    /// What `--allow-unsupported` names.
    allowed: Vec<String>,
}

/// What a build writes.
enum Form {
    /// An executable of this system.
    Executable(String),
    /// A module that a WASI runtime runs.
    Wasi,
    /// A folder for a page, with the folder that `--static` names.
    Web(Option<String>),
    /// A compiled program, for an engine that has none.
    Compiled,
    /// The image alone, which is what a check of the compiler reads.
    Image,
}

fn options(args: &[String]) -> Result<Options, String> {
    let (mut path, mut out, mut target) = (None, None, None);
    let (mut web, mut no_vm, mut is_image) = (false, false, false);
    let (mut folder, mut allowed) = (None, Vec::new());
    let mut words = Words::of(args);
    while let Some(word) = words.next() {
        let needs = || format!("nomi build: {word} needs a value\n{USAGE}");
        match word {
            _ if takes_all_calls(word) => {}
            "--web" => web = true,
            "--no-vm" => no_vm = true,
            "--image" => is_image = true,
            "--target" => target = Some(target_of("nomi build", words.next().ok_or_else(needs)?)?),
            _ => {
                if let Some(to) = words.value(word, "-o") {
                    out = Some(to.ok_or_else(needs)?.to_string());
                } else if let Some(class) = words.value(word, "--allow-unsupported") {
                    let class = class.ok_or_else(needs)?;
                    if !CLASSES.contains(&class) {
                        let (all, class) = (CLASSES.join(", "), quote(class.as_bytes()));
                        return Err(format!("nomi build: --allow-unsupported takes an effect class ({all}); got {class}"));
                    }
                    allowed.push(class.to_string());
                } else if let Some(dir) = words.value(word, "--static") {
                    let dir = dir.ok_or_else(needs)?;
                    if dir.is_empty() {
                        return Err(format!("nomi build: --static takes a folder\n{USAGE}"));
                    }
                    folder = Some(dir.to_string());
                } else if is_flag(word) {
                    return Err(unknown_flag("nomi build", word, USAGE));
                } else if path.is_some() {
                    let word = quote(word.as_bytes());
                    return Err(format!("nomi build: unexpected argument {word}\n{USAGE}"));
                } else {
                    path = Some(word.to_string());
                }
            }
        }
    }
    let wrong = match (no_vm, web, folder.is_some(), &target) {
        (true, true, ..) | (true, _, true, _) => {
            format!("nomi build: --no-vm and --web are different outputs; pick one\n{USAGE}")
        }
        (true, .., Some(_)) => format!("nomi build --no-vm: a compiled program runs on every target's nomi-vm, so it takes no --target\n{USAGE}"),
        (false, false, true, _) => format!("nomi build: --static needs --web\n{USAGE}"),
        (_, true, _, Some(x)) if x != "js/wasm" => {
            format!("nomi build: --web builds for js/wasm, so it cannot take --target {x}")
        }
        _ => {
            let form = match &target {
                _ if no_vm => Form::Compiled,
                _ if web => Form::Web(folder),
                _ if is_image => Form::Image,
                Some(x) if x == WASM => Form::Wasi,
                _ => {
                    let target = target.map(|x| system("nomi build", x)).transpose()?;
                    Form::Executable(target.unwrap_or_else(host))
                }
            };
            return Ok(Options {
                path: path.unwrap_or_else(files::here),
                out,
                form,
                allowed,
            });
        }
    };
    Err(wrong)
}

pub(super) fn target_of(cmd: &str, text: &str) -> Result<String, String> {
    let named = text.split_once('/');
    match named.filter(|(os, arch)| !os.is_empty() && !arch.is_empty()) {
        Some(_) => Ok(text.to_string()),
        None => {
            let text = quote(text.as_bytes());
            Err(format!(
                "{cmd}: --target takes <os>/<arch>, such as linux/amd64; got {text}"
            ))
        }
    }
}

/// The system `target` when there is an engine for it, or the refusal by `cmd`.
pub(super) fn system(cmd: &str, target: String) -> Result<String, String> {
    if target == host() || SYSTEMS.contains(&&*target) {
        return Ok(target);
    }
    if target == "js/wasm" {
        let why = "a page runs what nomi build --web writes, and Node a wasip1/wasm module";
        return Err(refused(cmd, &format!("--target {target}: {why}")));
    }
    let all = SYSTEMS.join(", ");
    Err(format!(
        "{cmd}: there is no engine for {target}; the targets are {all} and {WASM}"
    ))
}

pub fn build(args: &[String]) -> Ended {
    let Options {
        path,
        out,
        form,
        allowed,
    } = options(args)?;
    let suffix = match &form {
        Form::Executable(target) => suffix(target),
        Form::Wasi => ".wasm",
        Form::Compiled => ".nomic",
        Form::Web(_) => "-web",
        Form::Image => ".image",
    };
    let out = PathBuf::from(out.unwrap_or_else(|| name_of(&path) + suffix));
    let entry = files::program("build", USAGE, &path)?;
    if let Form::Web(folder) = form {
        return web::build(&entry, folder.as_deref(), &out, &allowed);
    }
    if out.is_dir() {
        let out = slashed(&out);
        return Err(format!("nomi build: {out} is a directory, so the program cannot be written there; name the file to write with -o"));
    }
    let mut is_reactor = false;
    let made = match &form {
        Form::Executable(target) => executable_of(&entry, target),
        Form::Wasi => wasi::module_of(&entry, &allowed).map(|(module, is)| {
            is_reactor = is;
            vec![module]
        }),
        Form::Compiled => program::read(&entry).and_then(|x| compiled_of(x, &entry)),
        _ => image_of(&entry, Caller::Command).and_then(|x| Ok(vec![bytes_of(&x.0)?])),
    };
    let parts = match made {
        Ok(parts) => parts,
        Err(why) => {
            say(Standard::Error, &why.text(is_colored(Standard::Error)));
            return Ok(why.status());
        }
    };
    let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    let wrote = write_whole(&out, &parts, !matches!(form, Form::Image | Form::Compiled));
    wrote.map_err(|e| format!("nomi build: {}", files::refusal("open", &out, &e)))?;
    if is_reactor {
        wasi::write_loader(&out).map_err(|why| format!("nomi build: {why}"))?;
    }
    Ok(0)
}

/// The octets of an image that a build writes.
pub(super) fn bytes_of(image: &Compiled) -> Result<Vec<u8>, Unmade> {
    let octets = image.bytes();
    octets.map_err(|why| Unmade::Other(format!("nomi build: {why}")))
}

/// The parts of the compiled program `loaded`, which starts in the file at
/// `entry`. What the engine that runs it cannot do is not known here.
pub fn compiled_of(loaded: Loaded, entry: &Path) -> Result<Vec<Vec<u8>>, Unmade> {
    let (image, _) = image_of_loaded(loaded, entry, Caller::Host)?;
    let compiles = !image.image[image.image.root].is_empty();
    let image = bytes_of(&image)?;
    Ok(vec![compiled_head(image.len(), compiles), image])
}

/// The parts of the executable for the system `target` of the program in the
/// file at `entry`.
fn executable_of(entry: &Path, target: &str) -> Result<Vec<Vec<u8>>, Unmade> {
    let (image, _) = image_of(entry, Caller::Command)?;
    let command = format!("nomi build --target {target}");
    if let Some(why) = draws((&command, target), &image, entry) {
        return Err(why.into());
    }
    // Only the image of a program that uses std::compiler names a root.
    let compiles = !image.image[image.image.root].is_empty();
    let own = |why: String| Unmade::Other(format!("nomi build: {why}"));
    let image = bytes_of(&image)?;
    let engine = Engine::of(target, compiles).read().map_err(own)?;
    let trailer = attached_trailer(engine.len() as u64, image.len() as u64);
    Ok(vec![engine, image, trailer])
}

/// The refusal by `command` of the program in the file at `entry` when it
/// draws, which no `target` with an executable can show.
pub(super) fn draws(
    (command, target): (&str, &str),
    image: &Compiled,
    entry: &Path,
) -> Option<String> {
    let uses = class_uses(&image.image, false, &[Class::Display]);
    unsupported(command, target, &shown(entry), &uses)
}

/// The refusal by `command` of a module for `target` when the program calls
/// what is of a class that the target `lacks` and that is not `allowed`.
pub(super) fn beyond(
    (command, target, lacks): (&str, &str, &[Class]),
    image: &Compiled,
    entry: &Path,
    allowed: &[String],
) -> Option<String> {
    let lacks = lacks.iter().copied();
    let lacks: Vec<_> = lacks
        .filter(|x| allowed.iter().all(|y| y != x.name()))
        .collect();
    let uses = class_uses(&image.image, true, &lacks);
    unsupported(command, target, &shown(entry), &uses)
}

/// Whom a program is built for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Caller {
    /// What only runs its `main`.
    Command,
    /// A page, which calls what it exports.
    Page,
    /// The host of a reactor, which answers its own `host fn`s too.
    Host,
}

/// The image that a build of the program in the file at `entry` writes `by`
/// whom it is run, and its `nomi.d.ts` when that calls what it exports.
pub(super) fn image_of(entry: &Path, by: Caller) -> Result<(Compiled, String), Unmade> {
    image_of_loaded(program::read(entry)?, entry, by)
}

/// [`image_of`] a program whose files are read.
fn image_of_loaded(loaded: Loaded, entry: &Path, by: Caller) -> Result<(Compiled, String), Unmade> {
    // It names no directory of the machine it was built on.
    let root = loaded.root.clone();
    let name = |path: &Path| match path.strip_prefix(&root) {
        Ok(below) => slashed(below),
        Err(_) => {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        }
    };
    let is_called = by != Caller::Command;
    let checked = match by == Caller::Host && loaded.has_exports() {
        true => program::checked_for_a_host(loaded)?,
        false => program::checked(loaded)?,
    };
    let main = match is_called && checked.loaded.is_exports_alone() {
        true => Ok(()),
        false => checked.loaded.require_main("build"),
    };
    main.and_then(|()| no_leftovers(&checked))
        .map_err(|why| format!("nomi build: {why}"))?;
    let refused_by_a_build = checked.refused_by_a_build();
    if !refused_by_a_build.is_empty() {
        return Err(Unmade::Errors(refused_by_a_build));
    }
    if !is_called {
        let made = checked.image(&name, For::Build);
        return made.map(|(image, _)| (image, String::new()));
    }
    let called = entry.file_name().unwrap_or_default().to_string_lossy();
    let declared = for_page(&called, &checked.loaded, &checked.program);
    let made = checked.image(
        &name,
        match by {
            Caller::Page => For::Page,
            _ => For::Calls,
        },
    );
    made.map(|(image, _)| (image, declared))
}

/// What a program's executable is called: as its file without `.nomi`, or as
/// its package's directory.
fn name_of(path: &str) -> String {
    let whole = files::whole(Path::new(path));
    let name = whole.file_name().unwrap_or_default().to_string_lossy();
    match whole.is_dir() {
        true => name.into_owned(),
        false => name.strip_suffix(".nomi").unwrap_or(&name).to_string(),
    }
}

/// Writes `parts` as the file `out`, through one beside it, so that a build
/// that fails leaves nothing and an older file is replaced whole.
pub(super) fn write_whole(out: &Path, parts: &[&[u8]], runs: bool) -> std::io::Result<()> {
    let out = files::whole(out);
    let name = out.file_name().unwrap_or_default().to_string_lossy();
    let beside = out.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let write = || {
        let mut file = File::create(&beside)?;
        parts.iter().try_for_each(|x| file.write_all(x))?;
        #[cfg(unix)]
        if runs {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        drop(file);
        std::fs::rename(&beside, &out)
    };
    let _ = runs;
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

/// How much of what a `dbg` shows the refusal has.
const SHOWN: usize = 40;

/// The error of a program with a `todo` or a `dbg` in any of its files. An
/// executable is a release, and neither is for one.
fn no_leftovers(checked: &Checked) -> Result<(), String> {
    let (sources, program) = (&checked.loaded.sources, &checked.program);
    let (mut todos, mut dbgs, mut out) = (0, 0, String::new());
    let mut files: Vec<(&FileId, &PathBuf)> = checked.loaded.paths.iter().collect();
    files.sort_by_key(|x| (Some(*x.0) != sources.entry, x.1));
    for (&file, path) in files {
        for (pos, of) in leftovers(sources, program, file) {
            let text = match of {
                Leftover::Todo(reason) => {
                    todos += 1;
                    match reason {
                        Some(reason) => format!("todo {}", quote(reason.as_bytes())),
                        None => "todo".to_string(),
                    }
                }
                Leftover::Dbg(shown) => {
                    dbgs += 1;
                    match shown.map(|x| one_line(&nomi_format::render_node(x))) {
                        Some(shown) if !shown.is_empty() => format!("dbg {shown}"),
                        _ => "|> dbg".to_string(),
                    }
                }
            };
            out += &format!("\n  {}:{}:{} {text}", shown(path), pos.line, pos.col);
        }
    }
    if out.is_empty() {
        return Ok(());
    }
    let count = |n: usize, noun: &str| match n {
        0 => None,
        1 => Some(format!("1 {noun}")),
        n => Some(format!("{n} {noun}s")),
    };
    let counts: Vec<String> = [count(todos, "todo"), count(dbgs, "dbg")]
        .into_iter()
        .flatten()
        .collect();
    let verb = if todos + dbgs == 1 {
        "remains"
    } else {
        "remain"
    };
    Err(format!("{} {verb}:{out}", counts.join(" and ")))
}

/// `text`, an expression as the formatter writes it, on one line and cut to
/// [`SHOWN`] characters.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.starts_with([')', ']', '}']) {
            if out.ends_with(',') {
                out.pop();
            }
        } else if !line.is_empty() && !out.is_empty() && !out.ends_with(['(', '[', '{']) {
            out.push(' ');
        }
        out += &line;
    }
    match out.char_indices().nth(SHOWN) {
        Some((at, _)) => format!("{}...", &out[..at]),
        None => out,
    }
}
