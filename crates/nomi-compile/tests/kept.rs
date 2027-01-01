//! What `check` and `test` do not check again. What they print is held by
//! `nomi-cli`'s test of commands, whose lines repeat some. This counts the
//! programs that were checked.
//!
//! It is one test, since the caches are of the process's environment and the
//! count is of the process.

use std::path::{Path, PathBuf};

use nomi_compile::command::{check::check, programs_checked, test::test, Ended};
use nomi_project::files::{real, slashed};

const FILES: &[(&str, &str)] = &[
    (
        "nomi.toml",
        "[package]\nname = \"kept\"\nentry_points = [\"main\"]\n",
    ),
    (
        "main.nomi",
        "import std::io\nimport shapes\n\nfn main()\n    io.print(\"${shapes::square.area(3)}\")\nend\n",
    ),
    (
        "shapes/square.nomi",
        "pub fn area(side: Int) -> Int\n    side * side\nend\n\npub fn edge(side: Int) -> Int\n    side * 4\nend\n",
    ),
    (
        "square_test.nomi",
        "import std::io\nimport shapes::square\n\ntest \"area\"\n    assert square.area(3) == 9\nend\n\ntest \"says\"\n    io.print(\"said\")\n    assert square.area(1) == 1\nend\n",
    ),
    (
        "page_test.nomi",
        "import std::embed.Files\n\nembed site `web`\n\ntest \"has pages\"\n    assert List.length(Files.paths(site)) > 0\nend\n",
    ),
    ("web/index.html", "<p>one</p>\n"),
];

struct Package(PathBuf);

impl Package {
    fn write(&self, path: &str, text: &str) -> std::io::Result<()> {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
        std::fs::write(path, text)
    }

    /// What `command` ends with when it is given `flags` and the package, and
    /// how many programs it checks.
    fn does(&self, command: fn(&[String]) -> Ended, flags: &[&str]) -> (Ended, usize) {
        let mut args: Vec<String> = flags.iter().map(|x| x.to_string()).collect();
        args.push(slashed(&self.0));
        let before = programs_checked();
        let ended = command(&args);
        (ended, programs_checked() - before)
    }
}

#[test]
fn a_program_that_is_the_same_is_not_checked_again() -> std::io::Result<()> {
    let dir = real(&std::env::temp_dir())?;
    let dir = dir.join(format!("nomi-kept-{}", std::process::id()));
    let home = dir.join("home");
    for name in ["HOME", "LocalAppData"] {
        std::env::set_var(name, &home);
    }
    for (name, below) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
        ("NOMI_ARTIFACT_CACHE", "artifacts"),
    ] {
        std::env::set_var(name, home.join(below));
    }
    let package = Package(dir.join("package"));
    for (path, text) in FILES {
        package.write(path, text)?;
    }
    let ok = |checked| (Ok(0), checked);
    let checks = |flags: &[&str]| package.does(check, flags);
    let tests = |flags: &[&str]| package.does(test, flags);

    // The entry point and the two test files are the programs.
    assert_eq!(checks(&[]), ok(3));
    assert_eq!(checks(&[]), ok(0));
    assert_eq!(checks(&["--format", "json"]), ok(0));
    // A record does not say whether there is a hint.
    assert_eq!(checks(&["--hints"]), ok(3));

    // A test has no pass yet, whatever a check found.
    assert_eq!(tests(&[]), ok(2));
    // "says" has an effect, so it runs again.
    assert_eq!(tests(&[]), ok(1));
    assert_eq!(tests(&["--changed"]), ok(0));
    assert_eq!(tests(&["--changed", "--format", "json"]), ok(0));
    assert_eq!(tests(&["--run", "area"]), ok(0));
    assert_eq!(tests(&["--changed", "--timeout", "1m"]), ok(2));
    assert_eq!(tests(&["--all"]), ok(2));

    // A file that two of the programs import. No test reaches the function
    // that is another, so none runs, and the next time none is compiled.
    let square = FILES[2].1;
    package.write("shapes/square.nomi", &square.replace("* 4", "+ side * 3"))?;
    assert_eq!(checks(&[]), ok(2));
    assert_eq!(checks(&[]), ok(0));
    assert_eq!(tests(&["--changed"]), ok(1));
    assert_eq!(tests(&["--changed"]), ok(0));

    // As it was: the check holds, and the passes are of the other program.
    package.write("shapes/square.nomi", square)?;
    assert_eq!(checks(&[]), ok(0));
    assert_eq!(tests(&["--changed", "--run", "area"]), ok(1));

    // The manifest is part of every program of the package.
    package.write("nomi.toml", &FILES[0].1.replace("kept", "again"))?;
    assert_eq!(checks(&[]), ok(3));
    assert_eq!(checks(&[]), ok(0));

    // A new file in the directory that `main` imports, and one that makes the
    // directory another package, which refuses the import.
    package.write("shapes/round.nomi", "pub fn one() -> Int\n    1\nend\n")?;
    assert_eq!(checks(&[]), ok(1));
    assert_eq!(checks(&[]), ok(0));
    package.write("shapes/nomi.toml", "[package]\nname = \"shapes\"\n")?;
    assert_eq!(checks(&[]), (Ok(1), 1));
    // What failed has no record.
    assert_eq!(checks(&[]), (Ok(1), 1));
    std::fs::remove_file(package.0.join("shapes/nomi.toml"))?;
    assert_eq!(checks(&[]), ok(0));

    // A file that is embedded, another in its directory, and none. A check of
    // the program as it is now does not make the passes be of it.
    assert_eq!(tests(&["--changed", "--run", "pages"]), ok(1));
    assert_eq!(tests(&["--changed", "--run", "pages"]), ok(0));
    package.write("web/index.html", "<p>two</p>\n")?;
    assert_eq!(checks(&[]), ok(1));
    assert_eq!(checks(&[]), ok(0));
    assert_eq!(tests(&["--changed", "--run", "pages"]), ok(1));
    assert_eq!(tests(&["--changed", "--run", "pages"]), ok(0));
    package.write("web/more.html", "<p>more</p>\n")?;
    assert_eq!(checks(&[]), ok(1));
    assert_eq!(checks(&[]), ok(0));
    std::fs::remove_dir_all(package.0.join("web"))?;
    // It is warned of on every run.
    assert_eq!(checks(&[]), ok(1));
    assert_eq!(checks(&[]), ok(1));

    std::fs::remove_dir_all(&dir)
}
