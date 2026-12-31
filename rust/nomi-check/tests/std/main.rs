//! Holds the checker to Go's over std.
//!
//! `TestCheckExport` (vmhost) writes what the Go checker decides for each
//! module. This test reads the directory `NOMI_CHECK_CASES` names and
//! requires the same rows. Without the variable it checks nothing and says
//! so.

mod answers;
mod bodies;
mod broken;
mod editor;
mod elaboration;
mod errors;
mod given;
mod hunt;
mod imports;
mod infer;
mod json;
mod programs;
mod rows;
mod tables;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

use nomi_check::program::Program;
use nomi_check::source::{Imports, Lacks, Sources};

use rows::Writer;

/// What each package of a test calls another, for a loader's answers.
struct Table(Vec<Row>);

/// In the files of `package`, `name` is the package `to`. With `is_file` the
/// name alone is a file at the root of that one.
struct Row {
    package: String,
    name: String,
    to: String,
    is_file: bool,
}

impl Imports for Table {
    fn target(&self, package: &str, path: &[&str]) -> Option<(&str, usize)> {
        let mut rows = self.0.iter().filter(|x| x.package == package);
        let row = rows.find(|x| path.first() == Some(&&*x.name))?;
        let is_whole = path.len() == 1 && row.is_file;
        Some((&row.to, usize::from(!is_whole)))
    }

    fn lacks(&self, _: &str, _: &str) -> Lacks {
        Lacks::default()
    }
}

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
            let added = sources.add("std", &module, &text);
            assert!(added.is_ok(), "{module} does not parse");
        }
    }
}

/// What the Go compiler knows of every locale (internal/cldrfull).
fn locale_data() -> &'static nomi_locale::Data {
    static DATA: LazyLock<nomi_locale::Data> = LazyLock::new(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../internal/cldrfull");
        let mut data = nomi_locale::Data::default();
        for name in ["root.cldr", "locales.cldr"] {
            let bundle = fs::read(dir.join(name)).expect("a bundle");
            data.read(&bundle).expect("a bundle Go wrote");
        }
        data
    });
    &DATA
}

/// The standard library's files, parsed once for every test.
static STD: LazyLock<Sources> = LazyLock::new(|| {
    let mut sources = Sources::default();
    add_modules(&mut sources, &std_dir(), "std");
    sources.set_locale_data(locale_data);
    sources
});

/// The files with what a check found of them, which the check of a program
/// goes on from as it does in the command.
fn std_sources() -> Sources {
    static CHECKED: LazyLock<Sources> = LazyLock::new(|| {
        let mut sources = STD.clone();
        assert!(sources.keep_checked(), "std has an error");
        sources
    });
    CHECKED.clone()
}

/// Checks all of the standard library, from nothing.
fn check() -> (Sources, Program) {
    let sources = STD.clone();
    let started = Instant::now();
    let program = nomi_check::check(&sources);
    println!(
        "{} modules checked in {:?}",
        sources.ids().count(),
        started.elapsed()
    );
    (sources, program)
}

/// The kinds of row this stage answers.
const KINDS: &[&str] = &[
    "name",
    "type",
    "function",
    "once",
    "DispatchNames",
    "ImplBlockInterfaceKey",
    "ImplBlockInterfaceKeyExtern",
    "ImplBlockReceiver",
    "ImplBlockReceiverExtern",
    "ImplBlocks",
    "ImplTypeArgSets",
    "Impls",
    "Origin",
    "Package",
    "TypeMethods",
    "TypeOnces",
];

/// What kind of row this is, and which declaration it is about, by names
/// alone: its file and its own.
fn kind_and_key(row: &str) -> (&str, String) {
    let field = |name: &str| {
        let start = row.find(&format!("\"{name}\":\""))? + name.len() + 4;
        let end = row[start..].find('"')?;
        Some(&row[start..start + end])
    };
    let kind = field("row").or(field("table")).unwrap_or_default();
    let home = field("file").or(field("at")).unwrap_or_default();
    let home = if field("table").is_some() {
        home
    } else {
        home.split_once(".nomi").map_or(home, |x| x.0)
    };
    let of = field("of").map_or(String::new(), |x| format!("{x}."));
    let name = field("name").unwrap_or_default();
    (kind, format!("{kind} {home} {of}{name}"))
}

/// The rows of one export file that this stage answers.
fn expected(path: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let rows = text.lines();
    let rows = rows.filter(|x| KINDS.contains(&kind_and_key(x).0));
    rows.map(str::to_string).collect()
}

/// The rows that differ, as text to read and as counts.
#[derive(Default)]
struct Differences {
    agree: BTreeMap<String, (usize, usize)>,
    counts: BTreeMap<String, usize>,
    shown: Vec<String>,
}

impl Differences {
    fn compare(&mut self, expected: &BTreeSet<String>, got: &BTreeSet<String>) {
        let mut missing = BTreeSet::new();
        for row in expected {
            let (kind, key) = kind_and_key(row);
            let agree = self.agree.entry(kind.to_string()).or_default();
            agree.1 += 1;
            if got.contains(row) {
                agree.0 += 1;
                continue;
            }
            self.shown.push(format!("Go    {row}"));
            *self.counts.entry(key.clone()).or_default() += 1;
            missing.insert(key);
        }
        for row in got.difference(expected) {
            let (_, key) = kind_and_key(row);
            self.shown.push(format!("Rust  {row}"));
            if !missing.contains(&key) {
                *self.counts.entry(format!("+ {key}")).or_default() += 1;
            }
        }
    }
}

/// Every row agrees. `NOMI_CHECK_SHOW=<file>` writes the rows of both sides
/// that do not there.
#[test]
fn std_agrees_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let (sources, program) = check();
    let writer = Writer::new(&sources, &program);
    let mut found = Differences::default();
    for x in &program.diagnostics {
        let at = writer.position(x.file, x.pos);
        let message = x.problem.message(&program);
        found.shown.push(format!("Rust  {at}: {message}"));
        *found.counts.entry(format!("+ error {at}")).or_default() += 1;
    }
    for file in sources.ids() {
        let dir = sources[file].module.replace('/', "__");
        let want = expected(&cases.join("std").join(dir).join("declarations.jsonl"));
        let mut got: BTreeSet<String> = writer.names(file).into_iter().collect();
        got.extend(writer.declarations(file));
        got.extend(writer.tables(file));
        found.compare(&want, &got);
    }
    let mut prelude = Differences::default();
    let got = writer.prelude().into_iter().collect();
    prelude.compare(&expected(&cases.join("prelude.jsonl")), &got);
    assert!(prelude.counts.is_empty(), "{:#?}", prelude.shown);
    for (kind, (agree, total)) in &found.agree {
        println!("{kind}: {agree} of {total} agree");
    }
    println!("prelude: {:?}", prelude.agree);
    if let Some(path) = std::env::var_os("NOMI_CHECK_SHOW") {
        fs::write(path, found.shown.join("\n")).expect("the differences are written");
    }
    assert!(found.counts.is_empty(), "{:#?}", found.counts);
}

fn lines(text: &str) -> BTreeSet<&str> {
    text.lines().collect()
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
