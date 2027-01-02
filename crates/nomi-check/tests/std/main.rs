//! The checker over std, and over programs too small to need a record: what
//! an import names, what unification answers, what answers for an interface,
//! and what each error says.

mod advice;
mod answers;
mod broken;
mod errors;
mod hunt;
mod imports;
mod infer;
mod literals;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

use nomi_check::program::Program;
use nomi_check::source::{Imports, Lacks, Sources};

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

/// Every locale's data, which the compiler carries.
fn locale_data() -> &'static nomi_locale::Data {
    static DATA: LazyLock<nomi_locale::Data> = LazyLock::new(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nomi-locale/data");
        let mut data = nomi_locale::Data::default();
        for name in ["root.cldr", "locales.cldr"] {
            let bundle = fs::read(dir.join(name)).expect("a bundle");
            data.read(&bundle).expect("a bundle");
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
