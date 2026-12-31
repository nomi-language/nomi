//! What `nomi build` puts in an image: what the program's `main` reaches, and
//! nothing else of the program or of std.
//!
//! Each file of `programs` is built and run. It must print what `nomi run`
//! prints of its source, and its compiled program has at most as many bytes as
//! [`PROGRAMS`] says, which is a little more than it has.

use std::process::Stdio;

#[allow(dead_code)]
#[path = "../support/mod.rs"]
mod support;
use support::Dir;

const PROGRAMS: [(&str, &str, usize); 6] = [
    ("hello", "Hello, world!\n", 300),
    ("iter", "total 55\n", 1_400),
    ("json", "Ada is 36\n", 11_000),
    ("route", "hello\n", 170_000),
    ("interface", "it is EUR\n", 3_300_000),
    ("unreached", "Hello, world!\n", 300),
];

/// What `nomi run` of `file` prints, which ends well.
fn runs(dir: &Dir, file: &str) -> String {
    let mut run = dir.nomi("".as_ref(), &["run", file]);
    let out = run.stdin(Stdio::null()).output().unwrap();
    let failed = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{file}: {failed}");
    String::from_utf8(out.stdout).unwrap()
}

/// Builds the program `name`, and answers its size.
fn built(dir: &Dir, name: &str) -> usize {
    let build = ["build", "--no-vm", &format!("{name}.nomi")];
    assert_eq!(dir.does("".as_ref(), &build), (0, String::new()), "{name}");
    let made = std::fs::metadata(dir.0.join(format!("{name}.nomic"))).unwrap();
    made.len() as usize
}

fn source(name: &str) -> String {
    let path = format!(
        "{}/tests/images/programs/{name}.nomi",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_built_program_holds_what_it_reaches() {
    let dir = Dir::new("NOMI_ENGINE_BIN", "images");
    for (name, prints, most) in PROGRAMS {
        dir.write(&format!("{name}.nomi"), &source(name));
        let size = built(&dir, name);
        println!("{name}: {size} bytes");
        assert!(size <= most, "{name} has {size} bytes, over {most}");
        assert_eq!(runs(&dir, &format!("{name}.nomi")), prints);
        assert_eq!(runs(&dir, &format!("{name}.nomic")), prints);
    }
}
