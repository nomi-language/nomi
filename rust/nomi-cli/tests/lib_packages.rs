//! The packages below `lib`, run by `nomi-rs` as someone who works on one runs
//! them. Every test of theirs passes, and the lists of effects in each
//! `nomi.toml` are what its functions and its tests have.
//!
//! A package that needs what this machine does not have, as a server, is not run,
//! and its test says so.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use nomi_project::files::{real, slashed};

/// What a package's tests start, by the programs that it takes.
const POSTGRES: &[&str] = &["initdb", "postgres"];
const MINIO: &[&str] = &["minio"];

/// Declares a test for each package with tests: its name, the package's
/// directory below `lib`, and the programs that its tests start.
macro_rules! packages {
    ($($test:ident $dir:literal $starts:expr;)*) => {
        const PACKAGES: &[&str] = &[$($dir),*];

        $(#[test]
        fn $test() {
            passes($dir, $starts);
        })*
    };
}

packages! {
    image "image" &[];
    jobs_notify "jobs/examples/notify" POSTGRES;
    jobs_sqlite_worker "jobs/examples/sqlite_worker" &[];
    markdown "markdown" &[];
    migrate "sql/migrate" POSTGRES;
    postgres "sql/postgres" POSTGRES;
    shop "sql/examples/shop" &[];
    sqlite "sql/sqlite" &[];
    sqlkit "sql/sqlkit" &[];
    storage_minio "storage/minio" MINIO;
    storage_s3 "storage/s3" &[];
}

/// The packages whose tests open a database on the disk, which a part of its file
/// is locked for. `fs.lock` does that on Unix alone.
const LOCKS_PARTS: &[&str] = &["jobs/examples/sqlite_worker", "sql/sqlite", "sql/sqlkit"];

fn lib() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lib");
    real(&root).unwrap()
}

/// What `nomi-rs` prints with `words` in `dir`, which it is to end well.
fn nomi(dir: &Path, words: &[&str]) -> String {
    // One run leaves the machine code of a WebAssembly module, as sqlite's
    // engine is, for the others.
    static SCRATCH: OnceLock<PathBuf> = OnceLock::new();
    let scratch = SCRATCH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lib-packages");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    });
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
        run.env(name, scratch.join("home"));
    }
    run.env("NOMI_ARTIFACT_CACHE", scratch.join("artifacts"));
    run.env("NOMI_PACKAGE_CACHE", scratch.join("packages"));
    run.env("NOMI_COLOR", "never").env_remove("NOMI_ENV");
    // A test of sqlite's reads the machine's zone, which is to have a summer
    // time.
    run.env("TZ", "America/New_York");
    let ran = run.args(words).current_dir(dir).output().unwrap();
    let said = String::from_utf8_lossy(&[ran.stdout, ran.stderr].concat()).into_owned();
    let dir = dir.display();
    assert!(ran.status.success(), "nomi-rs {words:?} in {dir}:\n{said}");
    said
}

fn is_on_path(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|x| x.join(program).is_file())
}

/// Runs the tests of the package in `dir`, from the repository as its
/// checkout runs them.
fn passes(dir: &str, starts: &[&str]) {
    if let Some(program) = starts.iter().find(|x| !is_on_path(x)) {
        println!("{dir}: not run: {program} is not on PATH");
        return;
    }
    if cfg!(windows) && LOCKS_PARTS.contains(&dir) {
        println!("{dir}: not run: nothing locks a part of a file on Windows");
        return;
    }
    // The first test that asks for a server starts it, which takes a few
    // seconds of that test's time, and more beside other suites.
    let place = format!("lib/{dir}");
    let words = ["test", "--timeout", "60s", &place];
    tested(dir, &nomi(lib().parent().unwrap(), &words));
}

/// Requires that a report has cases, and that all of them passed.
fn tested(dir: &str, report: &str) {
    let mut lines = report.lines().rev();
    let summary = lines.find_map(|x| x.strip_prefix("test result: "));
    let summary = summary.unwrap_or_else(|| panic!("{dir}: no summary:\n{report}"));
    let count = |what: &str| {
        let words: Vec<&str> = summary.split([' ', ',']).collect();
        let at = words.iter().position(|x| *x == what)?;
        words[at - 1].parse::<usize>().ok()
    };
    println!("{dir}: {summary}");
    let of = ["passed", "failed", "blocked"].map(|x| count(x).unwrap_or(0));
    assert!(of[0] > 0 && of[1..] == [0, 0], "{dir}: {report}");
}

/// The directory below `lib` of each package, and whether it has a test file.
fn found(dir: &Path, out: &mut Vec<(String, bool)>) {
    let all = fs::read_dir(dir).unwrap().map(|x| x.unwrap().path());
    let (dirs, files): (Vec<_>, Vec<_>) = all.partition(|x| x.is_dir());
    let name = |x: &PathBuf| x.file_name().unwrap().to_string_lossy().into_owned();
    if files.iter().any(|x| name(x) == "nomi.toml") {
        let is_tested = files.iter().any(|x| name(x).ends_with("_test.nomi"));
        out.push((slashed(dir.strip_prefix(lib()).unwrap()), is_tested));
    }
    for dir in dirs.iter().filter(|x| name(x) != "testdata") {
        found(dir, out);
    }
}

#[test]
fn each_package_with_tests_is_run() {
    let mut all = Vec::new();
    found(&lib(), &mut all);
    let tested = all.iter().filter(|x| x.1).map(|x| &x.0[..]);
    let tested: BTreeSet<&str> = tested.collect();
    assert_eq!(tested, PACKAGES.iter().copied().collect());
}

#[test]
fn the_lists_of_effects_are_what_the_packages_have() {
    let mut all = Vec::new();
    found(&lib(), &mut all);
    assert!(!all.is_empty(), "lib has no package");
    for (dir, _) in &all {
        nomi(&lib(), &["effects", "--check", dir]);
    }
    println!("{} packages", all.len());
}

/// The shop has code that `sqlkit` writes from its SQL, and tests that read the
/// SQL from wherever they run.
#[test]
fn the_shop_is_generated_and_runs_in_its_own_directory() {
    let shop = lib().join("sql/examples/shop");
    nomi(&shop, &["tool", "sqlkit", "generate", "--check"]);
    tested("shop", &nomi(&shop, &["test", "."]));
}
