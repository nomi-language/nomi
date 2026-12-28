//! Holds the checker to Go's over std.
//!
//! `TestCheckExport` (vmhost) writes what the Go checker decides for each
//! module. This test reads the directory `NOMI_CHECK_CASES` names and
//! requires the same rows. Without the variable it checks nothing and says
//! so.

mod rows;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nomi_check::program::Program;
use nomi_check::scope;
use nomi_check::source::Sources;

use rows::Writer;

fn std_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std")
}

/// Adds every module under `dir`, in the order of their names.
fn add_modules(sources: &mut Sources, dir: &Path, module: &str) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let mut paths: Vec<PathBuf> = entries.map(|x| x.expect("an entry").path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().and_then(|x| x.to_str()).expect("a name");
        let module = format!("{module}/{name}");
        if path.is_dir() {
            if name != "_fixtures" {
                add_modules(sources, &path, &module);
            }
        } else if path.extension().is_some_and(|x| x == "nomi") {
            let text = fs::read_to_string(&path).expect("a module's text");
            let added = sources.add(&module, &text);
            assert!(added.is_ok(), "{module} does not parse");
        }
    }
}

fn check() -> (Sources, Program) {
    let mut sources = Sources::default();
    add_modules(&mut sources, &std_dir(), "std");
    let started = Instant::now();
    let mut program = Program::default();
    scope::run(&sources, &mut program);
    println!(
        "{} modules checked in {:?}",
        sources.ids().count(),
        started.elapsed()
    );
    (sources, program)
}

/// The rows of one export file.
fn expected(path: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let rows = text.lines().filter(|x| x.starts_with("{\"row\":\"name\""));
    rows.map(without_type).collect()
}

fn without_type(row: &str) -> String {
    match row.find(",\"type\":") {
        Some(at) => format!("{}}}", &row[..at]),
        None => row.to_string(),
    }
}

/// The rows only one side has.
fn differences(expected: &BTreeSet<String>, got: &BTreeSet<String>, out: &mut Vec<String>) {
    out.extend(expected.difference(got).map(|x| format!("Go    {x}")));
    out.extend(got.difference(expected).map(|x| format!("Rust  {x}")));
}

#[test]
fn std_agrees_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let (sources, program) = check();
    let writer = Writer::new(&sources, &program);
    let mut wrong = Vec::new();
    for x in &program.diagnostics {
        let at = writer.position(x.file, x.pos);
        wrong.push(format!("Rust  {at}: {}", x.problem.message(&program)));
    }
    let mut total = 0;
    for file in sources.ids() {
        let dir = sources[file].module.replace('/', "__");
        let want = expected(&cases.join("std").join(dir).join("declarations.jsonl"));
        total += want.len();
        let got: BTreeSet<String> = writer.names(file).into_iter().collect();
        differences(&want, &got, &mut wrong);
    }
    let want = expected(&cases.join("prelude.jsonl"));
    let got: BTreeSet<String> = writer.prelude().into_iter().collect();
    println!("{total} module names, {} prelude names", want.len());
    differences(&want, &got, &mut wrong);
    let shown: Vec<&str> = wrong.iter().take(60).map(String::as_str).collect();
    assert!(
        wrong.is_empty(),
        "{} rows differ:\n{}",
        wrong.len(),
        shown.join("\n")
    );
}

/// The language's own declarations are where the checker looks for them.
#[test]
fn std_has_every_known_declaration() {
    let (_, program) = check();
    let missing: Vec<&str> = nomi_check::known::ITEMS
        .iter()
        .filter(|(item, _, _)| program.known.get(*item).is_none())
        .map(|(_, _, name)| *name)
        .collect();
    assert!(missing.is_empty(), "std does not declare {missing:?}");
}
