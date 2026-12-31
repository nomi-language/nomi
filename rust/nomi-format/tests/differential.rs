//! Holds the formatter to Go's.
//!
//! `TestFormatExport` (internal/format/format_export_test.go) writes the
//! inputs and what the Go formatter answers for each. `cases` holds a sample
//! of them, with a digest of the answer for the blocks of the repository's
//! pages (`sources` of nomi-syntax). This test requires the same answers, byte
//! for byte, or those of the directory that NOMI_FORMAT_CASES names. A file
//! that is formatted already has no case: it is to stay as it is.

use std::collections::BTreeMap;
use std::process::Command;
use std::time::Instant;

use nomi_format::format;

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[path = "../../nomi-syntax/tests/sources/mod.rs"]
mod sources;
use sources::{Answer, Input};

/// The answers of an input: its text formatted in `out`, or in `err` the error
/// of one that does not parse, or neither for a text that stays as it is.
/// Formatting `out` gives the same, or what `again` or `againerr` holds.
const ANSWERS: [&str; 4] = ["out", "err", "again", "againerr"];

/// The tracked files whose layout a test depends on (`unformattedAllowed` of
/// internal/format/tracked_files_test.go says how).
const UNFORMATTED: [&str; 5] = [
    "rust/nomi-cli/tests/fixtures/lowering/dbg_shapes.nomi",
    "rust/nomi-cli/tests/fixtures/lowering/normalize.nomi",
    "tree-sitter-nomi/test/highlight/predicate_names.nomi",
    "tree-sitter-nomi/test/highlight/bodies.nomi",
    "tree-sitter-nomi/test/highlight/question.nomi",
];

fn formatted(source: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
    format(source).map_err(|e| e.to_string().into_bytes())
}

const EXPORT: &str = "NOMI_FORMAT_CASES";

/// The answers of a text, as [`ANSWERS`] says. A second format that changes
/// nothing is not written.
fn answers(source: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut answers = BTreeMap::new();
    let mut add = |names: [&str; 2], source: &[u8]| {
        let given = formatted(source);
        let name = names[usize::from(given.is_err())];
        let (Ok(text) | Err(text)) = &given;
        if text != source || given.is_err() {
            answers.insert(name.to_string(), text.clone());
        }
        given
    };
    if let Ok(once) = add(["out", "err"], source) {
        let _ = add(["again", "againerr"], &once);
    }
    answers
}

/// Requires each input's format, and the format of that, to be Go's.
#[test]
fn formats_agree() {
    if sources::write(EXPORT, &ANSWERS, answers) {
        return;
    }
    let inputs = sources::inputs(EXPORT, &ANSWERS);
    // How many inputs there are, how many of them do not parse, and how many
    // differ.
    let mut counts: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
    let mut shown = 0;
    for input in &inputs {
        let count = counts.entry(&input.population).or_default();
        count[0] += 1;
        let once = formatted(&input.source);
        count[1] += usize::from(once.is_err());
        let mut wrong = differs(input, ["out", "err"], &input.source, &once);
        if let (None, Ok(once)) = (&wrong, &once) {
            wrong = differs(input, ["again", "againerr"], once, &formatted(once));
        }
        if let Some((what, want, got)) = wrong {
            count[2] += 1;
            shown += 1;
            if shown <= 40 {
                want.show(input, what, &got);
            }
        }
    }
    for (population, [all, errors, differ]) in &counts {
        println!("{population}: {all} inputs, {errors} do not parse, {differ} differ");
    }
    let differ: usize = counts.values().map(|count| count[2]).sum();
    assert_eq!(differ, 0, "inputs differ");
}

/// What formatting `source` is to give, by the name of its answer, and what it
/// gave, when they differ. `names` are those of the text and of the error.
fn differs(
    input: &Input,
    names: [&'static str; 2],
    source: &[u8],
    got: &Result<Vec<u8>, Vec<u8>>,
) -> Option<(&'static str, Answer, Vec<u8>)> {
    let written = names
        .iter()
        .find_map(|name| Some((*name, input.answers.get(*name)?)));
    let (what, want) = match written {
        Some((what, Answer::Text(text))) => (what, Answer::Text(text.clone())),
        Some((what, Answer::Digest(digest))) => (what, Answer::Digest(*digest)),
        None => (names[0], Answer::Text(source.to_vec())),
    };
    let (Ok(text) | Err(text)) = got;
    let is_wanted = what == names[usize::from(got.is_err())] && want.is(text);
    (!is_wanted).then(|| (what, want, text.clone()))
}

/// Requires every tracked file but [`UNFORMATTED`] to stay as it is, and
/// prints how long that takes.
#[test]
fn a_tracked_file_is_formatted() {
    let mut git = Command::new("git");
    git.arg("-C").arg(sources::root());
    let list = git.args(["ls-files", "-z", "*.nomi"]).output();
    let list = list.expect("git lists the tracked files").stdout;
    let list = String::from_utf8(list).expect("names in UTF-8");
    let names = list.split_terminator('\0');
    let names = names.filter(|name| !UNFORMATTED.contains(name));
    // A file that is tracked and deleted is not there to read.
    let files: Vec<(&str, Vec<u8>)> = names
        .filter_map(|name| Some((name, std::fs::read(sources::root().join(name)).ok()?)))
        .collect();
    assert!(!files.is_empty(), "git lists no file");
    let start = Instant::now();
    let changed = files
        .iter()
        .filter(|(_, text)| formatted(text).as_ref() != Ok(text));
    let changed: Vec<&str> = changed.map(|(name, _)| *name).collect();
    println!("{} files formatted in {:?}", files.len(), start.elapsed());
    assert!(changed.is_empty(), "not formatted: {}", changed.join(", "));
}
