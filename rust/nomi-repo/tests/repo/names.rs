//! The guides for contributors name things that there are. One that names a
//! test, a file or a variable that is gone sends its reader to nothing.

use std::collections::BTreeSet;

use crate::files::{firsts, git, none, read, regex, root, tracked};

pub const GUIDES: [&str; 7] = [
    "AGENTS.md",
    "docs/contributing/architecture.md",
    "docs/contributing/harnesses.md",
    "docs/contributing/tour.md",
    "docs/contributing/grammar.md",
    "docs/contributing/stdlib.md",
    "CONTRIBUTING.md",
];

/// A test or a fuzz target of Go's, or the start of the names of several, as
/// `-run` takes one.
const GO_TEST: &str = r"\b((?:Test|Fuzz)[A-Z_][A-Za-z0-9_]*)";

/// A test of Rust's. Its name is a sentence, so a name in code of three words
/// or more is one.
const TEST: &str = "`([a-z0-9]+(?:_[a-z0-9]+){2,})`";

/// A path below a directory at the root.
const PATH: &str = r#"(?:^|[\s(`'"])\.?/?((?:internal|cmd|vmhost|vmrunner|hostadapt|std|rt|lib|rust|scripts|editors|tour|docs|testdata|tests|tree-sitter-nomi|benchmarks)/[A-Za-z0-9_./<>*-]*)"#;

const VARIABLE: &str = r"\b(NOMI_[A-Z0-9_]*[A-Z0-9])";

/// Each name that a guide has by `pattern` and that `is_there` does not know,
/// and how many it has.
fn unknown(pattern: &str, what: &str, is_there: &dyn Fn(&str) -> bool) -> (Vec<String>, usize) {
    let mut problems = Vec::new();
    let mut count = 0;
    for guide in GUIDES {
        let text = read(guide);
        let names = firsts(pattern, &text);
        count += names.len();
        let names: BTreeSet<&str> = names.into_iter().collect();
        let gone = names.into_iter().filter(|x| !is_there(x));
        problems.extend(gone.map(|x| format!("{guide} names {what} {x}, which is not there")));
    }
    println!("{count} names of {what}");
    (problems, count)
}

/// What `pattern` finds in the tracked files that `of` matches.
fn declared(of: &[&str], pattern: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for name in tracked(of) {
        let text = read(&name);
        out.extend(firsts(pattern, &text).into_iter().map(str::to_string));
    }
    out
}

#[test]
fn the_guides_name_tests_that_there_are() {
    let go = declared(&["*_test.go"], r"(?m)^func ((?:Test|Fuzz)\w+)\(");
    let starts = |x: &str| {
        go.range(x.to_string()..)
            .next()
            .is_some_and(|y| y.starts_with(x))
    };
    let (mut problems, _) = unknown(GO_TEST, "the test", &starts);

    let own = declared(&["rust/*.rs"], r"(?m)^\s*fn (\w+)\(");
    assert!(
        own.len() > 1000,
        "the Rust sources have {} functions",
        own.len()
    );
    let (more, count) = unknown(TEST, "the test", &|x| own.contains(x));
    problems.extend(more);
    assert!(count > 10, "the guides name {count} tests of Rust's");
    none(&problems);
}

/// A path can be one that git ignores, which a build writes, a directory that
/// several packages have, as `testdata/fuzz`, or a module of std without its
/// `.nomi`.
#[test]
fn the_guides_name_paths_that_there_are() {
    let all = tracked(&[]);
    let is_there = |path: &str| {
        let path = path.trim_end_matches(['.', ',', ';', ':']);
        if path.contains(['<', '>', '*']) || path.contains("...") {
            return true;
        }
        let is_ignored = |x: &str| {
            let check = git(&["check-ignore", "-q", "--no-index", x]).status();
            check.unwrap().success()
        };
        let below = format!("/{}/", path.trim_end_matches('/'));
        root().join(path).exists()
            || root().join(format!("{path}.nomi")).exists()
            || is_ignored(path)
            || is_ignored(&format!("{path}/"))
            || all.iter().any(|x| x.contains(&below))
    };
    let (problems, count) = unknown(PATH, "the path", &is_there);
    assert!(count > 200, "the guides name {count} paths");
    none(&problems);
}

/// A variable is there when code reads it or sets it.
#[test]
fn the_guides_name_variables_that_there_are() {
    let code = ["*.go", "*.rs", "*.sh", "*.mjs", "*.js", "*.yml", "Makefile"];
    let all = declared(&code, VARIABLE);
    let (problems, count) = unknown(VARIABLE, "the variable", &|x| all.contains(x));
    assert!(count > 50, "the guides name {count} variables");
    none(&problems);
}

/// `cargo -p nomi-vm --test records`, in a guide, in a script and in what a
/// change is checked with.
#[test]
fn a_command_names_a_crate_and_a_test_of_it() {
    let own = tracked(&["scripts", "Makefile", ".github/workflows"]);
    let own = own.iter().map(String::as_str);
    let pattern = regex(r"-p\s+(nomi-[a-z]+)(?:\s+--(test|bin)\s+([a-z][a-z0-9_-]*))?");
    let mut problems = Vec::new();
    let mut count = 0;
    for name in GUIDES.into_iter().chain(own) {
        for command in pattern.capture_groups_all(&read(name)) {
            let crate_name = command[0].unwrap_or_default();
            let dir = root().join("rust").join(crate_name);
            let is_there = dir.join("Cargo.toml").is_file()
                && match (command[1], command[2]) {
                    (Some("test"), Some(test)) => {
                        let tests = dir.join("tests");
                        tests.join(format!("{test}.rs")).is_file()
                            || tests.join(test).join("main.rs").is_file()
                    }
                    (Some(_), Some(bin)) => {
                        let manifest = std::fs::read_to_string(dir.join("Cargo.toml"));
                        let is_named = format!("name = \"{bin}\"");
                        manifest.unwrap().contains(&is_named)
                            || dir.join(format!("src/bin/{bin}.rs")).is_file()
                    }
                    _ => true,
                };
            count += 1;
            if !is_there {
                let target = command[2].unwrap_or_default();
                problems.push(format!(
                    "{name}: a command names {crate_name} {target}, which is not there"
                ));
            }
        }
    }
    println!("{count} commands");
    assert!(count > 20, "{count} commands name a crate");
    none(&problems);
}
