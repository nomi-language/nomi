//! Changes to a text at random places: to its tokens, to its lines and to its
//! bytes. Most of what changes tokens and lines parses, and what is left out,
//! written twice or taken from another program is what the checker is to
//! refuse or the builder to lower.

use super::layout::{applied, source_tokens, Edit};
use super::random::Random;
use super::seeds::ALL;
use super::{Files, Input};

/// Words and marks that a text may lack.
const WORDS: &[&str] = &[
    "try",
    "must",
    "not",
    "and",
    "or",
    "is",
    "in",
    "then",
    "tap",
    "case",
    "if",
    "else",
    "end",
    "begin",
    "fn",
    "return",
    "break",
    "continue",
    "defer",
    "with",
    "old",
    "self",
    "todo",
    "dbg",
    "assert",
    "once",
    "where",
    "derive",
    "embeds",
    "None",
    "Some(",
    "Ok(",
    "Err(",
    "[]",
    "{}",
    "()",
    "..",
    "..=",
    "|>",
    "->",
    "=",
    "==",
    "<",
    ">",
    "+",
    "-",
    "*",
    "/",
    "0",
    "1",
    "-1",
    "9223372036854775807",
    "1.5",
    "2.5d",
    "50%",
    "\"\"",
    "\"${1}\"",
    "'a'",
    "_",
    ",",
    ":",
    ".",
    "Int",
    "List<Int>",
    "Option<Int>",
    "Display",
    "Iter",
];

/// The input of the number `n`: a seed with one to four changes to one of its
/// files.
pub fn mutated(n: u64) -> Input {
    let mut random = Random::new(n);
    let seed = random.pick(&ALL);
    let mut files = Files::of(&seed.text);
    let chosen = files.as_ref().map_or(0, |x| random.below(x.0.len()));
    let mut at = 0;
    if let Some(files) = &mut files {
        files.each(|text| {
            at += 1;
            match at - 1 == chosen || at == 1 && chosen >= 1 {
                true => changed(text, &mut random),
                false => text.to_string(),
            }
        });
    }
    let name = seed.name.replace("tests/", "");
    Input {
        name: format!("mutated {n} of {name}"),
        text: files.map_or_else(|| seed.text.clone(), |x| x.text()),
    }
}

/// `text` with one to four changes.
pub fn changed(text: &str, random: &mut Random) -> String {
    let mut text = text.to_string();
    for _ in 0..1 + random.below(4) {
        text = match random.below(8) {
            0..5 => tokens(&text, random),
            5 | 6 => lines(&text, random),
            _ => bytes(&text, random),
        };
    }
    text
}

fn tokens(text: &str, random: &mut Random) -> String {
    let all = source_tokens(text);
    if all.is_empty() {
        return text.to_string();
    }
    let one = random.pick(&all).range();
    let other = random.pick(&all).range();
    let written = |range: &std::ops::Range<usize>| text.get(range.clone()).unwrap_or_default();
    let put = |range: std::ops::Range<usize>, text: &str| vec![Edit::new(range, text)];
    let word = *random.pick(WORDS);
    let edits = match random.below(6) {
        0 => put(one, ""),
        1 => put(one.end..one.end, &format!(" {}", written(&one))),
        2 => put(one, written(&other)),
        3 => put(one, word),
        4 => put(one.start..one.start, &format!("{word} ")),
        _ if one.start < other.start => {
            let (first, second) = (written(&one).to_string(), written(&other).to_string());
            vec![Edit::new(one, &second), Edit::new(other, &first)]
        }
        _ => put(one.start..one.start, "\n"),
    };
    applied(text, edits)
}

fn lines(text: &str, random: &mut Random) -> String {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    if lines.is_empty() {
        return text.to_string();
    }
    let at = random.below(lines.len());
    let count = (1 + random.below(6)).min(lines.len() - at);
    let to = random.below(lines.len());
    match random.below(4) {
        0 => drop(lines.drain(at..at + count)),
        1 => {
            let twice = lines[at..at + count].to_vec();
            lines.splice(to..to, twice);
        }
        2 => lines.swap(at, to),
        _ => {
            let from = std::str::from_utf8(&random.pick(&ALL).text).unwrap_or_default();
            let from: Vec<&str> = from.split_inclusive('\n').collect();
            let start = random.below(from.len().max(1)).min(from.len());
            let end = (start + 1 + random.below(12)).min(from.len());
            lines.splice(to..to, from[start..end].iter().copied());
        }
    }
    lines.concat()
}

fn bytes(text: &str, random: &mut Random) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let at = random.below(bytes.len() + 1);
    let byte = *random.pick(b" \t\n(){}[]<>.,:;|&=+-*/\"'`$\\#!?_a0Z\0");
    match random.below(3) {
        0 => bytes.insert(at, byte),
        1 if at < bytes.len() => bytes[at] = byte,
        _ => {
            let end = (at + 1 + random.below(20)).min(bytes.len());
            bytes.drain(at..end);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
