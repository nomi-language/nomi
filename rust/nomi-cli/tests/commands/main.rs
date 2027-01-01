//! What `nomi-rs` does with a command line: all that it prints to standard
//! output and standard error, its exit status, and the files that it leaves
//! and removes.
//!
//! The file `cases/commands.txt` has the lines, each with what it `does`, under
//! one name for those of a command or of a subject. A line whose `defect` is
//! there instead is not run: it says what `nomi` does wrong.
//!
//! `NOMI_BUILD_ONLY` keeps the lines that hold it.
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
//! the place of a space, to something of the repository when `<to>` starts with
//! `<repository>/`.
//!
//! ` ~ ` after a command comes before a step taken while it runs. `put` is one,
//! `stop` sends it SIGINT, and any other is text that is waited for, on either
//! stream, after the text waited for before it.
//!
//! `\e` in an answer is an escape, which starts a color and ends one.
//!
//! The lines and their answers have macOS's place for each thing in a user's
//! home. [`here`] has it where the machine's own system does ([`PLACES`]), and
//! [`OF_UNIX`] has what a line needs that Windows has not. A path is written
//! with `/` on every system.
//!
//! No request leaves this machine. The packages that a line names are of
//! `example.com`, for which nothing listens at a port of this machine, and the
//! package cache and the user's home are directories of the line's own. Nothing
//! listens where the lines look for a release of Nomi either. A line
//! that starts the REPL is run here with no terminal, and `tests/repl` has its
//! sessions, as `tests/mcp` has those of `mcp`.

#[path = "../engine/mod.rs"]
mod engine;
#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
mod programs;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;
mod starts;
#[allow(dead_code)]
#[path = "../../src/system.rs"]
mod system;

use std::collections::{BTreeMap, BTreeSet};
use std::env::consts::OS;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use engine::engine;
use nomi_cache::disk::{replace, set_modified, Mode, SHARED};
use nomi_project::files::real;
use sources::{Answer, Input};

/// No command keeps the tests that passed, but in a line that sets this to
/// nothing, which is a cache in the line's own home.
const ARTIFACTS: (&str, &str) = ("NOMI_ARTIFACT_CACHE", "off");

/// Where the command looks for the packages of `example.com`.
const HOSTS: (&str, &str) = ("NOMI_TEST_PACKAGE_HOSTS", "example.com=http://127.0.0.1:1");

/// Where the command looks for a release, which no line reaches.
const RELEASES: (&str, &str) = ("NOMI_RELEASE_BASE_URL", "http://127.0.0.1:1/releases");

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
            let want = &answer(&case.name, want);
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
    if sources::correct("commands.txt", corrections) {
        return Ok(());
    }
    match wrong {
        0 => Ok(()),
        _ => Err(format!(
            "{wrong} lines do another thing than their cases have"
        )),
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
    cases.retain(|x| runs_on(OS, &x.name));
    Ok(cases)
}

/// What the command `nomi` does with each line.
fn every<'a>(nomi: &Path, cases: &'a [Input]) -> Vec<(&'a Input, String)> {
    let next = AtomicUsize::new(0);
    let all = Mutex::new(BTreeMap::new());
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(case) = cases.get(i) else { return };
        let did = run(nomi, &here(&case.name), i);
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

/// The answer `want` of the line `name` on this machine. A command that is
/// given the machine's own system says `<system>` too.
fn answer(name: &str, want: &Answer) -> Answer {
    let Answer::Text(text) = want else {
        panic!("{name}: an answer that is only a digest");
    };
    let text = on(OS, name, &String::from_utf8_lossy(text));
    Answer::Text(text.replace(&system(), "<system>").into_bytes())
}

/// A path of a line, or a line, as this machine's system has it.
fn here(text: &str) -> String {
    on(OS, "", text)
}

/// What macOS, Linux and Windows each have: where a thing is in a user's home,
/// what the system says of a file that is not there, and the name of a file that
/// is run. Each is in the lines that hold one of the texts before it, and an
/// empty text is in every line. A path is followed by spaces up to the end of the
/// longest one that is listed with it.
const PLACES: [(&[&str], [&str; 3]); 16] = [
    // A variable that one system reads and another does not.
    (
        &["XDG_DATA_HOME=./data"],
        [
            "/home/Library/Application Support/Zed",
            "/data/zed",
            "/home/AppData/Local/Zed",
        ],
    ),
    (
        &["XDG_DATA_HOME=./data"],
        ["/data/nvim", "/data/nvim", "/data/nvim-data"],
    ),
    (
        &["XDG_DATA_HOME=./data"],
        ["(left data/nvim", "(left data/nvim", "(left data/nvim-data"],
    ),
    (
        &["XDG_CONFIG_HOME=./config"],
        [
            "(left config/helix",
            "(left config/helix",
            "(left home/AppData/Roaming/helix",
        ],
    ),
    (
        &["XDG_CONFIG_HOME=./config"],
        [
            "/config/helix",
            "/config/helix",
            "/home/AppData/Roaming/helix",
        ],
    ),
    (
        &[""],
        [
            "/Library/Application Support/Zed",
            "/.local/share/zed",
            "/AppData/Local/Zed",
        ],
    ),
    (
        &[""],
        [
            "/Library/Application^Support/Zed",
            "/.local/share/zed",
            "/AppData/Local/Zed",
        ],
    ),
    (&[""], ["/Library/Caches", "/.cache", "/AppData/Local"]),
    (
        &[""],
        [
            "/.cache/nomi/std             ",
            "/.cache/nomi/std     ",
            "/.cache/nomi/std            ",
        ],
    ),
    (
        &[""],
        ["/.config/helix", "/.config/helix", "/AppData/Roaming/helix"],
    ),
    (
        &[""],
        [
            "/.local/share/nvim",
            "/.local/share/nvim",
            "/AppData/Local/nvim-data",
        ],
    ),
    (
        &[""],
        [
            "connection refused",
            "connection refused",
            "no connection could be made because the target machine actively refused it.",
        ],
    ),
    // Three commands look for a file before they open it, and have words of their
    // own on every system.
    (
        &[
            "missing.nomi",
            "--watch missing",
            "apart.nomi:15",
            "init empty && run",
            "types nowhere",
            "effects missing",
            "compiles.nomi",
            "run -",
            "check -",
            "fmt -",
        ],
        [
            "no such file or directory",
            "no such file or directory",
            "the system cannot find the file specified.",
        ],
    ),
    // Windows says another thing when it is a directory of the path that is not
    // there.
    (
        &[
            "accept de lib/b:bye",
            "accept en greeting",
            "NOMI_PROFILE=missing/",
        ],
        [
            "no such file or directory",
            "no such file or directory",
            "the system cannot find the path specified.",
        ],
    ),
    (
        &["dap-terminal "],
        [
            "No such file or directory (os error 2)",
            "No such file or directory (os error 2)",
            "this is not the address of a session",
        ],
    ),
    // A build that is told of no name for its program.
    (
        &[".nomi && $ ", "build && $ ", "/tight && $ "],
        [")\n(not text)\n", ")\n(not text)\n", ".exe)\n(not text)\n"],
    ),
];

/// A text of the line `name` with the places of `system`.
fn on(system: &str, name: &str, text: &str) -> String {
    let system = match system {
        "linux" => 1,
        "windows" => 2,
        _ => 0,
    };
    let places = { PLACES.iter() }.filter(|x| x.0.iter().any(|of| name.contains(of)));
    // A usage has the place of every system, each from `~`.
    let texts = text.split("~/").map(|text| {
        places.clone().fold(text.to_owned(), |text, (_, place)| {
            text.replace(place[0], place[system])
        })
    });
    texts.collect::<Vec<_>>().join("~/")
}

/// What a line has that is run on Unix alone.
const OF_UNIX: [&str; 10] = [
    // A script of its shell in the place of an editor's program.
    "PATH=./tools",
    "PATH=./failing",
    // A link, which not every user of Windows can make.
    "link ",
    // A signal.
    " ~ stop",
    // An error names it on Unix alone.
    "HOME= ",
    // The program has the name of a directory, and would end with `.exe`.
    "build one",
    "build carrying",
    "build --offline needing",
    // It is the machine's own target.
    "--target windows/amd64",
    // `fs.disk_usage`, and `fs.lock` on a part of a file (docs/feature-status.md,
    // "Platforms").
    "test tests/02-testing",
];

/// Whether `system` can run the line `name`.
fn runs_on(system: &str, name: &str) -> bool {
    system != "windows" || !OF_UNIX.iter().any(|x| name.contains(x))
}

/// The variables that say where the things of a user are whose home is `home`.
/// The last three are those of Windows.
fn of_user(home: &str) -> [(&'static str, String); 4] {
    [
        ("HOME", home.to_string()),
        ("USERPROFILE", home.to_string()),
        ("APPDATA", format!("{home}/AppData/Roaming")),
        ("LOCALAPPDATA", format!("{home}/AppData/Local")),
    ]
}

/// The answers are of a run on each system.
#[test]
fn what_each_system_answers_is_known_from_what_macos_does() {
    let zed = "Library/Application Support/Zed/extensions";
    for (name, macos, linux, windows) in [
        (
            "cache",
            "runners    <dir>.home/Library/Caches/nomi/builds  empty
std        <dir>.home/.cache/nomi/std             empty",
            "runners    <dir>.home/.cache/nomi/builds  empty
std        <dir>.home/.cache/nomi/std     empty",
            "runners    <dir>.home/AppData/Local/nomi/builds  empty
std        <dir>.home/.cache/nomi/std            empty",
        ),
        (
            "HOME=./home editor",
            &format!("<dir>/home/{zed}"),
            "<dir>/home/.local/share/zed/extensions",
            "<dir>/home/AppData/Local/Zed/extensions",
        ),
        (
            "XDG_DATA_HOME=./data HOME=./home editor",
            &format!("<dir>/data/nvim/site <dir>/home/{zed}"),
            "<dir>/data/nvim/site <dir>/data/zed/extensions",
            "<dir>/data/nvim-data/site <dir>/home/AppData/Local/Zed/extensions",
        ),
        (
            "XDG_CONFIG_HOME=./config HOME=./home editor",
            "<dir>/config/helix",
            "<dir>/config/helix",
            "<dir>/home/AppData/Roaming/helix",
        ),
        (
            "HOME=./home editor",
            "<dir>/home/.config/helix (~/.config/helix, or",
            "<dir>/home/.config/helix (~/.config/helix, or",
            "<dir>/home/AppData/Roaming/helix (~/.config/helix, or",
        ),
        (
            "",
            "link here zed_linked/Library/Application^Support/Zed/extensions",
            "link here zed_linked/.local/share/zed/extensions",
            "link here zed_linked/AppData/Local/Zed/extensions",
        ),
        (
            "run missing.nomi",
            "nomi run: missing.nomi: no such file or directory",
            "nomi run: missing.nomi: no such file or directory",
            "nomi run: missing.nomi: the system cannot find the file specified.",
        ),
        (
            "fetch missing",
            "nomi fetch: missing: no such file or directory",
            "nomi fetch: missing: no such file or directory",
            "nomi fetch: missing: no such file or directory",
        ),
        (
            "build hello.nomi && $ hello a b",
            "(left hello)\n(not text)\n",
            "(left hello)\n(not text)\n",
            "(left hello.exe)\n(not text)\n",
        ),
        (
            "build script -o out && $ out",
            "(left out)\n(not text)\n",
            "(left out)\n(not text)\n",
            "(left out)\n(not text)\n",
        ),
    ] {
        assert_eq!(on("macos", name, macos), macos);
        assert_eq!(on("linux", name, macos), linux);
        assert_eq!(on("windows", name, macos), windows);
    }
}

/// Each rule of [`OF_UNIX`] leaves out some of the lines, and most are left.
#[test]
fn windows_runs_the_lines_that_need_no_unix() {
    let cases = sources::cases("commands.txt");
    for needs in OF_UNIX {
        assert!(cases.iter().any(|x| x.name.contains(needs)), "{needs}");
    }
    assert!(cases.iter().all(|x| runs_on("linux", &x.name)));
    let left = cases.iter().filter(|x| !runs_on("windows", &x.name));
    assert!(left.count() * 10 < cases.len());
}

/// The part of what was `said` that an answer named `what` has: all that a line
/// `does`, the `shape` of its profile, or what it `told` of the cache.
fn seen(what: &str, said: &str) -> String {
    match what {
        "shape" => shape(said),
        "told" => told(said),
        _ => said.replace('\x1b', "\\e"),
    }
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

/// What the last command of a line said of the cache, with no record of a
/// program's files and no reason of a miss. A line asks for it with
/// `NOMI_DEBUG_ARTIFACT_CACHE`.
fn told(said: &str) -> String {
    let last = said.rsplit("(stderr)\n").next().unwrap_or_default();
    let lines = last.lines().filter(|x| x.starts_with("artifact cache: "));
    let lines = lines.filter(|x| !x.contains(" (files): "));
    let cut = |line: &str| {
        let cuts = [": miss: ", " (passes): found", ": ran: "];
        let mut cuts = cuts.iter().filter(|_| !line.ends_with("no stored pass"));
        let cut = cuts.find_map(|cut| Some(line.split_once(cut)?.0.to_string() + cut));
        cut.unwrap_or_else(|| line.to_string())
    };
    // The cases have the lines in the order of their texts.
    let lines: BTreeSet<String> = lines.map(cut).collect();
    lines.into_iter().map(|x| x + "\n").collect()
}

/// The machine code of a module is written once: a second process that compiled
/// it again would have put another file in the place of the first. The engine
/// that is in an executable keeps it too.
#[test]
fn a_module_is_compiled_in_one_process() -> std::io::Result<()> {
    let root = real(&std::env::temp_dir())?;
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

/// What the command `nomi` does with the words of `line`, the `i`th: all it
/// prints, its statuses, and the files it leaves and removes.
fn run(nomi: &Path, line: &str, i: usize) -> String {
    match said(nomi, line, i) {
        Ok(said) => named(&said, i),
        Err(why) => format!("the test could not run it: {why}"),
    }
}

/// `said` with `name` for the path of `dir`, and with `/` in each path from
/// there.
fn with_name(said: &str, dir: &Path, name: &str) -> String {
    let dir = dir.to_string_lossy();
    let said = said.replace(&*dir, name);
    // Helix's configuration has `/` on every system.
    let said = said.replace(&dir.replace(MAIN_SEPARATOR, "/"), name);
    let mut pieces = said.split(name);
    let first = pieces.next().unwrap_or_default().to_string();
    pieces.fold(first, |out, piece| {
        let end = piece.find(|c: char| c.is_whitespace() || "\"'`".contains(c));
        let (path, rest) = piece.split_at(end.unwrap_or(piece.len()));
        out + name + &path.replace(MAIN_SEPARATOR, "/") + rest
    })
}

/// The directory of the line `i`.
fn made(i: usize) -> std::io::Result<PathBuf> {
    let root = real(&std::env::temp_dir())?;
    Ok(root.join(format!("nomi-commands-{}-{i}", std::process::id())))
}

/// `said` with `<dir>` for the directory of the line `i`, `<repository>` for this
/// repository's, and `<system>` for the machine's. There is a sum of a line that
/// is too long to read.
fn named(said: &str, i: usize) -> String {
    let made = made(i).unwrap_or_default();
    let said = with_name(said, &made, "<dir>");
    let root = real(&sources::root()).unwrap_or_default();
    let said = with_name(&said, &root, "<repository>");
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
        Some(("repository", words)) => (real(&sources::root())?, words),
        Some((within, words)) if within.starts_with("in ") => {
            (made.join(within[3..].trim()), words)
        }
        _ => (made.clone(), line),
    };
    for (path, text) in programs::FILES {
        let path = made.join(here(path));
        let is_run = text.starts_with("#!") || text.starts_with("\x7fELF");
        let mode = if is_run { Mode(0o755) } else { SHARED };
        replace(&path, text.as_bytes(), mode)?;
    }
    for path in programs::OLD {
        let month = Duration::from_secs(30 * 24 * 3600);
        set_modified(&made.join(path), SystemTime::now() - month)?;
    }
    let mut out = String::new();
    for command in words.split(" && ") {
        let mut steps = command.split(" ~ ");
        let command = steps.next().unwrap_or_default();
        let (command, input) = command.split_once(" < ").unwrap_or((command, ""));
        let mut words = command.split_whitespace().peekable();
        let env = [HOSTS, ARTIFACTS, RELEASES].map(|x| (x.0, x.1.to_string()));
        let mut env = env.to_vec();
        while let Some(set) = words.peek().and_then(|x| x.split_once('=')) {
            if !set.0.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
                break;
            }
            let within = |x: &str| made.join(x).display().to_string();
            let value = set.1.strip_prefix("./").map(within);
            let value = value.unwrap_or(set.1.to_string());
            match set.0 {
                "HOME" => env.extend(of_user(&value)),
                name => env.push((name, value)),
            }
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
            let to = match to.strip_prefix("<repository>/") {
                Some(to) => real(&sources::root())?.join(to),
                None => dir.join(to),
            };
            system::link_directory(to, at)?;
            continue;
        }
        let program = match words[..] {
            ["$", file, ..] => dir.join(file),
            _ => nomi.to_path_buf(),
        };
        if words.first() == Some(&"build") {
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
            .envs(of_user(&home.to_string_lossy()))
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
    for path in programs::FILES.iter().map(|x| here(x.0)) {
        if !made.join(&path).exists() {
            let _ = writeln!(out, "(removed {path})");
        }
    }
    std::fs::remove_dir_all(&made)?;
    for dir in [&cache, &home] {
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
    }
    // The cases are of a command that knows no commit, so it is no release
    // either.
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
        let name = name.to_string().replace(MAIN_SEPARATOR, "/");
        if let Ok(to) = path.read_link() {
            let _ = writeln!(out, "(left {name}, a link to {})", to.display());
            continue;
        }
        let held = std::fs::read(&path)?;
        let mut had = programs::FILES.iter();
        if had.any(|x| made.join(here(x.0)) == path && x.1.as_bytes() == held) {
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
