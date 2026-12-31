//! Each command that `TestPackagesExport` (cmd/nomi) runs, run here with the
//! same files, requests, words and exit status.
//!
//! `cases/packages.txt` has them, a line of JSON each with its texts in quotes
//! (`in_json` of nomi-text's `tests/json`). A line with a `body` names the
//! octets of an answer of the server of repositories. One with a `case` starts
//! a case, and the steps of it follow. The `work` and the `cache` of a step
//! are what it changed, with null for a file that is gone. The repositories
//! that git reads are made by the test. `NOMI_PACKAGES_CASES` names the export's
//! directory instead.
//!
//! The other test makes a repository with git and takes a package from it.
//! Neither asks another machine for anything.
#![cfg(unix)]

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock};

use export::{parse, Json};
use nomi_locale::Data;
use nomi_project::packages::{command, fetch_locked, Answer, Host, Import, Session};
use nomi_project::Settings;
use nomi_syntax::parser;

#[allow(dead_code)]
#[path = "../../nomi-build/tests/go/json.rs"]
mod export;
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;

const EXPORT: &str = "NOMI_PACKAGES_CASES";

/// What differs from Go's: a case, the part of its steps that does, in how many
/// steps, and why. The committed answers of the last are this crate's, and the
/// others are not the same in two runs.
const DIFFERS: [(&str, &str, usize, &str); 3] = [
    (
        "archive/24",
        "stderr",
        1,
        "a file written twice: the system's words, and a temporary name",
    ),
    (
        "archive/25",
        "stderr",
        1,
        "a file below a file: the system's words, and a temporary name",
    ),
    (
        "layout/not_toml",
        "stderr",
        9,
        "the TOML parsers word a syntax error each in their own way",
    ),
];

fn locales() -> &'static Data {
    static NONE: LazyLock<Data> = LazyLock::new(Data::default);
    &NONE
}

/// A directory of the test, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> std::io::Result<Scratch> {
        let name = format!("nomi-packages-{}-{name}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir())?.join(name);
        fs::create_dir_all(&path)?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = remove(&self.0);
    }
}

fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

/// Removes a file or a tree, whose directories may be read-only.
fn remove(path: &Path) -> std::io::Result<()> {
    if !path.is_dir() {
        return match path.exists() {
            true => fs::remove_file(path),
            false => Ok(()),
        };
    }
    set_mode(path, 0o755)?;
    for entry in fs::read_dir(path)? {
        remove(&entry?.path())?;
    }
    fs::remove_dir(path)
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(path))?;
    fs::write(path, text)
}

/// Gives `act` every file and directory below `dir`, by its path from there.
fn each(dir: &Path, act: &mut dyn FnMut(&str, &Path)) -> std::io::Result<()> {
    fn below(at: &Path, name: &str, act: &mut dyn FnMut(&str, &Path)) -> std::io::Result<()> {
        act(if name.is_empty() { "." } else { name }, at);
        if at.is_dir() {
            for entry in fs::read_dir(at)? {
                let entry = entry?.file_name();
                let entry = entry.to_string_lossy();
                let name = match name {
                    "" => entry.to_string(),
                    name => format!("{name}/{entry}"),
                };
                below(&at.join(&*entry), &name, act)?;
            }
        }
        Ok(())
    }
    match dir.is_dir() {
        true => below(dir, "", act),
        false => Ok(()),
    }
}

type Files = BTreeMap<String, String>;

/// The text of each file of a project.
fn texts(dir: &Path) -> std::io::Result<Files> {
    let mut out = Files::new();
    each(dir, &mut |name, path| {
        if !path.is_dir() {
            let text = fs::read(path).unwrap_or_default();
            let text = String::from_utf8_lossy(&text).into_owned();
            out.insert(name.to_string(), text);
        }
    })?;
    Ok(out)
}

/// The mode of everything in a cache, with the sum of each file.
fn cached(dir: &Path) -> std::io::Result<Files> {
    let mut out = Files::new();
    each(dir, &mut |name, path| {
        let mode = fs::metadata(path).map_or(0, |x| x.permissions().mode() & 0o777);
        let mut text = format!("{mode:o}");
        if !path.is_dir() && !name.ends_with(".pruned") {
            let sum = nomi_crypto::sha256(&fs::read(path).unwrap_or_default());
            let sum: String = sum.iter().map(|x| format!("{x:02x}")).collect();
            text += &format!(" {sum}");
        }
        out.insert(name.to_string(), text);
    })?;
    Ok(out)
}

/// Answers a command with what the export's server did.
struct Replay<'a> {
    answers: &'a Json<'a>,
    /// The octets of an answer that only names them.
    bodies: &'a BTreeMap<&'a str, &'a str>,
    asked: RefCell<BTreeSet<String>>,
    log: RefCell<String>,
}

impl Host for Replay<'_> {
    fn get(&self, url: &str) -> Result<Answer, String> {
        self.asked.borrow_mut().insert(url.to_string());
        let found = self.answers.get(url);
        if found.is_null() {
            return Err("the Go command did not ask for this".to_string());
        }
        let body = found.text("body");
        let hex = self.bodies.get(body).unwrap_or(&body).as_bytes();
        let digit = |x: u8| char::from(x).to_digit(16).unwrap_or(0) as u8;
        Ok(Answer {
            code: found.int("code") as u16,
            status: found.text("status").to_string(),
            body: hex
                .chunks(2)
                .map(|x| digit(x[0]) << 4 | digit(x[1]))
                .collect(),
        })
    }

    fn log(&self, line: &str) {
        *self.log.borrow_mut() += &format!("{line}\n");
    }

    fn imports(&self, text: &str) -> Vec<Import> {
        let all = parser::imported(text).into_iter();
        all.map(|(line, name)| Import { line, name }).collect()
    }
}

fn session<'a>(cache: PathBuf, here: PathBuf, host: &'a dyn Host) -> Session<'a> {
    Session {
        settings: Settings {
            locales,
            release: None,
            cache: Some(cache),
            std: None,
            main_package: None,
            is_strict: true,
            edited: Arc::default(),
        },
        host,
        git: None,
        served: Vec::new(),
        is_offline: false,
        here,
    }
}

/// What differs between two sets of files.
fn between(ours: &Files, go: &Files) -> Vec<String> {
    let mut out = Vec::new();
    let none = "none".to_string();
    for name in ours.keys().chain(go.keys()).collect::<BTreeSet<_>>() {
        let [ours, go] = [ours, go].map(|x| x.get(name).unwrap_or(&none));
        if ours != go {
            out.push(format!("{name}: {ours}\n    Go has: {go}"));
        }
    }
    out
}

#[test]
fn commands_do_the_same() -> Result<(), String> {
    match std::env::var_os(EXPORT) {
        Some(dir) => exported(Path::new(&dir)),
        None => committed(),
    }
}

/// What a run of the cases came to.
struct Tally {
    counts: BTreeMap<String, usize>,
    wrong: Vec<String>,
    /// How many steps differ as each of [`DIFFERS`].
    known: [usize; DIFFERS.len()],
    /// How many of [`DIFFERS`] the cases have.
    listed: usize,
}

impl Tally {
    fn new(listed: usize) -> Tally {
        Tally {
            counts: BTreeMap::new(),
            wrong: Vec::new(),
            known: [0; DIFFERS.len()],
            listed,
        }
    }

    /// Adds a step and what differs in it, and answers what is not listed.
    fn step(&mut self, name: &str, step: &Json, at: usize, differs: Vec<Differs>) -> Vec<Differs> {
        let command = step.list("args")[0].str();
        *self.counts.entry(command.to_string()).or_default() += 1;
        let how = if step.int("exit") == 0 {
            "done"
        } else {
            "refused"
        };
        *self.counts.entry(how.to_string()).or_default() += 1;
        let mut left = Vec::new();
        for (part, how) in differs {
            let mut listed = DIFFERS[..self.listed].iter();
            match listed.position(|x| (x.0, x.1) == (name, part)) {
                Some(at) => self.known[at] += 1,
                None => {
                    self.wrong.push(format!("{name} {at} {part}: {how}"));
                    left.push((part, how));
                }
            }
        }
        left
    }

    fn end(mut self) -> Result<(), String> {
        let differ: usize = self.known.iter().sum();
        println!("{:?}, {differ} differ as listed", self.counts);
        let done = self.counts.get("done");
        assert!(done.is_some_and(|x| *x > 150), "{:?}", self.counts);
        let listed = DIFFERS[..self.listed].iter().zip(self.known);
        let miscounted = listed.filter(|(x, count)| x.2 != *count);
        let miscounted = miscounted.map(|(x, n)| format!("{x:?} is listed, and {n} steps differ"));
        self.wrong.extend(miscounted);
        match self.wrong.is_empty() {
            true => Ok(()),
            false => Err(format!(
                "{} differ:\n{}",
                self.wrong.len(),
                self.wrong.join("\n")
            )),
        }
    }
}

/// A part of a step that differs, and how.
type Differs = (&'static str, String);

fn same(out: &mut Vec<Differs>, part: &'static str, ours: &str, go: &str) {
    if ours != go {
        out.push((part, format!("{ours}\n    Go has: {go}")));
    }
}

fn exported(dir: &Path) -> Result<(), String> {
    let text = fs::read_to_string(dir.join("packages.json")).map_err(|x| x.to_string())?;
    let all = parse(&text)?;
    let mut tally = Tally::new(DIFFERS.len());
    for (number, case) in all.list("cases").iter().enumerate() {
        let scratch = Scratch::new(&number.to_string()).map_err(|x| x.to_string())?;
        for (at, step) in case.list("steps").iter().enumerate() {
            let did = run(&dir.join("git"), &scratch.0, case, step, &BTreeMap::new());
            let Some(did) = did.map_err(|x| x.to_string())? else {
                continue;
            };
            tally.step(case.text("name"), step, at, did.beside_go(step));
        }
    }
    tally.end()
}

/// Requires each command to do what is written of it.
fn committed() -> Result<(), String> {
    let name = json::committed("packages.txt");
    let file = fs::read_to_string(&name).map_err(|x| format!("{}: {x}", name.display()))?;
    let lines: Vec<String> = file.lines().map(json::in_json).collect();
    let made = Scratch::new("git").map_err(|x| x.to_string())?;
    repositories(&made.0).map_err(|x| x.to_string())?;
    let shown = made.0.display().to_string();
    let mut tally = Tally::new(2);
    let mut bodies = BTreeMap::new();
    let mut written = BTreeMap::new();
    let mut now: Option<(Json, Scratch, Files, Files)> = None;
    for (number, line) in lines.iter().enumerate() {
        let step = parse(line)?;
        if step.has("body") {
            let [name, octets] = ["body", "octets"].map(|x| match step.get(x) {
                Json::Str(Cow::Borrowed(x)) => *x,
                _ => "",
            });
            bodies.insert(name, octets);
            continue;
        }
        if step.has("case") {
            let scratch = Scratch::new(&number.to_string()).map_err(|x| x.to_string())?;
            now = Some((step, scratch, Files::new(), Files::new()));
            continue;
        }
        let (case, scratch, work, cache) = now.as_mut().expect("a case before a step");
        let did = run(&made.0, &scratch.0, case, &step, &bodies);
        let Some(mut did) = did.map_err(|x| x.to_string())? else {
            continue;
        };
        did.errors = did.errors.replace(&shown, "$GIT");
        did.git = did.git.replace(&shown, "$GIT");
        let mut differs = Vec::new();
        let texts = [
            ("exit", did.exit.to_string(), step.int("exit").to_string()),
            ("stdout", did.text.clone(), step.text("stdout").to_string()),
            (
                "stderr",
                did.errors.clone(),
                step.text("stderr").to_string(),
            ),
            ("git_log", did.git.clone(), step.text("git_log").to_string()),
        ];
        for (part, ours, wanted) in &texts {
            same(&mut differs, part, ours, wanted);
        }
        did.asked_for(&step, &mut differs);
        let lists = [
            ("entries", listed(&did.entries), step.get("entries")),
            ("work", changed(work, &did.work), step.get("work")),
            ("cache", changed(cache, &did.cache), step.get("cache")),
        ];
        for (part, ours, wanted) in &lists {
            let ours_read = json::in_json(ours);
            let ours_read = parse(&ours_read)?;
            if format!("{ours_read:?}") != format!("{wanted:?}") {
                differs.push((part, format!("{ours}\n    is to be: {wanted:?}")));
            }
        }
        let values: BTreeMap<&str, String> = { lists.iter().map(|x| (x.0, x.1.clone())) }
            .chain(
                texts[1..]
                    .iter()
                    .map(|x| (x.0, json::quote(x.1.as_bytes()))),
            )
            .chain([("exit", texts[0].1.clone())])
            .collect();
        (*work, *cache) = (did.work, did.cache);
        let mut line = file.lines().nth(number).unwrap_or_default().to_string();
        for (part, _) in tally.step(case.text("case"), &step, number + 1, differs) {
            let value = values.get(part);
            line = value.map_or(line.clone(), |x| json::with(&line, part, x));
            written.insert(number, line.clone());
        }
    }
    if json::write(EXPORT, "packages.txt", &file, &written) {
        return Ok(());
    }
    tally.end()
}

/// A list of texts as a line of the cases has it.
fn listed(all: &[String]) -> String {
    let all = all.iter().map(|x| json::quote(x.as_bytes()));
    format!("[{}]", all.collect::<Vec<_>>().join(","))
}

/// What is different in `after`, as a line of the cases has it.
fn changed(before: &Files, after: &Files) -> String {
    let names: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let names = names
        .into_iter()
        .filter(|x| before.get(*x) != after.get(*x));
    let all = names.map(|name| {
        let text = after.get(name).map(|x| json::quote(x.as_bytes()));
        format!("\"{name}\":{}", text.unwrap_or("null".to_string()))
    });
    format!("{{{}}}", all.collect::<Vec<_>>().join(","))
}

/// The dates of the commits, which their names are made of.
const DATE: &str = "1798695888 -0500";

/// Makes the repositories that git reads in `dir`, and the `git` that reads
/// them, as `gitHost` of the Go test does. They have the commits that it made
/// for the cases.
fn repositories(dir: &Path) -> std::io::Result<()> {
    let shown = dir.display();
    let mut config = "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n[core]\n\tsshCommand = ssh -i key\n".to_string();
    for from in [
        "https://public.example.org/",
        "https://refuses.example.org/",
        "ssh://git@private.example.org/",
    ] {
        config += &format!("[url \"file://{shown}/repos/\"]\n\tinsteadOf = {from}\n");
    }
    write(&dir.join("config"), &config)?;
    let git = dir.join("bin/git");
    write(&git, &GIT.replace("@DIR@", &shown.to_string()))?;
    set_mode(&git, 0o755)?;
    let tools = dir.join("repos/team/tools");
    let package = |name: &str| format!("[package]\nname = \"{name}\"\n");
    let run = |args: &[&str]| -> std::io::Result<()> {
        let mut run = Command::new(&git);
        run.args(args).current_dir(&tools);
        run.env("GIT_AUTHOR_DATE", DATE)
            .env("GIT_COMMITTER_DATE", DATE);
        let done = run.output()?;
        assert!(done.status.success(), "git {args:?}: {done:?}");
        Ok(())
    };
    for version in ["v0.1.0", "v0.1.1"] {
        write(&tools.join("nomi.toml"), &package("tools"))?;
        let two = format!("# {version}\npub fn two() -> Int\n  2\nend\n");
        write(&tools.join("main.nomi"), &two)?;
        write(&tools.join("sub/nomi.toml"), &package("sub"))?;
        write(
            &tools.join("sub/main.nomi"),
            "pub fn three() -> Int\n  3\nend\n",
        )?;
        if version == "v0.1.0" {
            run(&["init", "-q"])?;
        }
        run(&["add", "nomi.toml", "main.nomi", "sub"])?;
        run(&["commit", "-q", "-m", version])?;
        match version {
            "v0.1.0" => run(&["tag", version])?,
            _ => run(&["tag", "-a", "-m", version, version])?,
        }
    }
    run(&["tag", "nightly"])
}

/// A `git` that writes down how it was called, and has hosts of its own. `@DIR@`
/// is the directory of the repositories.
const GIT: &str = r#"#!/bin/sh
echo "$GIT_TERMINAL_PROMPT $LC_ALL [$GIT_SSH_COMMAND] $*" >> '@DIR@/git.log'
case "$*" in
*https://private.example.org/*)
  echo "fatal: could not read Username for 'https://private.example.org': terminal prompts disabled" >&2
  exit 128;;
*https://locked.example.org/*|*ssh://git@locked.example.org/*)
  echo "fatal: Authentication failed for 'https://locked.example.org/'" >&2
  exit 128;;
*https://silent.example.org/*) exit 3;;
*fetch*https://refuses.example.org/*0123456789abcdef*)
  echo "fatal: remote error: upload-pack: not our ref 0123456789abcdef" >&2
  exit 128;;
esac
export GIT_CONFIG_GLOBAL='@DIR@/config' GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
exec git "$@"
"#;

/// What a command did.
struct Did {
    exit: i64,
    text: String,
    errors: String,
    entries: Vec<String>,
    asked: BTreeSet<String>,
    git: String,
    work: Files,
    cache: Files,
}

/// Does a step in `base`, and answers what its command did when it has one.
/// `git` is the directory of the repositories.
fn run(
    git: &Path,
    base: &Path,
    case: &Json,
    step: &Json,
    bodies: &BTreeMap<&str, &str>,
) -> std::io::Result<Option<Did>> {
    for (name, text) in step.get("edits").fields() {
        let path = base.join(name);
        if let Some(parent) = path.parent().filter(|x| x.is_dir()) {
            set_mode(parent, 0o755)?;
        }
        remove(&path)?;
        if !text.is_null() {
            write(&path, text.str())?;
        }
    }
    let Some((name, args)) = step.list("args").split_first() else {
        return Ok(None);
    };
    let here = base.join(step.text("dir"));
    fs::create_dir_all(&here)?;
    let here = fs::canonicalize(here)?;
    let shown = base.display().to_string();
    let args = args.iter().map(|x| x.str().replace("$CASE", &shown));
    let args: Vec<String> = args.collect();
    let git_log = git.join("git.log");
    let _ = fs::remove_file(&git_log);
    let host = Replay {
        answers: step.get("answers"),
        bodies,
        asked: RefCell::default(),
        log: RefCell::default(),
    };
    let mut session = session(base.join("cache"), here, &host);
    session.settings.release = Some(case.text("release").to_string()).filter(|x| !x.is_empty());
    session.git = case.flag("git").then(|| git.join("bin/git"));
    session.served = ["example.com", "github.com"]
        .map(|x| (x.to_string(), "$HOST".to_string()))
        .to_vec();
    let done = command::run(name.str(), &args, &session);
    let done = done.unwrap_or_else(|| Err("not a command".to_string()));
    let mut errors = host.log.take();
    let (exit, text, entries) = match done {
        Ok(done) => (0, done.text, done.entries),
        Err(why) => {
            errors += &format!("{why}\n");
            (1, String::new(), Vec::new())
        }
    };
    let plain = |x: &str| x.replace(&shown, "$CASE");
    Ok(Some(Did {
        exit,
        text: plain(&text),
        errors: plain(&errors),
        entries,
        asked: host.asked.take(),
        git: plain(&fs::read_to_string(&git_log).unwrap_or_default()),
        work: texts(&base.join("work"))?,
        cache: cached(&base.join("cache"))?,
    }))
}

impl Did {
    /// Requires it to have asked for what `step` has answers to.
    fn asked_for(&self, step: &Json, out: &mut Vec<Differs>) {
        let asked: Vec<_> = self.asked.iter().map(|x| &**x).collect();
        let mut wanted: Vec<_> = { step.get("answers").fields().iter() }
            .map(|x| x.0)
            .collect();
        wanted.sort_unstable();
        same(out, "requests", &asked.join("\n"), &wanted.join("\n"));
    }

    /// Each part that is not as Go's, in a step of the export.
    fn beside_go(&self, step: &Json) -> Vec<Differs> {
        let mut out = Vec::new();
        let exit = step.int("exit").to_string();
        same(&mut out, "exit", &self.exit.to_string(), &exit);
        same(&mut out, "stderr", &self.errors, step.text("stderr"));
        let go = step.text("stdout");
        match go.strip_prefix(&*self.text) {
            // What Go says next is of the effects that the entries have.
            Some(rest) if !self.entries.is_empty() => {
                let is_unchecked = rest.starts_with("could not work out the effects of ");
                let named = rest.lines().skip_while(|x| *x != "packages").skip(1);
                let named = named.take_while(|x| x.starts_with("  "));
                let named = named.filter_map(|x| x.strip_prefix("  "));
                let named: Vec<_> = named.filter(|x| !x.starts_with(' ')).collect();
                if !is_unchecked {
                    let ours = self.entries.join(" ");
                    same(&mut out, "entries", &ours, &named.join(" "));
                }
            }
            _ => same(&mut out, "stdout", &self.text, go),
        }
        self.asked_for(step, &mut out);
        same(&mut out, "git", &self.git, step.text("git_log"));
        let files = |name: &str| -> Files {
            let all = step.get(name).fields().iter();
            all.map(|(name, x)| (name.to_string(), x.str().to_string()))
                .collect()
        };
        for (part, ours) in [("work", &self.work), ("cache", &self.cache)] {
            let how = between(ours, &files(part));
            out.extend(how.into_iter().map(|x| (part, x)));
        }
        out
    }
}

/// A host that no command may ask.
struct NoHost;

impl Host for NoHost {
    fn get(&self, url: &str) -> Result<Answer, String> {
        Err(format!("asked for {url}"))
    }

    fn log(&self, _: &str) {}

    fn imports(&self, _: &str) -> Vec<Import> {
        Vec::new()
    }
}

#[test]
fn takes_a_package_from_a_local_repository() -> Result<(), String> {
    let scratch = Scratch::new("local").map_err(|x| x.to_string())?;
    let base = &scratch.0;
    let file = |name: &str, text: &str| write(&base.join(name), text).map_err(|x| x.to_string());
    file(
        "repos/team/tools/nomi.toml",
        "[package]\nname = \"tools\"\n",
    )?;
    file(
        "repos/team/tools/main.nomi",
        "pub fn two(): Int\n  2\nend\n",
    )?;
    file("app/nomi.toml", "# mine\n[package]\nname = \"app\"\n")?;
    let shown = base.display();
    file("config", &format!("[user]\nname = Test\nemail = test@example.com\n[url \"file://{shown}/repos/\"]\ninsteadOf = https://git.example.org/\n"))?;
    // The address becomes a path on the disk, and git may use no other.
    let git = base.join("git");
    file("git", &format!("#!/bin/sh\nexport GIT_CONFIG_GLOBAL='{shown}/config' GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file\nexec git \"$@\"\n"))?;
    set_mode(&git, 0o755).map_err(|x| x.to_string())?;
    for args in [
        "init -q",
        "add nomi.toml main.nomi",
        "commit -q -m one",
        "tag v0.1.0",
    ] {
        let mut run = Command::new(&git);
        run.args(args.split(' '))
            .current_dir(base.join("repos/team/tools"));
        let done = run.output().map_err(|x| x.to_string())?;
        assert!(done.status.success(), "git {args}: {done:?}");
    }
    let mut session = session(base.join("cache"), base.join("app"), &NoHost);
    session.git = Some(git);
    let run = |name: &str, args: &[&str]| {
        let args: Vec<_> = args.iter().map(|x| x.to_string()).collect();
        command::run(name, &args, &session).unwrap_or_else(|| Err("not a command".to_string()))
    };
    let text = |name: &str| fs::read_to_string(base.join("app").join(name)).unwrap_or_default();
    let done = run("add", &["git.example.org/team/tools"])?;
    assert_eq!(
        done.text,
        "added tools, git.example.org/team/tools v0.1.0 (import tools)\n"
    );
    let manifest = "# mine\n[package]\nname = \"app\"\n\n[dependencies]\ntools = { repo = \"git.example.org/team/tools\", version = \"v0.1.0\" }\n";
    assert_eq!(text("nomi.toml"), manifest);
    let lock = text("nomi.lock");
    assert!(lock.contains("git.example.org/team/tools"), "{lock}");
    let done = run("fetch", &["--offline"])?;
    assert_eq!(done.text, "1 package in the package cache for .\n");
    assert_eq!(text("nomi.lock"), lock);
    // A run fills an empty cache as the lock has it, and takes nothing else.
    let app = base.join("app");
    remove(&base.join("cache")).map_err(|x| x.to_string())?;
    let done = fetch_locked(&app, &session).map_err(|x| x.to_string())?;
    let packages: Vec<_> = done.packages.iter().map(|x| x.to_string()).collect();
    assert_eq!(packages, ["git.example.org/team/tools v0.1.0"]);
    assert!(base.join("cache/git.example.org").is_dir());
    file("app/nomi.lock", "")?;
    let refused = fetch_locked(&app, &session).err().map(|x| x.to_string());
    let refused = refused.unwrap_or_default();
    assert!(refused.contains("nomi.lock has no entry"), "{refused}");
    file("app/nomi.lock", &lock)?;
    let done = run("remove", &["tools"])?;
    assert_eq!(
        done.text,
        "removed tools (git.example.org/team/tools v0.1.0)\n"
    );
    assert_eq!(text("nomi.toml"), "# mine\n[package]\nname = \"app\"\n");
    Ok(())
}
