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

const PROGRAMS: [(&str, &str, usize); 14] = [
    ("hello", "Hello, world!\n", 300),
    ("iter", "total 55\n", 1_400),
    ("json", "Ada is 36\n", 11_000),
    ("route", "hello\n", 150_000),
    ("interface", "it is EUR\n", 17_000),
    ("unreached", "Hello, world!\n", 300),
    // One currency, or one set of fields, of every locale.
    ("number", "1.234.567\n", 40_000),
    ("sort", "Apfel, Äpfel, Öl, Zorn\n", 420_000),
    ("amount", "1.299,50\u{a0}$\n", 90_000),
    ("date", "5. Januar 2026\n", 620_000),
    // Any currency, and any fields.
    (
        "amounts",
        "2,50 złotego polskiego\nCHF\u{a0}3.00\n1 jen japoński\nCHF\u{a0}3.00\n",
        1_900_000,
    ),
    ("fields", "lun. 5 janv. 2026\njanvier\n", 750_000),
    (
        "phrases",
        "1 book, 5.00 euros, 5 Mon\n2 books, €5.00, January 5, 2026\n",
        780_000,
    ),
    // The compiler has its own data, and the program has none.
    ("compiles", "1\u{a0}234\u{a0}567\n", 1_000),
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

#[test]
fn a_built_program_has_the_locales_that_its_package_lists() {
    let dir = Dir::new("NOMI_ENGINE_BIN", "listed");
    let manifest = "[package]\nname = \"listed\"\nentry_points = [\"main\"]\n\n[i18n]\nsource_locale = \"pl\"\nlocales = [\"pl\", \"de-CH\"]\n";
    dir.write("nomi.toml", manifest);
    // French is not listed, so it is written as the source is.
    let text = "import std::io\n\nfn main()\n    Iter.each([\"de-CH\", \"pl\", \"fr\"], fn tag ->\n        io.print(Int.format(1234567, must Locale.parse(tag)))\n    end)\nend\n";
    dir.write("main.nomi", text);
    let size = built(&dir, "main");
    assert!(size < 20_000, "{size} bytes");
    let prints = "1'234'567\n1\u{a0}234\u{a0}567\n1\u{a0}234\u{a0}567\n";
    assert_eq!(runs(&dir, "main.nomi"), prints);
    assert_eq!(runs(&dir, "main.nomic"), prints);

    let image = std::fs::read(dir.0.join("main.nomic")).unwrap();
    let has = |x: &str| image.windows(x.len()).any(|at| at == x.as_bytes());
    for record in [
        "locale\tpl\n",
        "locale\tde-CH\n",
        "locale\tund\n",
        "source\tpl\n",
    ] {
        assert!(has(record), "no {record:?}");
    }
    // Nor is there another locale's section, or a part that no number reads.
    let others = [
        "locale\tde\n",
        "locale\tfr\n",
        "list\t",
        "cardinal\t",
        "months\t",
    ];
    for record in others {
        assert!(!has(record), "{record:?}");
    }
}
