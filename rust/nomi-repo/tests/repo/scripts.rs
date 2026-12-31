//! The scripts. The names of crates in them are held with those of the guides
//! ([`crate::names`]).

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::files::{none, root, tracked};

/// A workflow and the Makefile run a script by its path, which one without the
/// bit refuses: "Permission denied".
#[test]
fn a_script_can_be_run() {
    let files = tracked(&["scripts/*.sh"]);
    assert!(!files.is_empty(), "git lists no script");
    let is_set = |x: &String| {
        let of = fs::metadata(root().join(x)).unwrap();
        of.permissions().mode() & 0o100 != 0
    };
    let mut problems: Vec<String> = files.iter().filter(|x| !is_set(x)).cloned().collect();
    println!("{} scripts", files.len());
    problems.iter_mut().for_each(|x| *x += " is not executable");
    none(&problems);
}

/// `scripts/release-tags.sh`, which checks the packages below the `lib` beside
/// it.
struct Tags(PathBuf);

impl Tags {
    /// A copy of the script in a repository with these files.
    fn over(name: &str, files: &[(&str, &str)]) -> Tags {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        let own = "scripts/release-tags.sh";
        let script = fs::read_to_string(root().join(own)).unwrap();
        for (name, text) in files.iter().chain([&(own, &script[..])]) {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Tags(dir)
    }

    /// The status that it ends with, and what it prints.
    fn run(&self, words: &[&str]) -> (Option<i32>, String, String) {
        let script = self.0.join("scripts/release-tags.sh");
        let ran = Command::new("bash").arg(script).args(words).output();
        let ran = ran.unwrap();
        let [out, err] = [ran.stdout, ran.stderr].map(|x| String::from_utf8(x).unwrap());
        (ran.status.code(), out, err)
    }
}

#[test]
fn a_release_of_this_tree_has_one_tag() {
    assert!(
        !tracked(&["lib/*nomi.toml"]).is_empty(),
        "lib has no package"
    );
    let (status, out, err) = Tags(root()).run(&["v0.0.1"]);
    assert_eq!((status, &out[..]), (Some(0), "v0.0.1\n"), "{err}");
}

#[test]
fn a_package_with_no_name_or_with_a_version_of_this_repository_has_no_tag() {
    let good = "[package]\nname = \"good\"\n\n[dependencies]\nother = { dir = \"../other\" }\n";
    let pinned = "[package]\nname = \"pinned\"\n\n[dependencies]\ngood = { repo = \
                  \"github.com/nomi-language/nomi\", subdir = \"lib/good\", version = \"v0.0.1\" }\n";
    let tags = Tags::over(
        "release-tags",
        &[
            ("lib/good/nomi.toml", good),
            (
                "lib/nameless/nomi.toml",
                "[package]\nentry_points = [\"main\"]\n",
            ),
            ("lib/pinned/nomi.toml", pinned),
        ],
    );
    let (status, out, err) = tags.run(&["v0.0.1"]);
    assert_eq!((status, &out[..]), (Some(1), ""), "{err}");
    for said in [
        "lib/nameless/nomi.toml: [package] gives no name",
        "lib/pinned/nomi.toml:5: good names github.com/nomi-language/nomi by version; \
         a library names another by dir alone",
        "2 problems above",
    ] {
        assert!(err.contains(said), "{said:?} is not in:\n{err}");
    }
    assert!(!err.contains("lib/good/"), "{err}");
}

/// The site's header shows the version that `tour/release.txt` has.
#[test]
fn a_release_that_the_site_does_not_show_has_no_tag() {
    let tags = Tags::over(
        "release-shown",
        &[
            ("lib/good/nomi.toml", "[package]\nname = \"good\"\n"),
            ("tour/release.txt", "v0.0.5\n"),
        ],
    );
    let (status, out, err) = tags.run(&["--create", "v0.0.6"]);
    assert_eq!(status, Some(1), "{out}{err}");
    let said = "tour/release.txt holds \"v0.0.5\"";
    assert!(err.contains(said) || out.contains(said), "{out}{err}");
}
