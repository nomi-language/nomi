//! Holds the lexer to Go's.
//!
//! `TestSyntaxExport` (internal/parser/syntax_export_test.go) writes the
//! inputs and what the Go front end answers for each. This test reads the
//! directory NOMI_SYNTAX_CASES names and requires the same answers. Without
//! the variable it checks nothing and says so.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use nomi_syntax::lexer::lex;
use nomi_syntax::token::Token;

/// One input: its population, its name and its files' path without the
/// extension.
struct Input {
    population: String,
    name: String,
    base: PathBuf,
}

impl Input {
    fn read(&self, extension: &str) -> Vec<u8> {
        let path = self.base.with_extension(extension);
        fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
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

fn cases() -> Option<Vec<Input>> {
    match std::env::var_os("NOMI_SYNTAX_CASES") {
        Some(dir) => Some(inputs(Path::new(&dir))),
        None => {
            println!("skipped: NOMI_SYNTAX_CASES names no directory of cases");
            None
        }
    }
}

/// Requires `answer` to give each input's file `extension`, and prints the
/// first differing line of the first ten inputs that differ. A byte that is
/// not UTF-8, which Go keeps in a comment, counts as the U+FFFD it is here.
fn compare(what: &str, inputs: &[Input], extension: &str, answer: impl Fn(&[u8]) -> String) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut differ = 0;
    for input in inputs {
        *counts.entry(&input.population).or_default() += 1;
        let got = answer(&input.read("src"));
        let want = input.read(extension);
        let want = String::from_utf8_lossy(&want);
        if got == want {
            continue;
        }
        differ += 1;
        if differ <= 10 {
            let (mut got, mut want) = (got.lines(), want.lines());
            let mut number = 0;
            let (g, w) = loop {
                number += 1;
                let pair = (got.next(), want.next());
                if pair.0 != pair.1 || pair.0.is_none() {
                    break pair;
                }
            };
            println!("{} ({}), line {number}:", input.name, input.base.display());
            println!("  Go   {}", w.unwrap_or("(nothing)"));
            println!("  Rust {}", g.unwrap_or("(nothing)"));
        }
    }
    println!(
        "{what}: {differ} of {} inputs differ {counts:?}",
        inputs.len()
    );
    assert_eq!(differ, 0, "{what} differ");
}

#[test]
fn tokens_agree() {
    let Some(inputs) = cases() else { return };
    compare("tokens", &inputs, "tokens", |source| {
        dump_tokens(&lex(source))
    });
}

/// The dump `dumpTokens` writes.
fn dump_tokens(tokens: &[Token]) -> String {
    let mut out = String::new();
    for t in tokens {
        write!(out, "{} {}:{}", t.kind, t.pos.line, t.pos.col).unwrap();
        if let Some(end) = t.end {
            write!(out, "-{}:{}", end.line, end.col).unwrap();
        }
        write!(out, " {}", quoted(&t.text)).unwrap();
        for (name, value) in [
            ("tag", t.tag()),
            ("problem", t.problem()),
            ("code", t.code()),
            ("source", t.source()),
        ] {
            if !value.is_empty() {
                write!(out, " {name}={}", quoted(value)).unwrap();
            }
        }
        if let Some(extra) = t.extra.as_ref().filter(|x| x.indent != 0) {
            write!(out, " indent={}", extra.indent).unwrap();
        }
        for d in t.dollars() {
            write!(out, " ${}@{}:{}", d.name, d.pos.line, d.pos.col).unwrap();
        }
        out.push('\n');
    }
    out
}

fn quoted(s: &str) -> String {
    let escaped = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}
