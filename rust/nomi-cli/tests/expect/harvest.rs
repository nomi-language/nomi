//! The programs that the tests of the Go compiler and engine ran or checked, which
//! this repository holds with what each one prints: `tests/harvest/<package>/<Go
//! test file>.expect`, and `differ.txt` beside them.
//!
//! A record is one of any golden file ([`records`](crate::records)) with two
//! kinds of line more: `A` is the command that runs the program, and the `S`
//! lines are its files, each after a line with its path and how many bytes it
//! has. The file `<stdin>` is its standard input. `<dir>` in a file or in what
//! is printed is the directory that the program is written to and runs in.
//!
//! [`import`] adds the programs that a test binary of Go's wrote for
//! `NOMI_HARVEST` (`internal/harvest`), with what the Go command that `NOMI_GO`
//! names answers for each.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use nomi_compile::cases::declares;
use nomi_compile::command::files::parse;
use nomi_syntax::ast::NodeKind;

use crate::commands::{below, name_of, Commands};
use crate::records::{Golden, Program, Record};
use crate::{each, Source, Sources};

/// The first lines of each file.
const HEAD: &str = "\
# Programs that tests of the Go compiler and engine ran, and what each prints.
# rust/nomi-cli/tests/expect checks and writes this file.
#
# C <test>@<hash> / A <command> / E <exit> / N <cases> / H <sha256 of T>
# S <a line of the program's files> / T <a line of what it prints>";

/// Every record below `dir`, each named by its file and its own name.
pub fn read(dir: &Path) -> Result<Golden, String> {
    let mut all = Golden {
        head: HEAD.to_string(),
        records: BTreeMap::new(),
    };
    for path in below(dir)? {
        let Some(file) = name_of(dir, &path) else {
            continue;
        };
        let Some(file) = file.strip_suffix(".expect") else {
            continue;
        };
        for (name, record) in Golden::read(&path)?.records {
            if record.program.is_none() {
                return Err(format!("{file}: {name} has no program"));
            }
            all.records.insert(format!("{file}/{name}"), record);
        }
    }
    Ok(all)
}

/// Writes `all`, and takes away a file that has no record left.
pub fn write(dir: &Path, all: Golden) -> Result<(), String> {
    let failed = |path: &Path, why: std::io::Error| format!("{}: {why}", path.display());
    let mut files = BTreeMap::new();
    for (name, record) in all.records {
        let (file, name) = name.rsplit_once('/').ok_or("a record is of no file")?;
        let golden = files.entry(file.to_string()).or_insert_with(|| Golden {
            head: HEAD.to_string(),
            records: BTreeMap::new(),
        });
        golden.records.insert(name.to_string(), record);
    }
    for path in below(dir)? {
        let name = name_of(dir, &path).unwrap_or_default();
        let is_kept = |file: &str| files.contains_key(file);
        if name.strip_suffix(".expect").is_some_and(|x| !is_kept(x)) {
            fs::remove_file(&path).map_err(|why| failed(&path, why))?;
        }
    }
    for (file, golden) in files {
        let path = dir.join(format!("{file}.expect"));
        let parent = path.parent().unwrap_or(dir);
        fs::create_dir_all(parent).map_err(|why| failed(parent, why))?;
        golden.write(&path)?;
    }
    Ok(())
}

pub fn sources(all: &Golden) -> Sources {
    let programs = all.records.iter();
    let named =
        programs.filter_map(|(x, y)| Some((x.clone(), Source::Program(y.program.clone()?))));
    named.collect()
}

/// `differ.txt`: a record and the reason it is there, with ` :: ` between.
///
/// A reason that starts with [`GO_IS_WRONG`] is of a record whose answer is the
/// right one and not Go's, which the engine gives. Any other is of a record
/// whose answer is Go's, which the engine does not give yet.
pub struct Listed(BTreeMap<String, String>);

const GO_IS_WRONG: &str = "Go is wrong: ";

impl Listed {
    pub fn read(dir: &Path, all: &Golden) -> Result<Listed, String> {
        let path = dir.join("differ.txt");
        let text = fs::read_to_string(&path).map_err(|why| format!("differ.txt: {why}"))?;
        let mut listed = BTreeMap::new();
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, why) = line.split_once(" :: ").unwrap_or((line, ""));
            if why.is_empty() {
                return Err(format!("differ.txt: no reason: {line}"));
            }
            if !all.records.contains_key(name) {
                return Err(format!("differ.txt: there is no record {name}"));
            }
            if listed.insert(name.to_string(), why.to_string()).is_some() {
                return Err(format!("differ.txt: twice: {name}"));
            }
        }
        Ok(Listed(listed))
    }

    /// Why the engine does not give the answer that is recorded.
    pub fn is_behind(&self, name: &str) -> Option<&str> {
        let why = self.0.get(name)?;
        (!why.starts_with(GO_IS_WRONG)).then_some(why)
    }
}

/// How the command that `program` is given to is chosen.
fn words(entry: &str, text: &str, files: &str) -> String {
    let verb = match parse(text.as_bytes()) {
        Ok(tree) if declares(&tree) => "test --all --timeout 0",
        Ok(tree) => {
            let is_main = |x: &NodeKind| matches!(x, NodeKind::FuncDef(x) if &*x.name == "main");
            match tree.iter().any(|x| is_main(&x.kind)) && !reaches_out(files) {
                true => "run",
                false => "check",
            }
        }
        Err(_) => "check",
    };
    format!("{verb} {entry}")
}

/// Whether a program may do something to the machine it runs on or to another
/// one: it starts programs, or it names a file or a host beyond its directory
/// and has what reaches it. No test of Go's ran one of those.
fn reaches_out(files: &str) -> bool {
    let imports = |module: &str| {
        let after = files
            .match_indices(module)
            .map(|x| &files[x.0 + module.len()..]);
        { after }.any(|x| !x.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    };
    let is_far = |x: &str| {
        let near = ["localhost", "127.0.0.1", "[::1]"];
        !near.iter().any(|y| x.starts_with(y))
    };
    let mut hosts = files.match_indices("://").map(|x| &files[x.0 + 3..]);
    let nets = [
        "std::http",
        "std::net",
        "std::udp",
        "std::websocket",
        "std::mail",
    ];
    imports("std::process")
        || imports("std::fs") && files.contains("\"/")
        || nets.iter().any(|x| imports(x)) && hosts.any(is_far)
}

/// What the name of the file that is written last of a program ends with: its
/// tests run the program, or only check it (`internal/harvest`).
const RUN: &str = "run";
const CHECK: &str = "check";

/// A program that was written out, by the name of its record.
fn harvested(raw: &Path, run: &Path) -> Result<(String, Program), String> {
    let failed = |why: std::io::Error| format!("{}: {why}", run.display());
    let dir = run.with_extension("");
    let name = name_of(raw, &dir).ok_or("a name that is not text")?;
    let entry = fs::read_to_string(run).map_err(failed)?;
    let mut files = BTreeMap::new();
    for path in below(&dir)? {
        let text = fs::read_to_string(&path).map_err(failed)?;
        files.insert(name_of(&dir, &path).ok_or("a name that is not text")?, text);
    }
    let stdin = run.with_extension("stdin");
    if stdin.is_file() {
        let text = fs::read_to_string(&stdin).map_err(failed)?;
        files.insert(Program::STDIN.to_string(), text);
    }
    let text = files
        .get(&entry)
        .ok_or_else(|| format!("{name}: no entry"))?;
    let all: String = files.values().map(String::as_str).collect();
    let words = match run.extension() {
        Some(x) if x == CHECK => format!("{CHECK} {entry}"),
        _ => words(&entry, text, &all),
    };
    Ok((name, Program::new(words, &files)))
}

/// Adds to `all` each program below `raw` that it does not hold, with what
/// `go` answers. One that `all` holds keeps its name and its answer, and a new
/// one of two tests has the first name of the two. One that is only checked is
/// held by a record that runs it too.
pub fn import(
    raw: &Path,
    go: &Commands,
    repository: &Path,
    all: &mut Golden,
) -> Result<(), String> {
    let held: HashSet<Program> = { all.records.values() }
        .filter_map(|x| x.program.clone())
        .collect();
    let texts: HashSet<(&str, &str)> = held.iter().map(Program::text).collect();
    let mut new = BTreeMap::<Program, String>::new();
    let mut count = 0;
    for path in below(raw)? {
        if path.extension().is_none_or(|x| x != RUN && x != CHECK) {
            continue;
        }
        count += 1;
        let (name, program) = harvested(raw, &path)?;
        let is_checked = program.is_only_checked() && texts.contains(&program.text());
        if held.contains(&program) || is_checked {
            continue;
        }
        let first = new.entry(program).or_insert_with(|| name.clone());
        if name < *first {
            *first = name;
        }
    }
    let new: Vec<(Program, String)> = new.into_iter().collect();
    println!("harvest: {count} written out, {} of them new", new.len());
    // What one run prints and another does not is no answer.
    let answers = each(&new, |(program, _)| {
        let record = answer(go, repository, program)?;
        match answer(go, repository, program)?.differs_from(Some(&record)) {
            None => Ok(record),
            Some(_) => Err("it does not print the same twice".to_string()),
        }
    });
    let mut left = BTreeMap::<_, usize>::new();
    for ((_, name), record) in new.into_iter().zip(answers) {
        match record {
            Ok(record) => {
                all.records.insert(name, record);
            }
            Err(why) => {
                println!("harvest: {name}: is left out: {why}");
                *left.entry(why).or_default() += 1;
            }
        }
    }
    println!("harvest: left out: {left:?}");
    Ok(())
}

/// What `go` prints for `program`. It names a file of std by where that was when
/// it was built, which is this repository, and the engine by its path from
/// there.
fn answer(go: &Commands, repository: &Path, program: &Program) -> Result<Record, String> {
    let mut record = go.program(program)?;
    record.mask(&repository.join("std"), "std");
    match record.gap() {
        Some(_) => Err("the compiler or the engine cannot run it".to_string()),
        None => Ok(record),
    }
}
