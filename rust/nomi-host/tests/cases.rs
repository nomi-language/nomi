//! Holds the host functions to committed answers.
//!
//! Each line of `cases/calls.txt` is one JSON object: a function's name, its
//! arguments, and what it answers or the text of its fault. A String's bytes
//! are its text in quotes ([`text`] says how a value is written), and the first
//! line names the locales. This test requires every case to agree.
//!
//! The second test runs the scripts of file operations of `cases/files.txt`,
//! which are written in the same way, each on a disk's directory or a sandbox
//! of its own. Their answers are those of macOS, and [`on`] has the ones that
//! Linux and Windows give otherwise, or says that Windows has no such answer.
//! Two more ask a sandbox, and a directory that `fs.within` confines, for what
//! each script of the disk does, and take the disk's answers. Another asks each
//! for many operations on many paths, one at a time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::task::Waker;

use nomi_host::{
    find, Context, Display, Embedded, FakeProcesses, FileSystem, Got, Locales, PhraseTables, Reply,
    Standard, Wants,
};
use nomi_num::{Decimal, Int};
use nomi_rt::{
    hash_key, Bytes, Find, Halt, Handle, Layout, List, Map, Record, RecordKind, Shared, Step, Str,
    TypeDesc, Value, VariantDesc, RESULT,
};

#[path = "../../nomi-text/tests/json/mod.rs"]
#[allow(dead_code)]
mod json;
#[path = "../../nomi-locale/tests/programs/mod.rs"]
mod programs;

/// The seed that the hashes of the cases are of.
const SEED: &str = nomi_text::hash::TEST_SEED;

#[test]
fn every_case_agrees() {
    let file = json::cases("calls.txt");
    // Before anything is hashed, since a process has one key.
    std::env::set_var("NOMI_HASH_SEED", SEED);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut functions: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = BTreeMap::new();
    let mut program = Program::default();
    for (number, line) in file.lines().enumerate() {
        if line.starts_with(r#"{"locales":["#) {
            program.locales = programs::program(&json::parse(line));
            continue;
        }
        let read = Case::read(&in_digits(line));
        let case = read.unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let args: Option<Vec<Value>> = case.args.iter().map(|a| Reader::value(a)).collect();
        let args = args.unwrap_or_else(|| panic!("line {}: the arguments of {line}", number + 1));
        let host = find(&case.name).unwrap_or_else(|| panic!("no host function {}", case.name));
        let got = match host.call(&mut program, &args) {
            Ok(Reply::Value(value)) => Ok(text(&value)),
            Ok(Reply::Ask(_)) => Err("a function that waits".to_owned()),
            Err(Halt::Fault(fault)) => Err(fault.to_string()),
            Err(other) => Err(format!("{other:?}")),
        };
        if got != case.want {
            failures.insert(number, answered(line, &got));
            if failures.len() <= 40 {
                let shown = |r: &Result<String, String>| -> String {
                    format!("{r:?}").chars().take(400).collect()
                };
                println!(
                    "line {}: {}({}): got {}, want {}",
                    number + 1,
                    case.name,
                    case.args.join(", ").chars().take(400).collect::<String>(),
                    shown(&got),
                    shown(&case.want)
                );
            }
        }
        *functions.entry(case.name).or_default() += 1;
    }
    for (name, count) in &functions {
        let prefix = name.split('.').next().unwrap_or_default();
        *counts.entry(prefix.to_owned()).or_default() += count;
    }
    let total: usize = counts.values().sum();
    println!(
        "{} of {total} cases agree, over {} functions",
        total - failures.len(),
        functions.len()
    );
    for (prefix, count) in &counts {
        println!("  {prefix}: {count}");
    }
    assert!(total > 0, "the file holds no cases");
    if !json::write("calls.txt", &file, &failures) {
        let failures = failures.len();
        assert_eq!(failures, 0, "of {total} cases, this many differ");
    }
}

/// A line of a case with a String's bytes in hexadecimal. A fault's text is a
/// string of JSON.
fn in_digits(line: &str) -> String {
    match line.split_once(FAULT) {
        Some((call, fault)) => json::in_hexadecimal(call) + FAULT + fault,
        None => json::in_hexadecimal(line),
    }
}

/// What comes before an answer in a line, and before a fault.
const WANT: &str = r#"],"want":"#;
const FAULT: &str = r#"],"fault":"#;

/// The committed line of a call with another answer.
fn answered(line: &str, got: &Result<String, String>) -> String {
    let call = line.rsplit_once(WANT).or_else(|| line.split_once(FAULT));
    let (call, _) = call.expect("a line has an answer");
    match got {
        Ok(value) => format!("{call}{WANT}\"{}\"}}", json::in_quotes(value)),
        Err(fault) => format!(
            "{call}{FAULT}{}}}",
            json::in_json(&json::quote(fault.as_bytes()))
        ),
    }
}

#[test]
fn every_script_of_file_operations_agrees() {
    let file = json::cases("files.txt");
    let is_writing = json::is_writing();
    std::env::set_var("NOMI_HASH_SEED", SEED);
    let base = std::env::temp_dir().join(format!("nomi-files-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("a directory for the scripts");
    let base = base.canonicalize().expect("that directory");
    // Windows answers its own form of a path, and a program gets one with `/`.
    let base = base.to_str().expect("a path that is text");
    let base = match cfg!(windows) {
        true => PathBuf::from(base.trim_start_matches(r"\\?\").replace('\\', "/")),
        false => PathBuf::from(base),
    };
    let temp = base.join("tmp");
    std::fs::create_dir_all(&temp).expect("a temporary directory");
    // Windows has the second.
    for name in ["TMPDIR", "TMP"] {
        std::env::set_var(name, &temp);
    }

    let (mut total, mut failures, mut scripts) = (0, BTreeMap::new(), 0);
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    // How many operations Windows is not asked for, or may refuse, by reason and
    // function.
    let mut unmade: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut program = Program::default();
    let mut kept: Vec<Value> = Vec::new();
    // The directory that each of those keeps in its place on Windows.
    let mut held: Vec<Option<PathBuf>> = Vec::new();
    // The names a script has for its directories, and what they are here.
    let mut names: Vec<(String, String)> = Vec::new();
    let mut script = String::new();
    let mut skipping = false;
    // Whether the script read something since it last set a file's times.
    let mut has_read = false;
    for (number, line) in file.lines().enumerate() {
        if let Some(kind) = line.strip_prefix(r#"{"script":""#) {
            scripts += 1;
            script = format!("{} {scripts}", kind.trim_end_matches("\"}"));
            (kept, held) = (Vec::new(), Vec::new());
            (skipping, has_read) = (false, false);
            let temp = &temp
                .to_str()
                .expect("a path that is text")
                .replace('\\', "/");
            names = vec![(hex("/TMP"), hex(temp))];
            if script.starts_with("disk") {
                let root = base.join(scripts.to_string()).join("in/root");
                std::fs::create_dir_all(&root).expect("the script's directory");
                let root = root.to_str().expect("a path that is text");
                let root = root.replace('\\', "/");
                names.push((hex("/ROOT"), hex(&root)));
                program.files = Some(FileSystem::disk(Some(root)));
            }
            continue;
        }
        if skipping {
            continue;
        }
        let written = line;
        let line = in_digits(line);
        let ours = names.iter().fold(line.clone(), |line, (theirs, ours)| {
            line.replace(theirs, ours)
        });
        let case = Case::read(&ours).unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let theirs = Case::read(&line).expect("the same line");
        let is_other = cfg!(not(target_os = "macos")) && script.starts_with("disk");
        let want = match is_other {
            true => on(std::env::consts::OS, &theirs, has_read),
            false => Some(theirs.want.clone()),
        };
        let reads = ["read", "list", "copy"]
            .iter()
            .any(|x| case.name.contains(x));
        has_read = !case.name.ends_with("set_times") && (has_read || reads);
        let args: Vec<Value> = case.args.iter().map(|text| value_of(text, &kept)).collect();
        // What an operation that Windows is not asked for changed has not changed.
        let has_changed = |r: &Result<String, String>| r.as_ref().is_ok_and(|x| is_change(x));
        let changes = has_changed(&theirs.want);
        let elsewhere = match cfg!(windows) && is_other {
            true => why_found_elsewhere(&case.name, &args),
            false => None,
        };
        // What the path in a link leads elsewhere is asked for, since most of it
        // agrees all the same, and it is left out only when it does not.
        let (want, unasked) = match want {
            None => (theirs.want, Some(NOT_THERE)),
            Some(want) => (want, elsewhere.filter(|why| *why != DOTS_OF_LINK)),
        };
        if let Some(why) = unasked {
            *unmade.entry(why).or_default().entry(case.name).or_default() += 1;
            skipping = changes;
            continue;
        }
        total += 1;
        let reply = answer_of(&case.name, &mut program, &args);
        let got = match reply {
            Ok(value) => Ok(kept_or_text(&case.name, &value, &mut kept)),
            Err(Halt::Fault(fault)) => Err(fault.to_string()),
            Err(Halt::Unsupported(what)) => {
                *refused.entry(what.to_string()).or_default() += 1;
                // What was to change has not.
                skipping = changes;
                continue;
            }
            Err(other) => Err(format!("{other:?}")),
        };
        let steady = |text: String| {
            let text = names
                .iter()
                .fold(text, |text, (theirs, ours)| text.replace(ours, theirs));
            match case.name.ends_with("metadata") {
                true if is_other => of_any_disk(&steady_metadata(&text), has_read),
                true => steady_metadata(&text),
                false => text,
            }
        };
        let got = got.map(steady);
        let held_there = || {
            let is_held = changes && is_of_what_is_held(&case.name, &args, &got, &held);
            is_held.then_some(HELD)
        };
        let otherwise = match cfg!(windows) && is_other && got != want {
            true => held_there().or(elsewhere),
            false => None,
        };
        if let Some(why) = otherwise {
            *unmade.entry(why).or_default().entry(case.name).or_default() += 1;
            // One of the two has changed what the other has not.
            skipping = changes || has_changed(&got);
            continue;
        }
        if kept.len() > held.len() {
            held.push(directory_kept(&case.name, &args));
        }
        if ["close", "discard"].iter().any(|x| case.name.ends_with(x)) {
            let slot = case.args[0].strip_prefix('@').expect("a handle");
            held[slot.parse::<usize>().expect("a number")] = None;
        }
        if let Some(error) = want
            .as_ref()
            .ok()
            .and_then(|w| w.split("rio.Error#").nth(1))
        {
            let kind = error.split(['(', ')']).next().unwrap_or_default();
            *kinds.entry(kind.to_owned()).or_default() += 1;
        }
        if got != want {
            failures.insert(number, answered(written, &got));
            println!(
                "line {} ({script}): {}({}): got {}, want {}",
                number + 1,
                case.name,
                readable(&case.args.join(", ")),
                readable(&format!("{got:?}")),
                readable(&format!("{want:?}")),
            );
            // What it does from here on follows from this.
            skipping = !is_writing;
        }
    }
    let differ = failures.len();
    println!("{total} operations of {scripts} scripts, {differ} of which differ");
    println!("  errors: {kinds:?}");
    println!("  not supported: {refused:?}");
    for (why, functions) in &unmade {
        println!("  not compared, {why}: {functions:?}");
    }
    // Windows keeps a directory that a handle of a script is in.
    drop((kept, program));
    remove(&base);
    assert!(total > 0, "the file holds no scripts");
    if !json::write("files.txt", &file, &failures) {
        assert_eq!(differ, 0, "scripts that differ");
    }
}

/// The value of an argument, which may be one that was kept.
fn value_of(text: &str, kept: &[Value]) -> Value {
    match text.strip_prefix('@') {
        Some(slot) => kept[slot.parse::<usize>().expect("a number")].clone(),
        None => Reader::value(text).unwrap_or_else(|| panic!("the argument {text}")),
    }
}

/// What a function answers once it has waited for the time it asks for.
fn answer_of(name: &str, program: &mut Program, args: &[Value]) -> Result<Value, Halt> {
    let host = find(name).unwrap_or_else(|| panic!("no host function {name}"));
    let mut reply = host.call(program, args)?;
    loop {
        let ask = match reply {
            Reply::Value(value) => return Ok(value),
            Reply::Ask(ask) => ask,
        };
        let nanos = match ask.wants() {
            Wants::Time(nanos) => *nanos,
            // It looks again.
            Wants::Outside(_) => 100_000,
            _ => panic!("{name} waits for a program"),
        };
        std::thread::sleep(std::time::Duration::from_nanos(nanos));
        reply = ask.answer(program, &Value::Unit)?;
    }
}

/// Plays each script of the disk in a sandbox too, whose answers are to be those
/// of the disk but for what [`of_sandbox`] says.
#[test]
fn the_sandbox_answers_what_the_disk_does() {
    let names = vec![(hex("/TMP"), hex("/tmp"))];
    plays_as_the_disk(Stand {
        name: "the sandbox",
        start: &mut |program, _| {
            let now = program.now();
            program.files = Some(FileSystem::memory("/ROOT", now, &[]));
            names.clone()
        },
        here: Ok,
        why_not: why_not_of_sandbox,
        // A writer of the disk holds octets back, which a read after it misses.
        goes_on: false,
        want: |case| case.want.clone(),
        text: |case, text, has_read| match case.name.ends_with("metadata") {
            true => of_sandbox(text, has_read),
            false => text.to_owned(),
        },
    });
}

/// Plays each script of the whole disk under a `Dir` too. A path has one answer
/// in both, but for what [`why_not_of_directory`] says and for what an error calls
/// its operation.
#[cfg(unix)]
#[test]
fn a_directory_answers_what_the_whole_disk_does() {
    let base = std::env::temp_dir().join(format!("nomi-under-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("a directory for the scripts");
    let base = base.canonicalize().expect("that directory");
    plays_as_the_disk(Stand {
        name: "a directory",
        start: &mut |program, number| {
            let root = base.join(number.to_string());
            std::fs::create_dir_all(&root).expect("the script's directory");
            let root = root.to_str().expect("a path that is text").to_owned();
            let names = vec![(hex("/ROOT"), hex(&root))];
            program.files = Some(FileSystem::disk(Some(root)));
            names
        },
        here: |here| {
            let args = [here, Value::string(".".to_owned())];
            let dir = answer_of("fs/host.within", &mut Program::default(), &args)?;
            Ok(handle_of(&dir))
        },
        why_not: why_not_of_directory,
        goes_on: true,
        want: |case| on(std::env::consts::OS, case, false).expect("an answer of Unix"),
        text: |case, text, has_read| {
            let text = match case.name.ends_with("metadata") {
                true => of_any_disk(&steady_metadata(text), has_read),
                false => text.to_owned(),
            };
            without_operation(&text)
        },
    });
    remove(&base);
}

/// Each operation on each path, in a new tree of each of four file systems: the
/// whole disk, a `Dir` of it, a sandbox and a `Dir` of that. They answer the same,
/// and leave the same tree. Linux is not asked, whose kernel says something else
/// of some paths that a slash ends.
#[cfg(target_os = "macos")]
#[test]
fn a_path_has_one_answer() {
    // `a` and `d/b` are files, and `new` is not there. Of the links `la` leads to
    // `a`, `ld` to `d`, `le` to `e`, `lm` to nothing and `lo` to itself.
    const NAMES: [&str; 30] = [
        "a",
        "d",
        "e",
        "la",
        "ld",
        "le",
        "lm",
        "lo",
        "new",
        "d/b",
        "d/c",
        "a/x",
        "d/new",
        "new/x",
        "la/x",
        "ld/b",
        "ld/new",
        "lm/x",
        "lo/x",
        "new/x/y",
        "a/../a",
        "d/../a",
        "d/../new",
        "la/../a",
        "ld/../a",
        "d/c/..",
        "./d",
        "/ROOT/a",
        "/ROOT/d/../a",
        "/ROOT/new/../d",
    ];
    // `@` is the path, and the numbers are those of a mode of writing or of access.
    const OPERATIONS: [&str; 26] = [
        "create_dir @ false",
        "create_dir @ true",
        "remove @",
        "remove_all @",
        "rename a @",
        "rename d @",
        "rename ld @",
        "rename @ moved",
        "rename @ e",
        "copy a @",
        "copy @ a",
        "write @ 0",
        "write @ 1",
        "write @ 2",
        "write @ 3",
        "open_file @ 0",
        "open_file @ 2",
        "list @",
        "link_metadata @",
        "read @",
        "read_link @",
        "create_symlink @ a",
        "create_link @ a",
        "create_link new @",
        "within @",
        "touch @",
    ];
    let base = std::env::temp_dir().join(format!("nomi-answers-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("a directory for the trees");
    let base = base.canonicalize().expect("that directory");
    let (mut number, mut total, mut differ) = (0, 0, 0);
    for operation in OPERATIONS {
        for path in NAMES
            .iter()
            .flat_map(|x| ["", "/", "/."].map(|end| format!("{x}{end}")))
        {
            let answers = ["the disk", "a `Dir`", "a sandbox", "a `Dir` of it"].map(|on| {
                number += 1;
                let mut program = Program::default();
                let root = match on.contains("sandbox") || on.contains("it") {
                    false => {
                        let root = base.join(number.to_string());
                        std::fs::create_dir(&root).expect("a tree");
                        let root = root.to_str().expect("a path that is text").to_owned();
                        program.files = Some(FileSystem::disk(Some(root.clone())));
                        root
                    }
                    true => {
                        let now = program.now();
                        program.files = Some(FileSystem::memory("/work", now, &[]));
                        "/work".to_owned()
                    }
                };
                let here = answer_of("fs/host.here", &mut program, &[]).expect("the files");
                let mut call = |files: &Value, line: &str| {
                    let (name, args) = line.split_once(' ').expect("an operation");
                    let args = args.split(' ').map(|arg| match arg {
                        "false" | "true" => Value::Bool(arg == "true"),
                        "0" | "1" | "2" | "3" => Value::Int(arg.parse::<i64>().unwrap().into()),
                        arg => Value::string(arg.replace("/ROOT", &root)),
                    });
                    let mut args: Vec<Value> = [files.clone()].into_iter().chain(args).collect();
                    if name == "write" {
                        args.insert(2, Value::Bytes(b"new"[..].into()));
                    }
                    answer_of(&format!("fs/host.{name}"), &mut program, &args).expect("an answer")
                };
                for line in [
                    "touch a",
                    "create_dir d false",
                    "create_dir e false",
                    "create_dir d/c false",
                    "touch d/b",
                    "create_symlink la a",
                    "create_symlink ld d",
                    "create_symlink le e",
                    "create_symlink lm missing",
                    "create_symlink lo lo",
                ] {
                    let made = text(&call(&here, line));
                    assert_eq!(made, "rresults.Result#Ok(u)", "{line}");
                }
                let files = match on.contains("Dir") {
                    true => handle_of(&call(&here, "within .")),
                    false => here.clone(),
                };
                let got = call(&files, &operation.replace('@', &path));
                let got = match got.as_variant().and_then(|got| got.payload()) {
                    Some(Value::Handle(_)) => "a handle".to_owned(),
                    _ => without_operation(&of_sandbox(&text(&got), true)),
                };
                let mut tree = String::new();
                let dirs = [
                    ".", "a", "d", "e", "d/c", "moved", "moved/c", "new", "new/x", "d/new",
                    "missing",
                ];
                for dir in dirs {
                    tree += &readable(&text(&call(&here, &format!("list {dir}"))));
                }
                let got = readable(&got).replace(&root, "/ROOT");
                (on, got, tree)
            });
            total += 1;
            let [(_, want, left), others @ ..] = &answers;
            for (on, got, tree) in others {
                if got != want || tree != left {
                    differ += 1;
                    println!("{operation} of {path}: {on} answers {got}, the disk {want}");
                    println!("  and leaves {tree}, the disk {left}");
                }
            }
        }
    }
    println!("{total} operations, {differ} answers of which differ");
    remove(&base);
    assert_eq!(differ, 0);
}

/// The names that a script has for its directories, and what they are.
type Named = Vec<(String, String)>;

/// A file system that the scripts of the disk are played in.
struct Stand<'a> {
    name: &'a str,
    /// Gives the program an empty one for the script of a number, and answers the
    /// names that the script has for its directories, and what they are there.
    start: &'a mut dyn FnMut(&mut Program, usize) -> Named,
    /// What a script works on, from what `fs/host.here` answers.
    here: fn(Value) -> Result<Value, Halt>,
    /// Why its answer is not compared with that of the disk.
    why_not: fn(&Case, &Result<String, String>) -> Option<&'static str>,
    /// Whether a script goes on after that, when neither changed anything.
    goes_on: bool,
    /// What the disk answers.
    want: fn(&Case) -> Result<String, String>,
    /// An answer's text with what is the same in both. Something was read since a
    /// file's times were set, or nothing was.
    text: fn(&Case, &str, bool) -> String,
}

/// Holds the answers of each script of the disk in `stand` to those of the disk.
fn plays_as_the_disk(stand: Stand) {
    std::env::set_var("NOMI_HASH_SEED", SEED);
    let mut program = Program::default();
    let (mut total, mut differ, mut scripts) = (0, 0, 0);
    let mut unasked: BTreeMap<&str, usize> = BTreeMap::new();
    let mut kept: Vec<Value> = Vec::new();
    let mut names = Vec::new();
    let (mut skipping, mut has_read) = (true, false);
    for (number, line) in json::cases("files.txt").lines().enumerate() {
        if let Some(kind) = line.strip_prefix(r#"{"script":""#) {
            (skipping, has_read) = (!kind.starts_with("disk"), false);
            kept.clear();
            scripts += 1;
            if !skipping {
                names = (stand.start)(&mut program, scripts);
            }
            continue;
        }
        if skipping {
            continue;
        }
        let line = names.iter().fold(in_digits(line), |line, (theirs, ours)| {
            line.replace(theirs, ours)
        });
        let case = Case::read(&line).unwrap_or_else(|| panic!("line {}", number + 1));
        has_read |= ["read", "list", "copy"]
            .iter()
            .any(|x| case.name.contains(x));
        has_read &= !case.name.ends_with("set_times");
        let of_both = |answer: Result<String, String>| {
            answer.map(|text| (stand.text)(&case, &text, has_read))
        };
        let args: Vec<Value> = case.args.iter().map(|text| value_of(text, &kept)).collect();
        let mut answer = answer_of(&case.name, &mut program, &args);
        if case.name == "fs/host.here" {
            answer = answer.and_then(stand.here);
        }
        let got = match answer {
            Ok(value) => Ok(kept_or_text(&case.name, &value, &mut kept)),
            Err(Halt::Fault(fault)) => Err(fault.to_string()),
            Err(other) => Err(format!("{other:?}")),
        };
        if let Some(why) = (stand.why_not)(&case, &got) {
            *unasked.entry(why).or_default() += 1;
            let has_changed = |r: &Result<String, String>| r.as_ref().is_ok_and(|x| is_change(x));
            // One of the two has changed what the other has not.
            skipping = !stand.goes_on || has_changed(&case.want) || has_changed(&got);
            continue;
        }
        total += 1;
        let (got, want) = (of_both(got), of_both((stand.want)(&case)));
        if got != want {
            differ += 1;
            println!(
                "line {}: {}({}): {} answers {}, the disk {}",
                number + 1,
                case.name,
                readable(&case.args.join(", ")),
                stand.name,
                readable(&format!("{got:?}")),
                readable(&format!("{want:?}")),
            );
            skipping = true;
        }
    }
    println!("{total} operations, {differ} of which differ; not asked: {unasked:?}");
    assert!(total > 1000, "the file holds few scripts of the disk");
    assert_eq!(differ, 0);
}

/// The handle that an operation answered.
#[cfg(unix)]
fn handle_of(answer: &Value) -> Value {
    let handle = answer.as_variant().and_then(|answer| answer.payload());
    handle.expect("a handle").clone()
}

/// Why what a `Dir` answers is not compared with what the whole disk does, or
/// `None` when it is. It has no directory for temporary ones, and looks up no
/// user.
#[cfg(unix)]
fn why_not_of_directory(case: &Case, got: &Result<String, String>) -> Option<&'static str> {
    let has = |what: &str| got.as_ref().is_ok_and(|text| text.contains(what));
    match () {
        () if case.name.ends_with("owner_name") => Some("users"),
        () if case.name.ends_with("temp_dir") => Some("temporary directories"),
        () if has(&hex("the path leads outside")) => Some("paths that lead out"),
        () => None,
    }
}

/// An error's text without the operation that it names.
#[cfg(unix)]
fn without_operation(text: &str) -> String {
    let start = "rresults.Result#Err(rio.Error#Other(";
    match text.strip_prefix(start).and_then(|x| x.split_once(',')) {
        Some((_, rest)) => format!("{start}{rest}"),
        None => text.to_owned(),
    }
}

/// Why what the sandbox answers is not compared with what the disk does, or `None`
/// when it is. It has no users, and it refuses nothing for a permission or for a
/// name's length.
fn why_not_of_sandbox(case: &Case, _: &Result<String, String>) -> Option<&'static str> {
    let has = |kind: &str| case.want.as_ref().is_ok_and(|text| text.contains(kind));
    let is_long = |arg: &String| arg.len() > 2 * 255;
    match () {
        () if case.name.ends_with("owner_name") => Some("users"),
        () if case.name.ends_with("disk_usage") => Some("sizes"),
        () if has("rio.Error#PermissionDenied(") => Some("permissions"),
        () if case.args.iter().any(is_long) => Some("long names"),
        () => None,
    }
}

/// The text of metadata with what a sandbox has of it: no owner, every
/// permission for a symlink, and nothing of what a disk makes up. The time a
/// file was made, which macOS moves back to when it was modified, is left out.
fn of_sandbox(text: &str, has_read: bool) -> String {
    let text = of_any_disk(&steady_metadata(text), has_read);
    with_fields(&text, |kind, n, field| match n {
        3 if kind == LINK => "roption.Option#Some(~)".to_owned(),
        6 | 10 | 11 => NONE.to_owned(),
        _ => field.to_owned(),
    })
}

/// An answer's text, or its number when it is kept: a handle, or a name made
/// up at random.
fn kept_or_text(name: &str, value: &Value, kept: &mut Vec<Value>) -> String {
    let variant = |r: &Record| r.variant_of(RESULT).is_some();
    let held = match value.as_variant().filter(variant) {
        Some(record) if record.variant_of(RESULT) == Some("Err") => None,
        Some(record) => record.payload(),
        None => Some(value),
    };
    let random = name.starts_with("fs/host.make_temp");
    match held.filter(|held| random || matches!(held, Value::Handle(_))) {
        Some(held) => {
            kept.push(held.clone());
            format!("@{}", kept.len() - 1)
        }
        None => text(value),
    }
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// What `system` answers a call that macOS answers as its case has it, or
/// `None` when it is not one to ask of it. A read since a file's times were set
/// is `has_read`.
fn on(system: &str, case: &Case, has_read: bool) -> Option<Result<String, String>> {
    let text = match &case.want {
        Ok(text) => text,
        fault => return Some(fault.clone()),
    };
    let text = match system {
        "linux" => Some(on_linux(case, text)),
        "windows" => on_windows(case, text),
        _ => return Some(Ok(text.clone())),
    }?;
    Some(Ok(match case.name.ends_with("metadata") {
        true => of_any_disk(&text, has_read),
        false => text,
    }))
}

/// std::fs reads no time of creation on Linux, a symlink has every permission
/// there, and the group with the number 0 has another name.
fn on_linux(case: &Case, text: &str) -> String {
    if case.name.ends_with("owner_name") {
        return text.replace(&hex("wheel"), &hex("root"));
    }
    if !case.name.ends_with("metadata") {
        return text.to_owned();
    }
    with_fields(text, |kind, n, field| match n {
        3 if kind == LINK => "roption.Option#Some(i511)".to_owned(),
        6 => NONE.to_owned(),
        _ => field.to_owned(),
    })
}

/// On Windows a file has no owner, its one permission is that it is read-only,
/// a time is kept in hundreds of nanoseconds, and nothing says when a file was
/// last changed.
///
/// Two kinds of operation are not asked of it ([`NOT_THERE`]). One is refused on
/// Unix for a permission that Windows has not. The other takes a lock, which there
/// keeps reads and writes out too, and is changed and let go of by other rules:
/// the tests of `files/disk/windows.rs` have them. So a script there has no lock
/// to let go of.
fn on_windows(case: &Case, text: &str) -> Option<String> {
    let name = case.name.rsplit(['.', '/']).next().unwrap_or_default();
    let is_error = |kind: &str| text.contains(&format!("rio.Error#{kind}("));
    Some(match name {
        "owner_name" => NONE.to_owned(),
        "lock" if text.contains("#Err(") => text.to_owned(),
        "lock" if case.args[1] != "i0" => return None,
        // A directory gets no second name on any system.
        "create_link" => text.to_owned(),
        _ if is_error("PermissionDenied") && case.name.starts_with("fs/host.") => return None,
        "metadata" | "link_metadata" => with_fields(text, |kind, n, field| {
            let number = field.strip_prefix("roption.Option#Some(i");
            let number = number.and_then(|x| x.strip_suffix(')')?.parse::<i64>().ok());
            match (n, number) {
                (2 | 4, Some(at)) => format!("roption.Option#Some(i{})", at - at.rem_euclid(100)),
                (3, Some(mode)) => {
                    let all = if kind == DIRECTORY { 0o111 } else { 0 };
                    let mode = match kind == LINK || mode & 0o200 != 0 {
                        true => 0o666 | all,
                        false => 0o444 | all,
                    };
                    format!("roption.Option#Some(i{mode})")
                }
                // macOS says that a file is no younger than its last change.
                (6, _) => "roption.Option#Some(~)".to_owned(),
                (5 | 10 | 11, _) => NONE.to_owned(),
                _ => field.to_owned(),
            }
        }),
        _ => text.to_owned(),
    })
}

/// Whether an operation that answers `text` has made, changed or opened
/// something.
fn is_change(text: &str) -> bool {
    text == "rresults.Result#Ok(u)" || text.starts_with('@')
}

/// Why an operation is not compared on Windows.
const NOT_THERE: &str = "a permission that Windows has not, or a lock";
const DOTS: &str = "a `..` after a link or a missing name";
const DOTS_OF_LINK: &str = "the same in the path that a link holds";
const MADE_BEFORE: &str = "a link that was made before the directory it leads to";
const HELD: &str = "a directory that an open handle is in";

/// The operations whose last name is not followed when it is a link. One of them
/// does when it makes the directories above too, `create_dir`: a link to a
/// directory is one that is there.
const OF_LINKS: [&str; 8] = [
    "link_metadata",
    "read_link",
    "remove",
    "remove_all",
    "rename",
    "create_symlink",
    "create_link",
    "create_dir",
];

/// The directory of the files that a call is handed, and its paths.
fn paths_of<'a>(name: &str, args: &'a [Value]) -> Option<(PathBuf, Vec<&'a str>)> {
    let (files, paths) = args.split_first()?;
    if !name.starts_with("fs/host.") || !matches!(files, Value::Handle(_)) {
        return None;
    }
    let here = find("fs/host.current_dir")?.call(&mut Program::default(), &args[..1]);
    let Ok(Reply::Value(here)) = here else {
        return None;
    };
    let Value::String(here) = here.as_variant()?.payload()? else {
        return None;
    };
    // The target of a link is no path that it finds.
    let most = if name.ends_with("symlink") { 1 } else { 2 };
    let paths = paths.iter().take(most).filter_map(|path| match path {
        Value::String(path) => Some(&**path),
        _ => None,
    });
    Some((PathBuf::from(&**here), paths.collect()))
}

/// The directory that Windows lets nobody move or remove while the handle that
/// a call answered is open: that of a `Dir`, or the one that a file is in.
fn directory_kept(name: &str, args: &[Value]) -> Option<PathBuf> {
    let (here, paths) = paths_of(name, args)?;
    let path = here.join(paths.first()?);
    match std::fs::canonicalize(&path) {
        Ok(path) if path.is_dir() => Some(path),
        Ok(path) => Some(path.parent()?.to_owned()),
        // It has its name once it is closed.
        Err(_) => std::fs::canonicalize(path.parent()?).ok(),
    }
}

/// Whether a failure is Windows' refusal to move or remove a directory that a
/// handle is in, as an operation that did is answered elsewhere.
fn is_of_what_is_held(
    name: &str,
    args: &[Value],
    got: &Result<String, String>,
    held: &[Option<PathBuf>],
) -> bool {
    let refused = [
        format!("s{})", hex("EBUSY")),
        "PermissionDenied(".to_owned(),
    ];
    let is_refused = |got: &String| refused.iter().any(|x| got.contains(x));
    let moves = ["rename", "remove", "remove_all"].map(|x| format!("fs/host.{x}"));
    if !moves.iter().any(|x| x == name) || !got.as_ref().is_ok_and(is_refused) {
        return false;
    }
    let moved = paths_of(name, args).and_then(|(here, paths)| Some(here.join(paths.first()?)));
    let moved = moved.filter(|path| std::fs::symlink_metadata(path).is_ok_and(|x| x.is_dir()));
    let moved = moved.and_then(|path| std::fs::canonicalize(path).ok());
    moved.is_some_and(|moved| held.iter().flatten().any(|x| x.starts_with(&moved)))
}

/// Why the names of a call lead to another place on Windows than on Unix, or
/// `None` when they lead to the same. Windows takes the name before a `..` off
/// whatever it is, in a path and in the one that a link holds, where Unix leaves
/// the directory that a link leads to, and looks for the name. And a link that
/// was made before the directory it leads to is one to a file on Windows, which
/// leads nowhere.
fn why_found_elsewhere(name: &str, args: &[Value]) -> Option<&'static str> {
    let (here, paths) = paths_of(name, args)?;
    let has_parents =
        name.ends_with("create_dir") && matches!(args.last(), Some(Value::Bool(true)));
    let follows = has_parents || !OF_LINKS.iter().any(|x| name.ends_with(x));
    let whys = paths.iter();
    let whys = whys.filter_map(|path| why_elsewhere(&here, path, follows, 0));
    // One that is of the path itself goes before one that is of a link's.
    whys.min_by_key(|why| *why == DOTS_OF_LINK)
}

/// `links` is how many links led to `path`.
fn why_elsewhere(here: &Path, path: &str, follows: bool, links: usize) -> Option<&'static str> {
    // An absolute path takes the place of the directory.
    let (mut at, names) = match path.rsplit_once(":/") {
        Some((drive, names)) => (PathBuf::from(format!("{drive}:/")), names),
        None if path.starts_with('/') => (PathBuf::from("/"), path),
        None => (here.to_owned(), path),
    };
    let is_name = |name: &&str| !matches!(*name, "" | ".");
    let mut names = names.split('/').filter(is_name).peekable();
    let mut of_link = None;
    while let Some(name) = names.next() {
        if name == ".." {
            let found = std::fs::symlink_metadata(&at);
            if !found.is_ok_and(|found| found.is_dir()) {
                return Some(if links == 0 { DOTS } else { DOTS_OF_LINK });
            }
            at.pop();
            continue;
        }
        at.push(name);
        if leads_to_directory(&at) && !at.is_dir() {
            return Some(MADE_BEFORE);
        }
        let is_followed = follows || names.peek().is_some() || path.ends_with('/');
        // A search gives up after as many.
        if !is_followed || links > 8 {
            continue;
        }
        let Ok(target) = std::fs::read_link(&at) else {
            continue;
        };
        let target = target.to_string_lossy().replace('\\', "/");
        let above = at.parent().unwrap_or(&at);
        match why_elsewhere(above, &target, true, links + 1) {
            Some(why) if why != DOTS_OF_LINK => return Some(why),
            why => of_link = of_link.or(why),
        }
    }
    of_link
}

/// Whether the path that a link holds is that of a directory.
fn leads_to_directory(link: &Path) -> bool {
    let target = std::fs::read_link(link).ok();
    let target = target.and_then(|target| Some(link.parent()?.join(target)));
    target.is_some_and(|target| target.is_dir())
}

/// A name before a `..` is a link or missing, in a path or behind a link.
#[test]
fn a_path_that_windows_reads_otherwise_is_known() {
    let dir = std::env::temp_dir().join(format!("nomi-elsewhere-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("site/d")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    std::fs::write(dir.join("site/a"), "").unwrap();
    let files = FileSystem::disk(Some(dir.to_str().unwrap().to_owned()));
    let mut program = Program {
        files: Some(files),
        ..Program::default()
    };
    let mut call = |name: &str, args: &[&str]| {
        let here = find("fs/host.here").unwrap().call(&mut program, &[]);
        let Ok(Reply::Value(here)) = here else {
            panic!("no files");
        };
        let args = args.iter().map(|x| Value::string((*x).to_owned()));
        // With the directories above it.
        let parents = (name == "fs/host.create_dir").then_some(Value::Bool(true));
        let args = std::iter::once(here).chain(args).chain(parents);
        let args: Vec<Value> = args.collect();
        let why = why_found_elsewhere(name, &args);
        let done = find(name).unwrap().call(&mut program, &args);
        assert!(matches!(done, Ok(Reply::Value(_))), "{name}");
        why
    };
    for (name, args, want) in [
        ("create_symlink", &["site/in", "d/../a"][..], None),
        ("create_symlink", &["site/round", "round"], None),
        ("open", &["site/in"], None),
        ("open", &["site/round"], None),
        ("open", &["site/d/../a"], None),
        ("open", &["site/none/../a"], Some(DOTS)),
        ("remove_all", &["site/d"], None),
        ("open", &["site/in"], Some(DOTS_OF_LINK)),
        ("create_symlink", &["site/d", "../out"], None),
        ("open", &["site/d/../a"], Some(DOTS)),
        ("open", &["site/in"], Some(DOTS_OF_LINK)),
        ("create_dir", &["site/in"], Some(DOTS_OF_LINK)),
        ("open", &["site/in/../a"], Some(DOTS)),
        ("rename", &["site/in/b", "site/d/../a"], Some(DOTS)),
        ("read_link", &["site/in"], None),
        ("remove", &["site/in/"], Some(DOTS_OF_LINK)),
        ("rename", &["site/a", "site/in/b"], Some(DOTS_OF_LINK)),
        ("link_metadata", &["site/d/b"], None),
    ] {
        let name = format!("fs/host.{name}");
        assert_eq!(call(&name, args), want, "{name}({args:?})");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The text of metadata without what a disk makes up for a directory, which is
/// its size and how many names it has, and without the time of a read when there
/// was one, which a disk may not note (std::fs, `Metadata.accessed`).
fn of_any_disk(text: &str, has_read: bool) -> String {
    with_fields(text, |kind, n, field| match (kind, n) {
        (DIRECTORY, 1 | 7) => "roption.Option#Some(~)".to_owned(),
        (_, 4) if has_read => "roption.Option#Some(~)".to_owned(),
        _ => field.to_owned(),
    })
}

/// The first field of the metadata of a directory, and of a symlink.
const DIRECTORY: &str = "roption.Option#Some(i1)";
const LINK: &str = "roption.Option#Some(i2)";
const NONE: &str = "roption.Option#None()";

/// The text of a file's metadata with each field as `of` has it, which is given
/// the first one, the field's number and its text.
fn with_fields(text: &str, of: impl Fn(&str, usize, &str) -> String) -> String {
    let (ok, end) = ("rresults.Result#Ok([", "])");
    let inner = text.strip_prefix(ok).and_then(|x| x.strip_suffix(end));
    let Some(inner) = inner else {
        return text.to_owned();
    };
    let kind = inner.split(',').next().unwrap_or_default();
    let fields = inner.split(',').enumerate();
    let fields: Vec<String> = fields.map(|(n, field)| of(kind, n, field)).collect();
    format!("{ok}{}{end}", fields.join(","))
}

/// The answers are of a run on Linux, and of the rules for Windows
/// ([`on_windows`]).
#[test]
fn what_each_system_answers_is_known_from_what_macos_does() {
    let some = |x: &str| format!("roption.Option#Some({x})");
    let metadata = |fields: [&str; 12]| {
        let fields = fields.map(|x| match x {
            "" => NONE.to_owned(),
            x => some(x),
        });
        format!("rresults.Result#Ok([{}])", fields.join(","))
    };
    let of_system = |system: &str, name: &str, args: &str, want: &str| {
        let line = format!(r#"{{"name":"fs/host.{name}","args":[{args}],"want":"{want}"}}"#);
        on(system, &Case::read(&in_digits(&line)).unwrap(), false).map(Result::unwrap)
    };
    let answer = |name: &str, args: &str, want: &str| {
        let macos = of_system("macos", name, args, want).unwrap();
        assert_eq!(macos, json::in_hexadecimal(want));
        of_system("linux", name, args, want).unwrap()
    };
    let of = |kind, size, mode, made, names| {
        metadata([
            kind, size, "~", mode, "~", "~", made, names, "~", "~", "~", "~",
        ])
    };
    for (macos, linux) in [
        (
            of("i0", "i6", "i420", "~", "i1"),
            of("i0", "i6", "i420", "", "i1"),
        ),
        (
            of("i1", "i64", "i493", "~", "i2"),
            of("i1", "~", "i493", "", "~"),
        ),
        (
            of("i2", "i9", "i493", "~", "i1"),
            of("i2", "i9", "i511", "", "i1"),
        ),
    ] {
        assert_eq!(answer("link_metadata", r#""@0","s'd'""#, &macos), linux);
    }
    let directory = of("i1", "i4096", "i493", "", "i2");
    assert_eq!(
        of_any_disk(&directory, false),
        of("i1", "~", "i493", "", "~")
    );
    let read = |at| {
        metadata([
            "i0", "i6", "~", "i420", at, "~", "", "i1", "~", "~", "~", "~",
        ])
    };
    assert_eq!(of_any_disk(&read("i-1"), false), read("i-1"));
    assert_eq!(of_any_disk(&read("i-1"), true), read("~"));

    let group = |name: &str| some(&format!("s'{name}'"));
    let named = answer("owner_name", r#""@0","i0","ttrue""#, &group("wheel"));
    assert_eq!(named, json::in_hexadecimal(&group("root")));

    let windows = |name: &str, args: &str, want: &str| of_system("windows", name, args, want);
    let owned = |fields: [&str; 6], mode, changed, owner| {
        let [kind, size, modified, accessed, made, names] = fields;
        metadata([
            kind, size, modified, mode, accessed, changed, made, names, "~", "~", owner, owner,
        ])
    };
    for (fields, mode, want, mode_there) in [
        (
            ["i0", "i6", "i-1", "i123", "i-1", "i1"],
            "i420",
            ["i0", "i6", "i-100", "i100", "~", "i1"],
            "i438",
        ),
        (
            ["i0", "i6", "~", "~", "~", "i2"],
            "i256",
            ["i0", "i6", "~", "~", "~", "i2"],
            "i292",
        ),
        (
            ["i1", "i64", "~", "~", "~", "i3"],
            "i448",
            ["i1", "~", "~", "~", "~", "~"],
            "i511",
        ),
        (
            ["i2", "i9", "~", "~", "~", "i1"],
            "i493",
            ["i2", "i9", "~", "~", "~", "i1"],
            "i438",
        ),
    ] {
        let there = windows("metadata", r#""@0","s'a'""#, &owned(fields, mode, "~", "~"));
        assert_eq!(there, Some(owned(want, mode_there, "", "")));
    }
    let name = windows("owner_name", r#""@0","i0","ttrue""#, &group("wheel"));
    assert_eq!(name.as_deref(), Some(NONE));
    let refused = "rresults.Result#Err(rio.Error#PermissionDenied(s'a'))";
    assert_eq!(windows("remove", r#""@0","s'a'""#, refused), None);
    let taken = "rresults.Result#Ok(ttrue)";
    for (args, want) in [
        (r#""@1","i2","i0","i0""#, None),
        (r#""@1","i1","i0","i5""#, None),
        (r#""@1","i0","i0","i5""#, Some(taken)),
    ] {
        let there = windows("lock", args, taken);
        assert_eq!(there, want.map(json::in_hexadecimal), "{args}");
    }
    let there = windows("lock", r#""@1","i2","i0","i5""#, refused);
    assert_eq!(there, Some(json::in_hexadecimal(refused)));
}

/// Few operations of the scripts are not asked of Windows by what they are, but
/// for the locks.
#[test]
fn windows_is_asked_for_most_operations() {
    let file = json::cases("files.txt");
    let (mut all, mut unasked) = (0, 0);
    let mut is_disk = false;
    for line in file.lines() {
        if let Some(kind) = line.strip_prefix(r#"{"script":""#) {
            is_disk = kind.starts_with("disk");
            continue;
        }
        if is_disk {
            let case = Case::read(&in_digits(line)).unwrap();
            if case.name == "fs/host.lock" {
                continue;
            }
            all += 1;
            unasked += usize::from(on("windows", &case, false).is_none());
        }
    }
    println!("{unasked} of {all} operations are not asked of Windows");
    assert!(unasked > 0 && unasked * 50 < all);
}

/// The text of a file's metadata, with what differs between runs made one.
fn steady_metadata(text: &str) -> String {
    with_fields(text, |kind, n, field| {
        let value = field.strip_prefix("roption.Option#Some(i");
        let Some(value) = value.and_then(|x| x.strip_suffix(')')) else {
            return field.to_owned();
        };
        let value: u64 = value.parse().unwrap_or(0);
        let now = matches!(n, 2 | 4..=6) && value > 1_750_000_000_000_000_000;
        match now || n == 1 && kind == LINK && value > 20 || n >= 8 {
            true => "roption.Option#Some(~)".to_owned(),
            false => field.to_owned(),
        }
    })
}

/// A line's text with its Strings as they are, to be read by a person.
fn readable(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['s', 'b']) {
        let (before, after) = rest.split_at(at);
        let end = after[1..].find(|c: char| !matches!(c, '0'..='9' | 'a'..='f'));
        let end = end.map_or(after.len(), |end| end + 1);
        out.push_str(before);
        let starts = !before.ends_with(|c: char| c.is_alphanumeric());
        match octets(&after[1..end]).filter(|o| starts && !o.is_empty() && end % 2 == 1) {
            Some(octets) => out.push_str(&format!("{:?}", String::from_utf8_lossy(&octets))),
            None => out.push_str(&after[..end]),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out.chars().take(4000).collect()
}

/// Removes a directory whose own modes may forbid it.
fn remove(dir: &Path) {
    // On Windows what is read-only is removed as it is.
    if cfg!(unix) {
        let mut chmod = std::process::Command::new("chmod");
        let done = chmod.args(["-R", "u+rwx"]).arg(dir).status();
        assert!(done.is_ok_and(|status| status.success()), "chmod");
    }
    std::fs::remove_dir_all(dir).expect("the scripts' directories are removed");
}

/// What the functions reach of a program: its locale data, the file system of a
/// script, and no input.
#[derive(Default)]
struct Program {
    locales: Locales,
    files: Option<Shared<FileSystem>>,
    phrases: PhraseTables,
}

impl Context for Program {
    fn locales(&self) -> Result<&Locales, Halt> {
        Ok(&self.locales)
    }

    fn now(&self) -> i64 {
        let since = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        since.as_nanos() as i64
    }

    fn files(&self) -> Shared<FileSystem> {
        let files = self.files.clone();
        files.unwrap_or_else(|| FileSystem::disk(None))
    }

    fn processes(&self) -> Option<Shared<FakeProcesses>> {
        None
    }

    fn stop(&mut self, _: &Handle) {}

    fn display(&self) -> Option<Shared<Display>> {
        None
    }

    fn embedded(&self, _: usize) -> Option<Embedded> {
        None
    }

    fn root(&self) -> String {
        String::new()
    }

    fn phrases(&self) -> &PhraseTables {
        &self.phrases
    }

    fn is_canceled(&self) -> bool {
        false
    }

    fn waker(&self) -> Waker {
        Waker::noop().clone()
    }

    fn away(&mut self, work: &mut dyn FnMut()) {
        work()
    }

    fn tasks(&self) -> (u64, u64) {
        (0, 0)
    }

    fn terminal(&self, _: i64) -> Option<bool> {
        None
    }

    fn write(&mut self, _: Standard, _: &[u8]) {}

    fn read_line(&mut self) -> Result<Got, Halt> {
        Ok(Got::End)
    }

    fn input_is_ready(&mut self, _: std::time::Duration) -> bool {
        true
    }

    fn read_chunk(&mut self, _: usize) -> Result<Got, Halt> {
        Ok(Got::End)
    }
}

struct Case {
    name: String,
    args: Vec<String>,
    want: Result<String, String>,
}

impl Case {
    /// Reads a line, whose keys come in one order.
    fn read(line: &str) -> Option<Case> {
        let mut rest = line.strip_prefix(r#"{"name":"#)?;
        let name = string(&mut rest)?;
        rest = rest.strip_prefix(r#","args":["#)?;
        let mut args = Vec::new();
        while !rest.starts_with(']') {
            rest = rest.strip_prefix(',').unwrap_or(rest);
            args.push(string(&mut rest)?);
        }
        let want = if let Some(value) = rest.strip_prefix(r#"],"want":"#) {
            rest = value;
            Ok(string(&mut rest)?)
        } else {
            rest = rest.strip_prefix(r#"],"fault":"#)?;
            Err(string(&mut rest)?)
        };
        (rest == "}").then_some(Case { name, args, want })
    }
}

/// Reads a JSON string from the front of `rest`.
fn string(rest: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                c @ ('"' | '\\') => out.push(c),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let digits = chars.as_str().get(..4)?;
                    out.push(char::from_u32(u32::from_str_radix(digits, 16).ok()?)?);
                    chars.nth(3);
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    *rest = chars.as_str();
    Some(out)
}

/// Reads an argument.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn value(text: &'a str) -> Option<Value> {
        let mut reader = Reader(text);
        let value = reader.next()?;
        reader.0.is_empty().then_some(value)
    }

    /// Takes what comes before the first of `ends`.
    fn until(&mut self, ends: &[char]) -> &'a str {
        let at = self.0.find(ends).unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(at);
        self.0 = rest;
        word
    }

    fn next(&mut self) -> Option<Value> {
        let kind = self.0.chars().next()?;
        self.0 = &self.0[1..];
        if kind == '[' {
            return Some(Value::List(List::onto(self.items(']')?, List::EMPTY)));
        }
        if kind == '{' {
            let entry = |reader: &mut Self| {
                let key = reader.next()?;
                reader.0 = reader.0.strip_prefix(':')?;
                Some((key, reader.next()?))
            };
            return map(self.until_end('}', entry)?);
        }
        if kind == 'r' {
            let name = self.until(&['(']);
            self.0 = self.0.strip_prefix('(')?;
            let named = |reader: &mut Self| {
                let end = reader
                    .0
                    .find(|c: char| c != '_' && !c.is_ascii_alphabetic());
                let (name, rest) = reader.0.split_at(end?);
                let field = rest.strip_prefix('=').map(|rest| (name, rest));
                if let Some((_, rest)) = field {
                    reader.0 = rest;
                }
                Some((field.map(|(name, _)| name.into()), reader.next()?))
            };
            let read: Vec<(Option<Str>, Value)> = self.until_end(')', named)?;
            let (names, values): (Vec<_>, _) = read.into_iter().unzip();
            let names: Option<Vec<Str>> = names.into_iter().collect();
            return record(name, names.map(|fields| Layout { fields }), values);
        }
        if kind == 'c' {
            let name = self.until(&['(']);
            self.0 = self.0.strip_prefix('(')?;
            let args = self.items(')')?;
            return made(name, &args);
        }
        let word = self.until(&[',', ':', ']', ')', '}']);
        Some(match kind {
            'i' => Value::Int(Int::parse(word)?),
            'f' => Value::Float(f64::from_bits(u64::from_str_radix(word, 16).ok()?)),
            't' => Value::Bool(word.parse().ok()?),
            'y' => Value::Byte(word.parse().ok()?),
            'd' => {
                let (mantissa, scale) = word.split_once('@')?;
                let decimal = Decimal::new(Int::parse(mantissa)?, scale.parse().ok()?);
                Value::Decimal(Shared::new(decimal))
            }
            's' => Value::string(String::from_utf8(octets(word)?).ok()?),
            'b' => Value::Bytes(Bytes::from(&octets(word)?[..])),
            _ => return None,
        })
    }

    fn items(&mut self, end: char) -> Option<Vec<Value>> {
        self.until_end(end, Self::next)
    }

    /// Reads each of what `end` closes.
    fn until_end<T>(&mut self, end: char, item: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let mut items = Vec::new();
        loop {
            if let Some(rest) = self.0.strip_prefix(end) {
                self.0 = rest;
                return Some(items);
            }
            self.0 = self.0.strip_prefix(',').unwrap_or(self.0);
            items.push(item(self)?);
        }
    }
}

/// What a function answers, out of its `Ok`, for an argument no text can hold.
fn made(name: &str, args: &[Value]) -> Option<Value> {
    let Reply::Value(answer) = find(name)?.call(&mut Program::default(), args).ok()? else {
        return None;
    };
    let ok = answer
        .as_variant()
        .filter(|r| r.variant_of(RESULT) == Some("Ok"));
    Some(ok.and_then(|r| r.payload()).unwrap_or(&answer).clone())
}

/// The function whose answer a case compares in the place of a handle.
fn observer(type_name: &str) -> &'static str {
    match type_name {
        "regex.Regex" => "Regex.pattern",
        "bytes.Builder" => "bytes.Builder.to_bytes",
        "hash.Hasher" => "hash.Hasher.finish",
        "dynamic.Dynamic" => "dynamic.Dynamic.inspect",
        "http/host.Handle" => "http/host.wire_body",
        _ => "",
    }
}

/// A variant, a struct when its fields have names, or a distinct.
fn record(name: &str, names: Option<Layout>, fields: Vec<Value>) -> Option<Value> {
    let none = Str::default();
    if let Some((name, variant)) = name.split_once('#') {
        let variant = match fields[..] {
            [] => VariantDesc::bare(variant.into()),
            [_] => VariantDesc::positional(variant.into(), false),
            // Their names are of no account.
            _ => {
                let fields = (0..fields.len()).map(|n| n.to_string().into()).collect();
                VariantDesc::fields(variant.into(), Layout { fields })
            }
        };
        let desc = TypeDesc::enumeration(name.into(), none, vec![variant]);
        return Record::variant(Shared::new(desc), 0, fields);
    }
    let desc = match names {
        Some(layout) => TypeDesc::structure(name.into(), none, layout),
        None => TypeDesc::distinct(name.into(), none, false),
    };
    Record::new(Shared::new(desc), fields)
}

/// A Map whose keys are Strings, which no impl takes part in.
fn map(entries: Vec<(Value, Value)>) -> Option<Value> {
    let mut map = Map::default();
    for (key, value) in entries {
        let mut find = Find::new(*hash_key(), map, key);
        match find.step(&(), None).ok()? {
            Step::Done(found) => map = find.put(found, value),
            Step::Call(never, _) => match never {},
        }
    }
    Some(Value::Map(map))
}

fn octets(word: &str) -> Option<Vec<u8>> {
    let digits = |at| u8::from_str_radix(word.get(at..at + 2)?, 16).ok();
    (0..word.len()).step_by(2).map(digits).collect()
}

/// A value as the cases write it.
fn text(value: &Value) -> String {
    let hex = |octets: &[u8]| -> String { octets.iter().map(|b| format!("{b:02x}")).collect() };
    match value {
        Value::Unit => "u".to_owned(),
        Value::Bool(b) => format!("t{b}"),
        Value::Int(n) => format!("i{n}"),
        Value::Float(x) => format!("f{:016x}", x.to_bits()),
        Value::Byte(b) => format!("y{b}"),
        Value::Decimal(d) => format!("d{}@{}", d.mantissa(), d.scale()),
        Value::String(s) => format!("s{}", hex(s.as_bytes())),
        Value::Bytes(b) => format!("b{}", hex(b)),
        Value::List(items) => {
            let items: Vec<String> = items.iter().map(text).collect();
            format!("[{}]", items.join(","))
        }
        Value::Map(map) => {
            let entry = |(k, v): (&Value, &Value)| format!("{}:{}", text(k), text(v));
            let entries: Vec<String> = map.iter().map(entry).collect();
            format!("{{{}}}", entries.join(","))
        }
        Value::Handle(handle) => {
            let name = handle.type_name();
            let seen = made(observer(name), std::slice::from_ref(value));
            format!("h{name}({})", seen.as_ref().map_or_else(String::new, text))
        }
        other => {
            let Some(record) = other.as_record() else {
                return format!("{other:?}");
            };
            let mut name = record.desc().name.to_string();
            if record.desc().kind == RecordKind::Enum {
                name.push('#');
                name.push_str(record.variant_desc().map_or("", |v| &v.name));
            }
            let mut fields: Vec<String> = record.fields().iter().map(text).collect();
            if record.desc().kind == RecordKind::Struct {
                for (field, name) in fields.iter_mut().zip(&record.desc().layout.fields) {
                    *field = format!("{}={field}", &**name);
                }
            }
            format!("r{name}({})", fields.join(","))
        }
    }
}
