//! `nomi build`: writes a program as an executable, which is the engine's with
//! the program's image after it (cmd/nomi/build.go).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use nomi_check::arena::FileId;
use nomi_check::rules::leftovers::{leftovers, Leftover};
use nomi_effects::{class_uses, unsupported, Class};
use nomi_host::is_colored;
use nomi_text::quote::quote;
use nomi_vm::{attached_trailer, compiled_head};

use super::files::{self, shown};
use super::program::{self, Checked, For, Unmade};
use super::{is_flag, refused, say, takes_all_calls, unknown_flag, wasi, web};
use super::{Ended, Standard, Words};
use crate::typescript::for_page;
use crate::Compiled;

pub const USAGE: &str = "usage: nomi build [file|dir] [-o <out>] [--target <os>/<arch> | --web [--static <dir>] | --no-vm] [--allow-unsupported <class>]

With no file or directory, it builds the package the current directory is
in: the one entry point its nomi.toml lists.";

/// What `--allow-unsupported` names. The machine that runs the build lacks
/// none of them.
const CLASSES: [&str; 5] = ["files", "processes", "network", "connect", "listen"];

/// Names the binary of the engine.
const ENGINE: &str = "NOMI_ENGINE_BIN";

struct Options {
    path: String,
    out: Option<String>,
    form: Form,
    /// What `--allow-unsupported` names.
    allowed: Vec<String>,
}

/// What a build writes.
enum Form {
    /// An executable of this machine.
    Executable,
    /// A module that a WASI runtime runs.
    Wasi,
    /// A folder for a page, with the folder that `--static` names.
    Web(Option<String>),
    /// A compiled program, for an engine that has none.
    Compiled,
    /// The image alone, which is what a check of the compiler reads. The Go
    /// command has no flag for it.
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
    let host = host();
    let wrong = match (no_vm, web, folder.is_some(), &target) {
        (true, true, ..) | (true, _, true, _) => {
            format!("nomi build: --no-vm and --web are different outputs; pick one\n{USAGE}")
        }
        (true, .., Some(_)) => format!("nomi build --no-vm: a compiled program runs on every target's nomi-vm, so it takes no --target\n{USAGE}"),
        (false, false, true, _) => format!("nomi build: --static needs --web\n{USAGE}"),
        (_, true, _, Some(x)) if x != "js/wasm" => {
            format!("nomi build: --web builds for js/wasm, so it cannot take --target {x}")
        }
        (_, false, _, Some(x)) if *x != host && x != wasi::TARGET => {
            no_target("nomi build", x)
        }
        _ => {
            let form = match &target {
                _ if no_vm => Form::Compiled,
                _ if web => Form::Web(folder),
                _ if is_image => Form::Image,
                Some(x) if x == wasi::TARGET => Form::Wasi,
                _ => Form::Executable,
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

/// This machine, in Go's names.
pub(super) fn host() -> String {
    format!("{}/{}", nomi_host::os(), nomi_host::arch())
}

/// The refusal by `cmd` of a target that nothing is built for.
pub(super) fn no_target(cmd: &str, target: &str) -> String {
    let why = match target {
        "js/wasm" => "a page runs what nomi build --web writes, and Node a wasip1/wasm module",
        _ => "it has the engine of this machine and of WebAssembly, and no other",
    };
    refused(cmd, &format!("--target {target}: {why}"))
}

pub fn build(args: &[String]) -> Ended {
    let Options {
        path,
        out,
        form,
        allowed,
    } = options(args)?;
    let suffix = match form {
        Form::Executable => std::env::consts::EXE_SUFFIX,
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
        let out = out.display();
        return Err(format!("nomi build: {out} is a directory, so the program cannot be written there; name the file to write with -o"));
    }
    let mut is_reactor = false;
    let made = match form {
        Form::Wasi => wasi::module_of(&entry, &allowed).map(|(module, is)| {
            is_reactor = is;
            vec![module]
        }),
        Form::Compiled => compiled_of(&entry),
        Form::Image => image_of(&entry, false).and_then(|x| Ok(vec![bytes_of(&x.0)?])),
        _ => executable_of(&entry),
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

/// The parts of the compiled program in the file at `entry`. What the engine
/// that runs it cannot do is not known here.
fn compiled_of(entry: &Path) -> Result<Vec<Vec<u8>>, Unmade> {
    let (image, _) = image_of(entry, true)?;
    let compiles = !image.image[image.image.root].is_empty();
    let image = bytes_of(&image)?;
    Ok(vec![compiled_head(image.len(), compiles), image])
}

/// The parts of the executable of the program in the file at `entry`.
fn executable_of(entry: &Path) -> Result<Vec<Vec<u8>>, Unmade> {
    let (image, _) = image_of(entry, false)?;
    let command = format!("nomi build --target {}", host());
    if let Some(why) = draws(&command, &image, entry) {
        return Err(why.into());
    }
    // Only the image of a program that uses std::compiler names a root.
    let compiles = !image.image[image.image.root].is_empty();
    let own = |why: String| Unmade::Other(format!("nomi build: {why}"));
    let image = bytes_of(&image)?;
    let engine = engine(compiles).map_err(own)?;
    let read = std::fs::read(&engine);
    let engine = read.map_err(|e| own(files::refusal("open", &engine, &e)))?;
    let trailer = attached_trailer(engine.len() as u64, image.len() as u64);
    Ok(vec![engine, image, trailer])
}

/// The refusal by `command` of the program in the file at `entry` when it
/// draws, which nothing here can show.
pub(super) fn draws(command: &str, image: &Compiled, entry: &Path) -> Option<String> {
    let uses = class_uses(&image.image, false, &[Class::Display]);
    unsupported(command, &host(), &shown(entry), &uses)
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

/// The image that a build of the program in the file at `entry` writes, for a
/// host that calls what it exports or for one that only runs its `main`, and
/// the `nomi.d.ts` of the first.
pub(super) fn image_of(entry: &Path, is_called: bool) -> Result<(Compiled, String), Unmade> {
    let loaded = program::read(entry)?;
    // It names no directory of the machine it was built on.
    let root = loaded.root.clone();
    let name = |path: &Path| match path.strip_prefix(&root) {
        Ok(below) => below.display().to_string(),
        Err(_) => {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        }
    };
    let checked = program::checked(loaded)?;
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
    let made = checked.image(&name, For::Calls);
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

/// The engine's binary, or the one with the compiler, which is beside it.
pub(super) fn engine(compiles: bool) -> Result<PathBuf, String> {
    let engine = plain_engine()?;
    if !compiles {
        return Ok(engine);
    }
    let suffix = std::env::consts::EXE_SUFFIX;
    let with = engine.with_file_name(format!("nomi-engine-compiler{suffix}"));
    let absent = || {
        let (name, dir) = (with.file_name(), with.parent());
        let name = name.unwrap_or_default().display();
        let dir = dir.unwrap_or(Path::new("")).display();
        format!("no {name} in {dir}, which a program that uses std::compiler needs")
    };
    Some(&with).filter(|x| runs(x)).cloned().ok_or_else(absent)
}

/// The engine's binary.
fn plain_engine() -> Result<PathBuf, String> {
    let name = format!("nomi-engine{}", std::env::consts::EXE_SUFFIX);
    found(ENGINE, &name, runs)?
        .ok_or_else(|| format!("no {name} beside nomi-rs or on PATH; {ENGINE} can name it"))
}

/// The file `name` that comes with this command, if there is one: the one that
/// `variable` names in the environment, else the one beside this executable,
/// else the one on PATH (internal/rustengine).
pub(super) fn found(
    variable: &str,
    name: &str,
    is_one: fn(&Path) -> bool,
) -> Result<Option<PathBuf>, String> {
    if let Some(named) = std::env::var_os(variable).filter(|x| !x.is_empty()) {
        let named = PathBuf::from(named);
        return among_path(&named, is_one).map(Some).ok_or_else(|| {
            let why = match named.components().count() {
                1 => "executable file not found in $PATH",
                _ if named.exists() => "permission denied",
                _ => "no such file or directory",
            };
            format!("{variable}={}: {why}", named.display())
        });
    }
    let own = std::env::current_exe().ok();
    let beside = own.map(|x| x.with_file_name(name)).filter(|x| is_one(x));
    Ok(beside.or_else(|| among_path(Path::new(name), is_one)))
}

/// The executable that a shell runs for `name`.
pub fn on_path(name: &Path) -> Option<PathBuf> {
    among_path(name, runs)
}

fn among_path(name: &Path, is_one: fn(&Path) -> bool) -> Option<PathBuf> {
    if name.components().count() != 1 {
        return Some(name.to_path_buf()).filter(|x| is_one(x));
    }
    let path = std::env::var_os("PATH")?;
    let mut all = std::env::split_paths(&path).map(|x| x.join(name));
    all.find(|x| is_one(x))
}

fn runs(path: &Path) -> bool {
    #[cfg(unix)]
    let may = |x: std::fs::Metadata| {
        use std::os::unix::fs::PermissionsExt;
        x.is_file() && x.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let may = |x: std::fs::Metadata| x.is_file();
    path.metadata().is_ok_and(may)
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
