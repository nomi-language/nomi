//! Holds the formatter to Go's.
//!
//! `TestFormatExport` (internal/format/format_export_test.go) writes the
//! inputs and what the Go formatter answers for each. This test reads the
//! directory NOMI_FORMAT_CASES names and requires the same answers, byte for
//! byte. Without the variable it checks nothing and says so.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nomi_format::format;

/// The deepest input has more frames than a test thread's stack holds in a
/// debug build.
const STACK: usize = 256 << 20;

/// One input: its population, its name and its files' path without the
/// extension.
struct Input {
    population: String,
    name: String,
    base: PathBuf,
}

impl Input {
    fn read(&self, extension: &str) -> Option<Vec<u8>> {
        fs::read(self.base.with_extension(extension)).ok()
    }

    /// What Go answered: the text of the file `ok`, or the error in `err`.
    fn answer(&self, ok: &str, err: &str) -> Option<Result<Vec<u8>, Vec<u8>>> {
        let ok = self.read(ok).map(Ok);
        ok.or_else(|| self.read(err).map(Err))
    }
}

fn inputs(dir: &Path) -> Vec<Input> {
    let index = fs::read_to_string(dir.join("index.txt")).expect("the cases' index.txt");
    let inputs: Vec<Input> = index
        .lines()
        .enumerate()
        .map(|(n, line)| {
            let (population, name) = line.split_once('\t').expect("a population and a name");
            Input {
                population: population.to_string(),
                name: name.to_string(),
                base: dir.join(n.to_string()),
            }
        })
        .collect();
    assert!(!inputs.is_empty(), "index.txt lists no input");
    inputs
}

fn answer(source: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
    format(source).map_err(|e| e.to_string().into_bytes())
}

/// Prints the first line on which two answers differ.
fn show(input: &Input, what: &str, got: &[u8], want: &[u8]) {
    let (got, want) = (String::from_utf8_lossy(got), String::from_utf8_lossy(want));
    let (mut got, mut want) = (got.split('\n'), want.split('\n'));
    let mut number = 0;
    let (g, w) = loop {
        number += 1;
        let pair = (got.next(), want.next());
        if pair.0 != pair.1 || pair.0.is_none() {
            break pair;
        }
    };
    println!(
        "{what}: {} {} ({}), line {number}:",
        input.population,
        input.name,
        input.base.display()
    );
    println!("  Go   {}", w.unwrap_or("(nothing)"));
    println!("  Rust {}", g.unwrap_or("(nothing)"));
}

#[test]
fn formats_agree() {
    let Some(dir) = std::env::var_os("NOMI_FORMAT_CASES") else {
        println!("skipped: NOMI_FORMAT_CASES names no directory of cases");
        return;
    };
    let compare = move || compare(&inputs(Path::new(&dir)));
    let thread = std::thread::Builder::new().stack_size(STACK).spawn(compare);
    let differ = thread.expect("a thread").join().expect("no panic");
    assert_eq!(differ, 0, "inputs differ");
}

/// Compares each input's format, and the format of that, and answers how
/// many inputs differ.
fn compare(inputs: &[Input]) -> usize {
    // How many inputs there are, how many of them do not parse, and how many
    // differ.
    let mut counts: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
    let mut shown = 0;
    for input in inputs {
        let count = counts.entry(&input.population).or_default();
        count[0] += 1;
        let got = answer(&input.read("src").expect("the input's source"));
        let want = input.answer("out", "err").expect("the input's answer");
        count[1] += usize::from(want.is_err());
        let mut pairs = vec![("format", got.clone(), want)];
        if let Ok(once) = got {
            let again = input.answer("again", "againerr");
            pairs.push(("again", answer(&once), again.unwrap_or(Ok(once))));
        }
        let differs = pairs.iter().find(|(_, got, want)| got != want);
        if let Some((what, got, want)) = differs {
            count[2] += 1;
            shown += 1;
            if shown <= 40 {
                let text = |answer: &Result<Vec<u8>, Vec<u8>>| match answer {
                    Ok(text) | Err(text) => text.clone(),
                };
                show(input, what, &text(got), &text(want));
            }
        }
    }
    for (population, [all, errors, differ]) in &counts {
        println!("{population}: {all} inputs, {errors} do not parse, {differ} differ");
    }
    counts.values().map(|count| count[2]).sum()
}

/// Prints how long formatting every tracked file takes, for the same files
/// the Go test times.
#[test]
fn speed() {
    let Some(dir) = std::env::var_os("NOMI_FORMAT_CASES") else {
        return;
    };
    let mut inputs = inputs(Path::new(&dir));
    inputs.retain(|input| input.population == "file");
    let sources: Vec<Vec<u8>> = inputs.iter().filter_map(|i| i.read("src")).collect();
    let start = Instant::now();
    for source in &sources {
        std::hint::black_box(format(source).is_ok());
    }
    let size: usize = sources.iter().map(Vec::len).sum();
    println!(
        "every file ({size} bytes) formatted in {:?}",
        start.elapsed()
    );
}
