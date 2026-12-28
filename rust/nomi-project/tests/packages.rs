//! Each command that `TestPackagesExport` (cmd/nomi) runs, run here with the
//! same files, requests, words and exit status.
//!
//! `NOMI_PACKAGES_CASES` names the export's directory. Without it that test
//! checks nothing. The other one makes a repository with git and takes a
//! package from it, and needs no export. Neither asks another machine for
//! anything.
#![cfg(unix)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use json::{parse, Json};
use nomi_locale::Data;
use nomi_project::packages::{command, fetch_locked, Answer, Host, Import, Session};
use nomi_project::Settings;
use nomi_syntax::ast::{ImportStmt, NodeKind};
use nomi_syntax::{lexer, parser};

#[allow(dead_code)]
#[path = "../../nomi-build/tests/go/json.rs"]
mod json;

/// What differs from Go's: a case, the part of its steps that does, in how many
/// steps, and why.
const DIFFERS: [(&str, &str, usize, &str); 3] = [
    (
        "layout/not_toml",
        "stderr",
        9,
        "the TOML parsers word a syntax error each in their own way",
    ),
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
        let hex = found.text("body").as_bytes();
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
        let tokens = lexer::lex(text.as_bytes());
        let one = |line: u32, x: &ImportStmt| {
            let name = match &x.module_path.first()?.kind {
                NodeKind::Ident(x) => x.name.to_string(),
                NodeKind::TypeIdent(x) => x.name.to_string(),
                _ => return None,
            };
            Some(Import { line, name })
        };
        let mut out = Vec::new();
        for node in parser::parse_resilient(&tokens).nodes {
            match &node.kind {
                NodeKind::ImportStmt(x) => out.extend(one(node.pos().line, x)),
                NodeKind::ImportBlock(x) => {
                    out.extend(x.entries.iter().filter_map(|x| one(x.pos().line, &x.kind)));
                }
                _ => {}
            }
        }
        out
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
    let Some(dir) = std::env::var_os("NOMI_PACKAGES_CASES") else {
        return Ok(());
    };
    let dir = Path::new(&dir);
    let text = fs::read_to_string(dir.join("packages.json")).map_err(|x| x.to_string())?;
    let all = parse(&text)?;
    let mut counts = BTreeMap::<&str, usize>::new();
    let (mut wrong, mut known) = (Vec::new(), [0; DIFFERS.len()]);
    for (number, case) in all.list("cases").iter().enumerate() {
        let scratch = Scratch::new(&number.to_string()).map_err(|x| x.to_string())?;
        for (step, wanted) in case.list("steps").iter().enumerate() {
            let differs = one(dir, &scratch.0, case, wanted).map_err(|x| x.to_string())?;
            let what = match wanted.list("args").first() {
                None => continue,
                Some(command) => command.str(),
            };
            *counts.entry(what).or_default() += 1;
            let how = if wanted.int("exit") == 0 {
                "done"
            } else {
                "refused"
            };
            *counts.entry(how).or_default() += 1;
            for (part, how) in differs {
                let name = case.text("name");
                match DIFFERS.iter().position(|x| (x.0, x.1) == (name, part)) {
                    Some(at) => known[at] += 1,
                    None => wrong.push(format!("{name} {step} {part}: {how}")),
                }
            }
        }
    }
    let listed: usize = known.iter().sum();
    println!("{counts:?}, {listed} differ as listed");
    assert!(counts.get("done").is_some_and(|x| *x > 150), "{counts:?}");
    let miscounted = DIFFERS.iter().zip(known).filter(|(x, count)| x.2 != *count);
    wrong.extend(miscounted.map(|(x, count)| format!("{x:?} is listed, and {count} steps differ")));
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!("{} differ:\n{}", wrong.len(), wrong.join("\n"))),
    }
}

/// Runs a step in `base`, and answers each part that differs, with how.
fn one(
    dir: &Path,
    base: &Path,
    case: &Json,
    step: &Json,
) -> std::io::Result<Vec<(&'static str, String)>> {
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
        return Ok(Vec::new());
    };
    let here = base.join(step.text("dir"));
    fs::create_dir_all(&here)?;
    let here = fs::canonicalize(here)?;
    let shown = base.display().to_string();
    let args = args.iter().map(|x| x.str().replace("$CASE", &shown));
    let args: Vec<String> = args.collect();
    let git_log = dir.join("git/git.log");
    let _ = fs::remove_file(&git_log);
    let host = Replay {
        answers: step.get("answers"),
        asked: RefCell::default(),
        log: RefCell::default(),
    };
    let mut session = session(base.join("cache"), here, &host);
    session.settings.release = Some(case.text("release").to_string()).filter(|x| !x.is_empty());
    session.git = case.flag("git").then(|| dir.join("git/bin/git"));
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
    let mut out = Vec::new();
    let mut same = |part, ours: &str, go: &str| {
        if ours != go {
            out.push((part, format!("{ours}\n    Go has: {go}")));
        }
    };
    same("exit", &exit.to_string(), &step.int("exit").to_string());
    same("stderr", &plain(&errors), step.text("stderr"));
    let (text, go) = (plain(&text), step.text("stdout"));
    match go.strip_prefix(&*text) {
        // What Go says next is of the effects that the entries have.
        Some(rest) if !entries.is_empty() => {
            let is_unchecked = rest.starts_with("could not work out the effects of ");
            let named = rest.lines().skip_while(|x| *x != "packages").skip(1);
            let named = named.take_while(|x| x.starts_with("  "));
            let named = named.filter_map(|x| x.strip_prefix("  "));
            let named: Vec<_> = named.filter(|x| !x.starts_with(' ')).collect();
            if !is_unchecked {
                same("entries", &entries.join(" "), &named.join(" "));
            }
        }
        _ => same("stdout", &text, go),
    }
    let asked: Vec<_> = host.asked.take().into_iter().collect();
    let mut wanted: Vec<_> = { step.get("answers").fields().iter() }
        .map(|x| x.0)
        .collect();
    wanted.sort_unstable();
    same("requests", &asked.join("\n"), &wanted.join("\n"));
    let git = fs::read_to_string(&git_log).unwrap_or_default();
    same("git", &plain(&git), step.text("git_log"));
    let files = |name: &str| -> Files {
        let all = step.get(name).fields().iter();
        all.map(|(name, x)| (name.to_string(), x.str().to_string()))
            .collect()
    };
    for (part, ours) in [
        ("work", texts(&base.join("work"))?),
        ("cache", cached(&base.join("cache"))?),
    ] {
        let how = between(&ours, &files(part));
        out.extend(how.into_iter().map(|x| (part, x)));
    }
    Ok(out)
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
