//! Holds the explanations to the codes that the checker and the parser give
//! their diagnostics. No list of the codes is there to read, so they are read
//! from the source: each text in the body of a `fn code`, each given to a field
//! `code`, and each constant whose name ends in `CODE`.
//!
//! It holds the codes to those of the Go sources too. The checker's comparison
//! with Go sees a code only when some program has it, so a rule that no program
//! breaks could be missing from this workspace and nothing would say so.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nomi_mcp::explain::explain;

/// The crates whose diagnostics have codes.
const CRATES: [&str; 3] = ["nomi-check", "nomi-effects", "nomi-syntax"];

/// The codes with no explanation. They are of hints, which `nomi check` says
/// only with `--hints` and no tool asks for. Go's server explains none of them.
const HINTS: [&str; 3] = [
    "plain-counterpart",
    "redundant-ascription",
    "restated-current-value",
];

/// The codes that Go's diagnostics have and none here does, and why. All are
/// the language server's own: `nomi check` has none of them.
const MISSING: [(&str, &str); 5] = [
    (
        "custom-currency-call",
        "Go finds it when its server lowers the open file (vmhost/currencies.go), and nomi-lsp \
         lowers none to check it.",
    ),
    (
        "debug-expression",
        "The warning at each `dbg`, which nomi-lsp does not give yet.",
    ),
    (
        "internal-compiler-error",
        "Go's server says it of a lowering that panics, and nomi-lsp lowers no file to check it.",
    ),
    (
        "not-supported-yet",
        "Go's server says it of a body that its builder declines, and nomi-lsp lowers no file to \
         check it.",
    ),
    (
        "todo-expression",
        "The warning at each `todo`, which nomi-lsp does not give yet.",
    ),
];

/// Where Go builds diagnostics, from the repository's root.
const GO: [&str; 3] = ["cmd", "internal", "vmhost"];

fn own_codes() -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    for name in CRATES {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
        read(&dir.join("src"), &mut codes);
    }
    codes
}

#[test]
fn every_code_is_explained() {
    let codes = own_codes();
    // One of each way that a code is written.
    let ways = [
        "undefined-variable",
        "ampersand",
        "effects-not-determined",
        "effect-not-declared",
    ];
    for code in ways {
        assert!(codes.contains(code), "{code} is not found in {codes:?}");
    }
    let unexplained: Vec<&String> = codes.iter().filter(|x| explain(x).is_err()).collect();
    assert_eq!(unexplained, HINTS, "the codes with no explanation");
    println!("{} codes", codes.len());
}

/// A code that Go has and that is not here is listed with why, and there is no
/// code that Go does not have.
#[test]
fn every_code_of_go_is_here() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut go = BTreeSet::new();
    for name in GO {
        read_go(&root.join(name), &mut go);
    }
    // One of each way that a code is written.
    for code in ["undefined-variable", "ampersand", "plain-counterpart"] {
        assert!(go.contains(code), "{code} is not found in {go:?}");
    }
    let own = own_codes();
    // These crates write a code among other texts, so one is looked for there.
    let mut others = String::new();
    for name in ["nomi-compile", "nomi-lsp"] {
        for path in files(&root.join("rust").join(name).join("src"), "rs") {
            others += &std::fs::read_to_string(path).unwrap();
        }
    }
    let is_here = |x: &&String| own.contains(*x) || others.contains(&format!("\"{x}\""));
    let missing: Vec<&String> = go.iter().filter(|x| !is_here(x)).collect();
    let listed: Vec<&str> = MISSING.iter().map(|x| x.0).collect();
    assert_eq!(missing, listed, "the codes of Go that nothing here has");
    let added: Vec<&String> = own.difference(&go).collect();
    assert!(
        added.is_empty(),
        "the codes that Go does not have: {added:?}"
    );
    println!("{} codes in Go, {} missing", go.len(), missing.len());
}

/// Adds the codes that the Go files below `dir` write.
fn read_go(dir: &Path, codes: &mut BTreeSet<String>) {
    for path in files(dir, "go") {
        if !path.to_string_lossy().ends_with("_test.go") {
            let text = std::fs::read_to_string(&path).unwrap();
            for line in text.lines() {
                codes.extend(go_code(line).map(String::from));
            }
        }
    }
}

/// The code that a line of Go gives a name: `const OldBindingCode = "old-binding"`,
/// `Code: "old-binding"`. A code is in small letters, and what an error of the
/// system has in a field of that name is not.
fn go_code(line: &str) -> Option<&str> {
    let (before, rest) = line.split_once('"')?;
    let (code, _) = rest.split_once('"')?;
    let small = |x: char| x.is_ascii_lowercase() || x == '-';
    if code.is_empty() || !code.chars().all(small) || before.ends_with("== ") {
        return None;
    }
    let given = before.trim_end_matches([' ', ':', '=', '(']);
    let name = given.rsplit(|x: char| !x.is_alphanumeric()).next()?;
    let is_code = name.ends_with("Code") || matches!(name, "code" | "coded");
    let is_shown = given.ends_with("IntegerOrString{Value");
    (is_code || is_shown || name.starts_with("Hint")).then_some(code)
}

/// The files with the extension `kind` below `dir`.
fn files(dir: &Path, kind: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path, kind));
        } else if path.extension().is_some_and(|x| x == kind) {
            out.push(path);
        }
    }
    out
}

/// Adds the codes that the Rust files below `dir` write.
fn read(dir: &Path, codes: &mut BTreeSet<String>) {
    for path in files(dir, "rs") {
        let text = std::fs::read_to_string(&path).unwrap();
        let bodies = text.split("fn code(&self) -> &'static str {").skip(1);
        // The brace that ends the function is the first at its own column.
        let bodies = bodies.map(|x| x.split("\n    }\n").next().unwrap_or(x));
        // A field that one of several codes is given to.
        let chosen = text.split(" code: match ").skip(1);
        let bodies = bodies.chain(chosen.map(|x| x.split("},\n").next().unwrap_or(x)));
        let is_code = |x: &&str| x.contains("_CODE: &str = \"") || x.contains(" code: \"");
        // A text that is compared is not a code.
        let bodies = bodies.flat_map(str::lines).filter(|x| !x.contains("== \""));
        for source in bodies.chain(text.lines().filter(is_code)) {
            let quoted = source.split('"').skip(1).step_by(2);
            codes.extend(quoted.filter(|x| !x.is_empty()).map(String::from));
        }
    }
}
