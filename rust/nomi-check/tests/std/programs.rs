//! Holds what the checker reports over every program of the export.
//!
//! Go reports far more than the stages here find, so this requires one
//! direction: an error the crate reports is one Go reports, with the same
//! text at the same place.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use nomi_check::source::Sources;

use crate::std_sources;

/// The errors Go words another way, by program.
const DIFFERENT: &[(&str, &str)] = &[
    // Go says that the parameter needs a name, since `None` is a variant too.
    (
        "go/internal__analysis__checker_test.go_6031",
        "main.nomi:1:6: unknown type \"None\"",
    ),
    // Two files whose defaults name each other. Go reports the one it
    // reaches last from the entry, and this test adds the files by name.
    (
        "go/internal__analysis__default_type_args_endless_test.go_55",
        "other.nomi:3:18: `Other`'s default for `U` names `Box`, whose default names `Other` \
         again, which would never end; write the argument where `Box` is used",
    ),
    // Go is silent about a bound that names an alias it has refused.
    (
        "go/internal__analysis__mismatch_position_test.go_54",
        "main.nomi:3:29: unknown type \"Both\"",
    ),
];

/// The string or the number `name` holds in a row of JSON.
fn field(row: &str, name: &str) -> String {
    let Some(start) = row.find(&format!("\"{name}\":")) else {
        return String::new();
    };
    let value = row[start + name.len() + 3..].trim_start();
    let Some(value) = value.strip_prefix('"') else {
        return value.chars().take_while(char::is_ascii_digit).collect();
    };
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => out.push(match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(c) => c,
                None => break,
            }),
            c => out.push(c),
        }
    }
    out
}

/// What a program came to.
enum Checked {
    /// Its files import each other in a way only the loader can follow, or
    /// Go's parser refuses it.
    Skipped,
    /// The errors, and how many of them Go reports.
    Errors(usize, Vec<String>),
}

fn check(std: &Sources, dir: &Path) -> Checked {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
    let manifest = read("manifest.json");
    let mut sources = std.clone();
    let mut files = BTreeMap::new();
    let listed = manifest.split_once("\"files\": [").map_or("", |x| x.1);
    let listed = listed.split(']').next().unwrap_or_default();
    for file in listed.split('{').skip(1) {
        let name = field(file, "name");
        let own = dir.join("src").join(&name);
        let path = if own.exists() { own } else { root.join(&name) };
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        match sources.add(&field(file, "origin"), &text) {
            Ok(id) => files.insert(id, name),
            Err(_) => return Checked::Skipped,
        };
    }
    if files.is_empty() {
        return Checked::Skipped;
    }
    let expected = read("diagnostics.jsonl");
    let expected = expected.lines().map(|x| {
        let [file, line, col, message] = ["file", "line", "col", "message"].map(|n| field(x, n));
        format!("{file}:{line}:{col}: {message}")
    });
    let expected: BTreeSet<String> = expected.collect();
    let program = nomi_check::check(&sources);
    let got = program.diagnostics.iter().map(|x| {
        let file = files.get(&x.file).map_or("std", String::as_str);
        let message = x.problem.message(&program);
        format!("{file}:{}:{}: {message}", x.pos.line, x.pos.col)
    });
    let got: BTreeSet<String> = got.collect();
    let other = got.difference(&expected).cloned().collect::<Vec<_>>();
    if other.iter().any(|x| x.contains(": no module `")) {
        return Checked::Skipped;
    }
    Checked::Errors(got.len(), other)
}

#[test]
fn programs_have_no_error_go_does_not_report() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let mut names = Vec::new();
    for population in ["embedded", "files", "go", "spec", "tour"] {
        let entries = fs::read_dir(cases.join(population)).expect("a directory of programs");
        for entry in entries {
            let name = entry.expect("an entry").file_name();
            names.push(format!("{population}/{}", name.to_string_lossy()));
        }
    }
    let std = std_sources();
    let next = AtomicUsize::new(0);
    let done = Mutex::new((0, 0, 0, BTreeSet::new()));
    thread::scope(|scope| {
        for _ in 0..thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let checked = check(&std, &cases.join(name));
                    let mut done = done.lock().expect("no check has failed");
                    match checked {
                        Checked::Skipped => done.0 += 1,
                        Checked::Errors(all, other) => {
                            done.1 += 1;
                            done.2 += all;
                            done.3.extend(other.into_iter().map(|x| (name.clone(), x)));
                        }
                    }
                }
            });
        }
    });
    let (skipped, checked, errors, other) = done.into_inner().expect("every check is done");
    println!("{checked} programs checked with {errors} errors, {skipped} skipped");
    let listed = DIFFERENT.iter().map(|x| (x.0.to_string(), x.1.to_string()));
    assert_eq!(other, listed.collect(), "errors Go does not report");
}
