//! What `nomi-rs` does with a command line: all that it prints to standard
//! output and standard error, its exit status, and the files that it leaves
//! and removes.
//!
//! The file `cases/commands.txt` has the lines, each with what it `does`, under
//! one name for those of a command or of a subject. A line that shows a defect of
//! `rust/go-defects.md` has its `defect` there instead, and is not run.
//!
//! `NOMI_GO` names a built Go `nomi`, which then runs each line too, and must do
//! the same. `differ.txt` lists the lines that do not agree, each with the
//! reason. The test fails when a line that is not there differs, and when one
//! that is there agrees. `NOMI_BUILD_ONLY` keeps the lines that hold it.
//!
//! `NOMI_ENGINE_BIN` names the engine's binary, which a build attaches a program
//! to. Without it the test builds this workspace's.
//!
//! A line is a command's words. They run in a directory with the files of
//! [`programs::FILES`], new for each line, which an answer has as `<dir>`.
//! `in <dir>:` before them runs them in that directory of it, and `repository:`
//! at the root of this repository, `<repository>`, where a command must write
//! nothing. `NAME=value` sets a variable, to a path in the files' directory when
//! the value starts with `./`.
//! `< text` is the standard input, `&&` comes before another command
//! that runs whatever the one before it did, `$ file` in the place of a
//! command runs an executable that one of them wrote, and `put <from> <to>` there
//! copies a file over another. `link <to> <at>` there makes a link, with `^` in
//! the place of a space.
//!
//! ` ~ ` after a command comes before a step taken while it runs. `put` is one,
//! `stop` sends it SIGINT, and any other is text that is waited for, on either
//! stream, after the text waited for before it.
//!
//! No request leaves this machine. The packages that a line names are of
//! `example.com`, for which nothing listens at a port of this machine, and the
//! package cache and the user's home are directories of the line's own. A line
//! that starts the REPL is run here with no terminal, and `tests/repl` has its
//! sessions, as `tests/mcp` has those of `mcp`.

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
mod programs;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs::Permissions;
use std::io::{Read, Write as _};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use sources::Input;

/// Neither command keeps the tests that passed, but in a line that sets this to
/// nothing, which is a cache in the line's own home.
const ARTIFACTS: (&str, &str) = ("NOMI_ARTIFACT_CACHE", "off");

/// Where both sides look for the packages of `example.com`.
const HOSTS: (&str, &str) = ("NOMI_TEST_PACKAGE_HOSTS", "example.com=http://127.0.0.1:1");

/// How much text a file that was left is compared as. Of a longer one there is
/// a sum.
const LONGEST: usize = 2048;

/// How long a line can be to be compared as it is. Of a longer one there is a
/// sum too.
const LONGEST_LINE: usize = 8192;

#[test]
fn each_line_does_what_its_case_has() -> Result<(), String> {
    let cases = cases()?;
    let own = Path::new(env!("CARGO_BIN_EXE_nomi-rs"));
    let mut wrong = 0;
    let mut corrections = sources::Corrections::new();
    for (case, did) in every(own, &cases) {
        for (what, want) in &case.answers {
            let got = seen(what, &did);
            if !want.is(got.as_bytes()) {
                want.show(case, what, got.as_bytes());
                println!("---- it {what}\n{got}----");
                wrong += 1;
                let its = corrections.entry(case.number).or_default();
                its.insert(what.clone(), Some(got.into_bytes()));
            }
        }
    }
    println!("{} lines, {wrong} do another thing", cases.len());
    if sources::correct("NOMI_GO", "commands.txt", corrections) {
        return Ok(());
    }
    match wrong {
        0 => Ok(()),
        _ => Err(format!(
            "{wrong} lines do another thing than their cases have"
        )),
    }
}

#[test]
fn a_line_does_the_same_as_in_go() -> Result<(), String> {
    let Some(go) = std::env::var_os("NOMI_GO") else {
        return Ok(());
    };
    let cases = cases()?;
    let of_go = every(Path::new(&go), &cases);
    let own = every(Path::new(env!("CARGO_BIN_EXE_nomi-rs")), &cases);
    let mut differing = BTreeMap::new();
    for ((case, go), (_, own)) in of_go.iter().zip(&own) {
        let is_same = |what: &String| seen(what, go) == seen(what, own);
        if !case.answers.keys().all(is_same) {
            differing.insert(&*case.name, (go, own));
        }
    }
    println!("{} of {} agree", cases.len() - differing.len(), cases.len());
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/commands/differ.txt");
    let list = std::fs::read_to_string(list).map_err(|x| x.to_string())?;
    let listed = list
        .lines()
        .filter(|x| !x.is_empty() && !x.starts_with('#'));
    let listed: Vec<(&str, &str)> = listed.filter_map(|x| x.split_once(" :: ")).collect();
    let mut wrong = String::new();
    let is_run = |line: &str| cases.iter().any(|x| x.name == line);
    for (line, _) in &listed {
        if is_run(line) && !differing.contains_key(line) {
            let _ = writeln!(wrong, "listed, and agrees: {line}");
        }
    }
    for (line, (go, own)) in &differing {
        if !listed.iter().any(|x| x.0 == *line) {
            println!("==== {line}\n---- Go\n{go}\n---- Rust\n{own}");
            let _ = writeln!(wrong, "differs: {line}");
        }
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!("differ.txt is not what comes out now:\n{wrong}")),
    }
}

/// The lines that are run: those with something that they do, which hold what
/// `NOMI_BUILD_ONLY` asks for.
fn cases() -> Result<Vec<Input>, String> {
    let only = std::env::var("NOMI_BUILD_ONLY").unwrap_or_default();
    let mut cases = sources::cases("commands.txt");
    let mut names = BTreeSet::new();
    for case in &cases {
        if !names.insert(case.name.clone()) {
            return Err(format!("two cases of {}", case.name));
        }
        if case.answers.is_empty() {
            return Err(format!("no answer: {}", case.name));
        }
    }
    cases.retain(|x| !x.answers.contains_key("defect") && x.name.contains(&only));
    Ok(cases)
}

/// What the command `nomi` does with each line.
fn every<'a>(nomi: &Path, cases: &'a [Input]) -> Vec<(&'a Input, String)> {
    let next = AtomicUsize::new(0);
    let all = Mutex::new(BTreeMap::new());
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(case) = cases.get(i) else { return };
        let did = run(nomi, &case.name, i);
        let mut all = all.lock().unwrap_or_else(|x| x.into_inner());
        all.insert(i, (case, did));
    };
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(work);
        }
    });
    let all = all.into_inner().unwrap_or_else(|x| x.into_inner());
    all.into_values().collect()
}

/// The part of what was `said` that an answer named `what` has: all that a line
/// `does`, the `shape` of its profile, or what it `told` of the cache.
fn seen(what: &str, said: &str) -> String {
    match what {
        "shape" => shape(said),
        "told" => told(said),
        _ => said.to_string(),
    }
}

/// The engine's binary for a build, by its variable or built here.
fn engine() -> &'static Path {
    static ENGINE: LazyLock<PathBuf> = LazyLock::new(|| {
        if let Some(engine) = std::env::var_os("NOMI_ENGINE_BIN") {
            return engine.into();
        }
        let made = Path::new(env!("CARGO_BIN_EXE_nomi-rs"));
        let target = made.ancestors().nth(2).expect("a target directory");
        let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.toml");
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .args(["build", "--quiet", "--manifest-path", manifest])
            .args(["-p", "nomi-vm", "-p", "nomi-compile", "--bins"])
            .arg("--target-dir")
            .arg(target);
        if !cfg!(debug_assertions) {
            cargo.arg("--release");
        }
        let built = cargo.status().expect("cargo runs");
        assert!(built.success(), "the engine is built");
        made.with_file_name(format!("nomi-engine{}", std::env::consts::EXE_SUFFIX))
    });
    &ENGINE
}

/// What a profile says of times is of one run, so its `shape` is the rest of
/// it: its sections, their columns, and what leads each table.
///
/// What was printed, with a `#` for each number of a report's first lines, and
/// for each table its heading and its first row with no times.
fn shape(said: &str) -> String {
    let printed = said.split("(left ").next().unwrap_or_default();
    let mut out = String::new();
    let mut row = 0;
    for line in printed.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let is_row = words.first().is_some_and(|x| x.ends_with('s'))
            && words.get(1).is_some_and(|x| x.ends_with('%'));
        row = if is_row { row + 1 } else { 0 };
        if row > 1 {
            continue;
        }
        let is_time = |x: &&&str| x.starts_with(|c: char| c.is_ascii_digit());
        let is_of_times = line.starts_with("nomi profile: ") || line.starts_with("garbage");
        let words = words.iter().map(|x| match is_time(&x) {
            true if is_row => "",
            true if is_of_times => "#",
            _ => x,
        });
        let words: Vec<&str> = words.collect();
        let _ = writeln!(out, "{}", words.join(" "));
    }
    out
}

/// What the last command of a line said of the cache, as far as both say it:
/// `nomi-rs` has no record of a program's files. A line asks for it with
/// `NOMI_DEBUG_ARTIFACT_CACHE`.
fn told(said: &str) -> String {
    let last = said.rsplit("(stderr)\n").next().unwrap_or_default();
    let lines = last.lines().filter(|x| x.starts_with("artifact cache: "));
    let lines = lines.filter(|x| !x.contains(" (files): "));
    let cut = |line: &str| {
        // Go says which file, effect, function or setting.
        let cuts = [": miss: ", " (passes): found", ": ran: "];
        let mut cuts = cuts.iter().filter(|_| !line.ends_with("no stored pass"));
        let cut = cuts.find_map(|cut| Some(line.split_once(cut)?.0.to_string() + cut));
        cut.unwrap_or_else(|| line.to_string())
    };
    // Go looks for the passes once it has loaded the file, and `nomi-rs` before.
    let lines: BTreeSet<String> = lines.map(cut).collect();
    lines.into_iter().map(|x| x + "\n").collect()
}

/// The machine code of a module is written once: a second process that compiled
/// it again would have put another file in the place of the first. The engine
/// that is in an executable keeps it too.
#[test]
fn a_module_is_compiled_in_one_process() -> std::io::Result<()> {
    let root = std::env::temp_dir().canonicalize()?;
    let dir = root.join(format!("nomi-commands-{}-module", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let program = dir.join("main.nomi");
    std::fs::write(&program, programs::COMPILES_A_MODULE)?;
    let nomi = Path::new(env!("CARGO_BIN_EXE_nomi-rs"));
    let run = |exe: &Path, args: &[&OsStr], artifacts: &Path| -> std::io::Result<String> {
        let mut command = Command::new(exe);
        for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
            command.env(name, dir.join("home"));
        }
        let command = command.args(args).env("NOMI_ARTIFACT_CACHE", artifacts);
        let command = command.env("NOMI_ENGINE_BIN", engine());
        Ok(String::from_utf8_lossy(&command.output()?.stdout).into_owned())
    };
    // Each file of machine code, but for what is counted of it beside it.
    let kept = |artifacts: &Path| -> std::io::Result<Vec<(PathBuf, SystemTime)>> {
        let mut dirs = vec![artifacts.join("wasm")];
        let mut out = Vec::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let (path, of) = (entry.path(), entry.metadata()?);
                if of.is_dir() {
                    dirs.push(path);
                } else if of.len() > 0 && path.extension().is_none() {
                    out.push((path, of.modified()?));
                }
            }
        }
        Ok(out)
    };
    let twice = |exe: &Path, args: &[&OsStr], artifacts: &Path| -> std::io::Result<()> {
        assert_eq!(run(exe, args, artifacts)?, "compiled\n");
        let first = kept(artifacts)?;
        assert_eq!(first.len(), 1);
        assert_eq!(run(exe, args, artifacts)?, "compiled\n");
        assert_eq!(kept(artifacts)?, first);
        Ok(())
    };
    let program = program.as_os_str();
    twice(nomi, &["run".as_ref(), program], &dir.join("run"))?;
    let app = dir.join("app");
    let build = ["build".as_ref(), "-o".as_ref(), app.as_os_str(), program];
    run(nomi, &build, &dir.join("build"))?;
    twice(&app, &[], &dir.join("built"))?;
    std::fs::remove_dir_all(&dir)
}

/// What `nomi-rs help` leaves entries out of is what `nomi help` prints.
#[test]
fn the_summary_is_of_go() -> Result<(), String> {
    let Some(go) = std::env::var_os("NOMI_GO") else {
        return Ok(());
    };
    let said = Command::new(go).arg("help").output();
    let said = said.map_err(|why| why.to_string())?.stdout;
    match said == include_bytes!("../../src/help.txt") {
        true => Ok(()),
        false => Err("src/help.txt is not what `nomi help` prints".to_string()),
    }
}

/// What the command `nomi` does with the words of `line`, the `i`th: all it
/// prints, its statuses, and the files it leaves and removes.
fn run(nomi: &Path, line: &str, i: usize) -> String {
    match said(nomi, line, i) {
        Ok(said) => named(&said, i),
        Err(why) => format!("the test could not run it: {why}"),
    }
}

/// The directory of the line `i`.
fn made(i: usize) -> std::io::Result<PathBuf> {
    let root = std::env::temp_dir().canonicalize()?;
    Ok(root.join(format!("nomi-commands-{}-{i}", std::process::id())))
}

/// `said` with `<dir>` for the directory of the line `i`, `<repository>` for this
/// repository's, and `<system>` for the machine's. There is a sum of a line that
/// is too long to read.
fn named(said: &str, i: usize) -> String {
    let made = made(i).unwrap_or_default();
    let said = said.replace(&*made.to_string_lossy(), "<dir>");
    let root = sources::root().canonicalize().unwrap_or_default();
    let said = said.replace(&*root.to_string_lossy(), "<repository>");
    let said = said.replace(&system(), "<system>");
    let lines = said
        .split_inclusive('\n')
        .map(|line| match line.len() > LONGEST_LINE {
            true => format!("({})\n", sum(line)),
            false => line.to_string(),
        });
    lines.collect()
}

/// The machine as `nomi version` names it.
fn system() -> String {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let os = if os == "macos" { "darwin" } else { os };
    let arch = match arch {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        _ => arch,
    };
    format!("{os}/{arch}")
}

fn sum(text: &str) -> String {
    format!(
        "{} bytes, {:x}",
        text.len(),
        sources::digest(text.as_bytes())
    )
}

fn said(nomi: &Path, line: &str, i: usize) -> std::io::Result<String> {
    // What a command prints can name the directory.
    let made = made(i)?;
    let cache = made.with_extension("cache");
    let home = made.with_extension("home");
    let (dir, words) = match line.split_once(": ") {
        Some(("repository", words)) => (sources::root().canonicalize()?, words),
        Some((within, words)) if within.starts_with("in ") => {
            (made.join(within[3..].trim()), words)
        }
        _ => (made.clone(), line),
    };
    for (path, text) in programs::FILES {
        let path = made.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(&made))?;
        std::fs::write(&path, text)?;
        if text.starts_with("#!") {
            std::fs::set_permissions(&path, Permissions::from_mode(0o755))?;
        }
    }
    for path in programs::OLD {
        let month = Duration::from_secs(30 * 24 * 3600);
        let file = std::fs::File::open(made.join(path))?;
        file.set_modified(SystemTime::now() - month)?;
    }
    let mut out = String::new();
    for command in words.split(" && ") {
        let mut steps = command.split(" ~ ");
        let command = steps.next().unwrap_or_default();
        let (command, input) = command.split_once(" < ").unwrap_or((command, ""));
        let mut words = command.split_whitespace().peekable();
        let env = [HOSTS, ARTIFACTS].map(|x| (x.0, x.1.to_string()));
        let mut env = env.to_vec();
        while let Some(set) = words.peek().and_then(|x| x.split_once('=')) {
            if !set.0.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
                break;
            }
            let within = |x: &str| made.join(x).display().to_string();
            let value = set.1.strip_prefix("./").map(within);
            env.push((set.0, value.unwrap_or(set.1.to_string())));
            words.next();
        }
        let words: Vec<&str> = words.collect();
        if let ["put", from, to] = words[..] {
            std::fs::copy(dir.join(from), dir.join(to))?;
            continue;
        }
        if let ["link", to, at] = words[..] {
            let at = dir.join(at.replace('^', " "));
            std::fs::create_dir_all(at.parent().unwrap_or(&dir))?;
            symlink(dir.join(to), at)?;
            continue;
        }
        let program = match words[..] {
            ["$", file, ..] => dir.join(file),
            _ => nomi.to_path_buf(),
        };
        if words.first() == Some(&"build") {
            // Go's command writes neither of these for the Rust engine.
            if !words.contains(&"--web") && !words.contains(&"--no-vm") {
                env.push(("NOMI_ENGINE", "rust".to_string()));
            }
            env.push(("NOMI_ENGINE_BIN", engine().display().to_string()));
        }
        let args = if words.first() == Some(&"$") { 2 } else { 0 };
        let mut command = Command::new(program);
        let set = std::env::vars_os().map(|x| x.0);
        for name in set.filter(|x| x.to_string_lossy().starts_with("NOMI_")) {
            command.env_remove(name);
        }
        let mut child = command
            .args(&words[args..])
            .current_dir(&dir)
            .env("NOMI_PACKAGE_CACHE", &cache)
            .env("HOME", &home)
            .env("NOMI_BROWSER", "none")
            .env_remove("CC")
            // Each comes before the home, and names the user's own directory.
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME")
            .env_remove("FLATPAK_XDG_DATA_HOME")
            .envs(env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // A command that reads no input may be over before this.
        if let Some(mut to) = child.stdin.take() {
            let _ = to.write_all(input.replace("\\n", "\n").as_bytes());
        }
        let printed = [Printed::default(), Printed::default()];
        let [stdout, stderr] = &printed;
        let (from, to) = (child.stdout.take(), child.stderr.take());
        let done = std::thread::scope(|scope| {
            scope.spawn(move || stdout.take(from));
            scope.spawn(move || stderr.take(to));
            let done = steps.try_for_each(|x| step(x, &printed, &child, &dir));
            if done.is_err() {
                let _ = child.kill();
            }
            done
        });
        let ended = child.wait()?;
        done?;
        let [stdout, stderr] = printed.map(|x| x.text());
        let code = ended.code();
        let _ = writeln!(out, "{stdout}\n(stderr)\n{stderr}\n(status {code:?})");
    }
    left(&made, &made, &mut out)?;
    for (path, _) in programs::FILES {
        if !made.join(path).exists() {
            let _ = writeln!(out, "(removed {path})");
        }
    }
    std::fs::remove_dir_all(&made)?;
    for dir in [&cache, &home] {
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
    }
    // The Go command of `NOMI_GO` is built without its commit, so it is no
    // release either.
    let out = match env!("NOMI_COMMIT") {
        "" => out,
        commit => out.replace(commit, "unknown"),
    };
    let mut tags = env!("NOMI_TAGS").split_whitespace();
    Ok(match tags.find(|x| nomi_cache::version::is_release(x)) {
        None => out,
        Some(tag) => out
            .replace(&format!("nomi {tag} (unknown, "), "nomi unknown (")
            .replace(&format!("{tag} (unknown)"), "unknown")
            .replace(&format!("nomi = \"{tag}\"\n"), ""),
    })
}

/// What a command has printed on one of its streams.
#[derive(Default)]
struct Printed {
    octets: Mutex<Vec<u8>>,
    /// How much of it a step has waited for.
    waited: AtomicUsize,
}

impl Printed {
    fn take(&self, from: Option<impl Read>) {
        let mut chunk = [0; 4096];
        let Some(mut from) = from else { return };
        while let Ok(count @ 1..) = from.read(&mut chunk) {
            self.octets().extend_from_slice(&chunk[..count]);
        }
    }

    fn octets(&self) -> MutexGuard<'_, Vec<u8>> {
        self.octets.lock().unwrap_or_else(|x| x.into_inner())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.octets()).into_owned()
    }

    /// Whether it has `text` after what was waited for before.
    fn has(&self, text: &str) -> bool {
        let octets = self.octets();
        let from = self.waited.load(Ordering::Relaxed);
        let mut places = octets[from..].windows(text.len());
        let at = places.position(|x| x == text.as_bytes());
        if let Some(at) = at {
            self.waited.store(from + at + text.len(), Ordering::Relaxed);
        }
        at.is_some()
    }
}

/// Takes a step while `child` runs in `dir`.
fn step(step: &str, printed: &[Printed; 2], child: &Child, dir: &Path) -> std::io::Result<()> {
    let words: Vec<&str> = step.split_whitespace().collect();
    match words[..] {
        ["put", from, to] => std::fs::copy(dir.join(from), dir.join(to)).map(|_| ()),
        ["stop"] => {
            let id = child.id().to_string();
            Command::new("kill")
                .args(["-INT", &id])
                .status()
                .map(|_| ())
        }
        _ => {
            let began = Instant::now();
            while !printed.iter().any(|x| x.has(step)) {
                if began.elapsed() > Duration::from_secs(60) {
                    let [stdout, stderr] = printed.each_ref().map(|x| x.text());
                    let why = format!("{step:?} was not printed after\n{stdout}\n{stderr}");
                    return Err(std::io::Error::other(why));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        }
    }
}

/// The files of the repository that a command can copy, the editors' support and
/// the grammar: the digest of each one's text, and its name with no directory.
fn repository() -> &'static BTreeSet<(u64, OsString)> {
    static FILES: LazyLock<BTreeSet<(u64, OsString)>> = LazyLock::new(|| {
        let root = sources::root();
        let mut dirs = vec![root.join("editors"), root.join("tree-sitter-nomi")];
        let mut out = BTreeSet::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if let Ok(text) = std::fs::read(&path) {
                    out.insert((sources::digest(&text), entry.file_name()));
                }
            }
        }
        out
    });
    &FILES
}

/// Writes the name of each file below `dir` that was not there or has changed,
/// and its text when it has any that is not of the repository's.
fn left(made: &Path, dir: &Path, out: &mut String) -> std::io::Result<()> {
    let mut entries = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|x| x.file_name());
    for entry in entries {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            left(made, &path, out)?;
            continue;
        }
        let name = path.strip_prefix(made).unwrap_or(&path).display();
        if let Ok(to) = path.read_link() {
            let _ = writeln!(out, "(left {name}, a link to {})", to.display());
            continue;
        }
        let held = std::fs::read(&path)?;
        let mut had = programs::FILES.iter();
        if had.any(|x| made.join(x.0) == path && x.1.as_bytes() == held) {
            continue;
        }
        if repository().contains(&(sources::digest(&held), entry.file_name())) {
            let _ = writeln!(out, "(left {name}, as the repository has it)");
            continue;
        }
        let text = match String::from_utf8(held) {
            Ok(text) if text.len() > LONGEST => format!("({})", sum(&text)),
            Ok(text) => text,
            Err(_) => "(not text)".into(),
        };
        let _ = writeln!(out, "(left {name})\n{text}");
    }
    Ok(())
}
