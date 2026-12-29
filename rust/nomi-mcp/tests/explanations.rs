//! Holds the explanations to the codes that the checker and the parser give
//! their diagnostics. No list of the codes is there to read, so they are read
//! from the source: each text in the body of a `fn code`, and each constant
//! whose name ends in `CODE`.

use std::collections::BTreeSet;
use std::path::Path;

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

#[test]
fn every_code_is_explained() {
    let mut codes = BTreeSet::new();
    for name in CRATES {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
        read(&dir.join("src"), &mut codes);
    }
    // One of each way that a code is written.
    for code in ["undefined-variable", "ampersand", "effects-not-determined"] {
        assert!(codes.contains(code), "{code} is not found in {codes:?}");
    }
    let unexplained: Vec<&String> = codes.iter().filter(|x| explain(x).is_err()).collect();
    assert_eq!(unexplained, HINTS, "the codes with no explanation");
    println!("{} codes", codes.len());
}

fn read(dir: &Path, codes: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read(&path, codes);
        } else if path.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            let bodies = text.split("fn code(&self) -> &'static str {").skip(1);
            // The brace that ends the function is the first at its own column.
            let bodies = bodies.map(|x| x.split("\n    }\n").next().unwrap_or(x));
            let is_code = |x: &&str| x.contains("_CODE: &str = \"") || x.contains(" code: \"");
            // A text that is compared is not a code.
            let bodies = bodies.flat_map(str::lines).filter(|x| !x.contains("== \""));
            for source in bodies.chain(text.lines().filter(is_code)) {
                let quoted = source.split('"').skip(1).step_by(2);
                codes.extend(quoted.filter(|x| !x.is_empty()).map(String::from));
            }
        }
    }
}
