//! `nomi-rs` against the Go `nomi`: each command line of `invocations.txt`, run
//! by both, must print the same to standard output and standard error, exit
//! with the same status and leave the same files behind.
//!
//! `NOMI_GO` names a built Go `nomi`, and without it the test checks nothing.
//! `NOMI_ENGINE_BIN` names the engine's binary, which both attach a program
//! to. `NOMI_BUILD_ONLY` keeps the lines that hold it and prints both sides of
//! each that differs.
//!
//! `differ.txt` lists the lines that do not agree, each with the reason. The
//! test fails when a line that is not there differs, and when one that is
//! there agrees.
//!
//! A line of `invocations.txt` is a command's words. They run in a directory
//! with the files of [`programs::FILES`], new for each line. `in <dir>:` before
//! them runs them in that directory of it, and `repository:` at the root of
//! this repository, where a command must write nothing. `NAME=value` sets a
//! variable, to a path in the files' directory when the value starts with `./`.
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
//! package cache and the user's home are directories of the line's own.

mod programs;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::Permissions;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write as _};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

/// Neither command keeps the tests that passed, but in a line that sets this to
/// nothing, which is a cache in the line's own home.
const ARTIFACTS: (&str, &str) = ("NOMI_ARTIFACT_CACHE", "off");

/// Where both sides look for the packages of `example.com`.
const HOSTS: (&str, &str) = ("NOMI_TEST_PACKAGE_HOSTS", "example.com=http://127.0.0.1:1");

/// How much text a file that was left is compared as. Of a longer one there is
/// a sum.
const LONGEST: usize = 1 << 16;

#[test]
fn commands_do_the_same() -> Result<(), String> {
    let Some(go) = std::env::var_os("NOMI_GO") else {
        return Ok(());
    };
    let sides: [PathBuf; 2] = [go.into(), env!("CARGO_BIN_EXE_nomi-rs").into()];
    let only = std::env::var("NOMI_BUILD_ONLY").unwrap_or_default();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/commands");
    let lines = lines(&tests.join("invocations.txt"))?;
    let lines: Vec<&String> = lines.iter().filter(|x| x.contains(&only)).collect();
    let next = AtomicUsize::new(0);
    let differing = Mutex::new(BTreeMap::new());
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(line) = lines.get(i) else { return };
        let did = sides.each_ref().map(|nomi| run(nomi, line, i));
        if did[0] != did[1] {
            let mut all = differing.lock().unwrap_or_else(|x| x.into_inner());
            all.insert(line.to_string(), did);
        }
    };
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(work);
        }
    });
    let differing = differing.into_inner().unwrap_or_else(|x| x.into_inner());
    println!("{} of {} agree", lines.len() - differing.len(), lines.len());
    let show = |line: &str| {
        let [go, rust] = &differing[line];
        println!("==== {line}\n---- Go\n{go}\n---- Rust\n{rust}");
    };
    if !only.is_empty() {
        differing.keys().for_each(|x| show(x));
        return Ok(());
    }
    let listed = self::lines(&tests.join("differ.txt"))?;
    let mut known = BTreeSet::new();
    let mut wrong = String::new();
    for entry in &listed {
        let (line, why) = entry.split_once(" :: ").unwrap_or((entry, ""));
        known.insert(line);
        if why.is_empty() {
            let _ = writeln!(wrong, "no reason: {line}");
        }
        if !differing.contains_key(line) {
            let _ = writeln!(wrong, "listed, and agrees or is not run: {line}");
        }
    }
    for line in differing.keys().filter(|x| !known.contains(&***x)) {
        show(line);
        let _ = writeln!(wrong, "differs: {line}");
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!("differ.txt is not what comes out now:\n{wrong}")),
    }
}

/// What a profile says of times is of one run, so only the rest of it is
/// compared: its sections, their columns, and what leads each table.
#[test]
fn a_profile_has_the_shape_of_gos() -> Result<(), String> {
    let Some(go) = std::env::var_os("NOMI_GO") else {
        return Ok(());
    };
    let nomi_rs = env!("CARGO_BIN_EXE_nomi-rs");
    for (i, line) in [
        "run --profile dist/profiled.nomi",
        "run --profile=a.pb.gz dist/profiled.nomi",
        "NOMI_PROFILE=missing/a.pb.gz run dist/profiled.nomi",
        "run --profile dist/profiled_fault.nomi",
    ]
    .iter()
    .enumerate()
    {
        let sides = [Path::new(&go), Path::new(nomi_rs)];
        let said = sides.map(|nomi| run(nomi, line, 1000 + i));
        let [go, rust] = said.each_ref().map(|x| shape(x));
        if go != rust || !go.contains("nomi profile: ") {
            let [all_go, all_rust] = said;
            return Err(format!(
                "{line}\n---- Go\n{go}\n---- Rust\n{rust}\n==== {all_go}\n{all_rust}"
            ));
        }
    }
    Ok(())
}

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

/// What the commands say of the artifact cache, when a variable asks for it, is
/// the same but for what only Go knows ([`told`]).
#[test]
fn the_cache_is_told_of_in_gos_lines() -> Result<(), String> {
    let Some(go) = std::env::var_os("NOMI_GO") else {
        return Ok(());
    };
    let sides = [Path::new(&go), Path::new(env!("CARGO_BIN_EXE_nomi-rs"))];
    let set = "NOMI_ARTIFACT_CACHE= NOMI_DEBUG_ARTIFACT_CACHE=1";
    let check = format!("{set} check dist/kept/halves.nomi");
    let test = format!("{set} test --changed dist/kept");
    let pass = format!("{set} test --changed many/b/b_test.nomi");
    let other = "put dist/kept/halves.txt dist/kept/halves.nomi";
    for (i, (line, says)) in [
        (check.clone(), ": stored"),
        (format!("{check} && {check}"), ": hit"),
        (test.clone(), ": ran: no stored pass"),
        (format!("{pass} && {pass} && {pass}"), " cases unchanged"),
        (format!("{test} && {other} && {test}"), ": ran: "),
        (format!("{set} test --all dist/kept"), ": stored"),
        ("NOMI_DEBUG_ARTIFACT_CACHE=1 check hello.nomi".into(), ""),
        ("NOMI_ARTIFACT_CACHE= check hello.nomi".into(), ""),
    ]
    .iter()
    .enumerate()
    {
        let said = sides.map(|nomi| told(&run(nomi, line, 2000 + i)));
        let [go, rust] = said.each_ref();
        let is_said = match says.is_empty() {
            true => rust.is_empty(),
            false => rust.iter().any(|x| x.contains(says)),
        };
        if go != rust || !is_said {
            return Err(format!("{line}\n---- Go\n{go:#?}\n---- Rust\n{rust:#?}"));
        }
    }
    Ok(())
}

/// What the last command of a line said of the cache, as far as both say it:
/// `nomi-rs` has no record of a program's files.
fn told(said: &str) -> Vec<String> {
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
    lines.into_iter().collect()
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
    if std::env::var_os("NOMI_ENGINE_BIN").is_some() {
        let app = dir.join("app");
        let build = ["build".as_ref(), "-o".as_ref(), app.as_os_str(), program];
        run(nomi, &build, &dir.join("build"))?;
        twice(&app, &[], &dir.join("built"))?;
    }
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

fn lines(path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines = text.lines().map(str::trim);
    let lines = lines.filter(|x| !x.is_empty() && !x.starts_with('#'));
    Ok(lines.map(String::from).collect())
}

/// What the command `nomi` does with the words of `line`, the `i`th: all it
/// prints, its statuses, and the files it leaves and removes.
fn run(nomi: &Path, line: &str, i: usize) -> String {
    match said(nomi, line, i) {
        Ok(said) => said,
        Err(why) => format!("the test could not run it: {why}"),
    }
}

fn said(nomi: &Path, line: &str, i: usize) -> std::io::Result<String> {
    let root = std::env::temp_dir().canonicalize()?;
    // Both sides have the same directory, since what they print names it.
    let made = root.join(format!("nomi-commands-{}-{i}", std::process::id()));
    let cache = root.join(format!("nomi-commands-{}-{i}-cache", std::process::id()));
    let home = root.join(format!("nomi-commands-{}-{i}-home", std::process::id()));
    let (dir, words) = match line.split_once(": ") {
        Some(("repository", words)) => (
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()?,
            words,
        ),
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
            env.push(("NOMI_ENGINE", "rust".to_string()));
        }
        let args = if words.first() == Some(&"$") { 2 } else { 0 };
        let mut child = Command::new(program)
            .args(&words[args..])
            .current_dir(&dir)
            .env("NOMI_PACKAGE_CACHE", &cache)
            .env("HOME", &home)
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
    // The Go command of `NOMI_GO` is built without its commit.
    Ok(match env!("NOMI_COMMIT") {
        "" => out,
        commit => out.replace(commit, "unknown"),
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

/// Writes the name of each file below `dir` that was not there or has changed,
/// and its text when it has any.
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
        let text = match String::from_utf8(held) {
            Ok(text) if text.len() > LONGEST => {
                let mut sum = DefaultHasher::new();
                text.hash(&mut sum);
                format!("({} bytes, {:x})", text.len(), sum.finish())
            }
            Ok(text) => text,
            Err(_) => "(not text)".into(),
        };
        let _ = writeln!(out, "(left {name})\n{text}");
    }
    Ok(())
}
