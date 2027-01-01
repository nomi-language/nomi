//! Reads the inputs that the lexer, the parser and the formatter are held to,
//! for the tests of `nomi-syntax` and of `nomi-format`.
//!
//! `tests/cases/texts.txt` of a crate holds whole texts, each with its
//! answers. `tests/cases/files.txt` holds only digests, for texts that the
//! repository has already: its Nomi files and the blocks of its Markdown
//! pages. A line of it has the digest of a text, that of each answer or `-`
//! where there is none, and the text's name. The digest says which text the
//! answers are of, so a text that is another now, or is gone, fails the test
//! until the cases are written again ([`refuse`]). A text that no line names is
//! no input. A line for a new one may have `0` and `-` for its digests, which
//! writing the cases fills in.
//!
//! Other crates have whole texts of this form for other cases ([`texts`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::json;

/// One input: its population, its name and its text, with its answers by
/// their names.
pub struct Input {
    pub population: String,
    pub name: String,
    pub source: Vec<u8>,
    pub answers: BTreeMap<String, Answer>,
    /// Which of the inputs of its file it is, from 0.
    #[allow(dead_code)]
    pub number: usize,
}

/// The answers to have in the place of others, by the number of their input.
/// One that is None is for an input that has no such answer.
pub type Corrections = BTreeMap<usize, BTreeMap<String, Option<Vec<u8>>>>;

pub enum Answer {
    Text(Vec<u8>),
    /// A text's [`digest`].
    Digest(u64),
}

impl Answer {
    pub fn is(&self, text: &[u8]) -> bool {
        match self {
            Answer::Text(want) => want == text,
            Answer::Digest(want) => *want == digest(text),
        }
    }

    /// Prints the first line on which `got` differs from this.
    pub fn show(&self, input: &Input, what: &str, got: &[u8]) {
        let place = format!("{what}: {} {}", input.population, input.name);
        let Answer::Text(want) = self else {
            println!("{place}: not the text whose digest is written");
            return;
        };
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
        println!("{place}, line {number}:");
        println!("  want {}", w.unwrap_or("(nothing)"));
        println!("  got  {}", g.unwrap_or("(nothing)"));
    }
}

/// The 64-bit FNV-1a hash.
pub fn digest(text: &[u8]) -> u64 {
    text.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The text of the file `name` of the crate's `tests/cases`.
fn read(name: &str) -> String {
    let path = json::committed(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The inputs of a crate's file `name`, which has the form of `texts.txt`.
pub fn cases(name: &str) -> Vec<Input> {
    let inputs = texts(&read(name));
    assert!(!inputs.is_empty(), "{name} has no input");
    inputs
}

/// The crate's own inputs. `answers` are the names of the answers, in the order
/// that `files.txt` has them.
pub fn inputs(answers: &[&str]) -> Vec<Input> {
    let mut inputs = cases("texts.txt");
    let whole = inputs.len();
    let listed = listed(&read("files.txt"), answers);
    inputs.extend(listed.unwrap_or_else(|edited| refuse("files.txt", &edited)));
    println!(
        "{whole} texts, and {} of the repository's",
        inputs.len() - whole
    );
    assert!(inputs.len() > whole, "files.txt has no text");
    inputs
}

/// The inputs of a table that has the form of `files.txt`, or the files that it
/// has a text of whose digest is another now.
pub fn listed(table: &str, answers: &[&str]) -> Result<Vec<Input>, BTreeSet<String>> {
    let repository = repository(table);
    let (mut inputs, mut edited) = (Vec::new(), BTreeSet::new());
    for line in table.lines() {
        let mut words = line.splitn(answers.len() + 2, ' ');
        let mut word = || words.next().expect("a digest");
        let source = number(word());
        let digests: Vec<_> = answers.iter().map(|x| (x.to_string(), word())).collect();
        let name = word();
        let text = repository.get(name);
        let Some(text) = text.filter(|text| digest(text) == source) else {
            edited.insert(file_of(name).to_string());
            continue;
        };
        let answers = digests.into_iter().filter(|(_, digest)| *digest != "-");
        inputs.push(Input {
            population: "repository".to_string(),
            name: name.to_string(),
            source: text.clone(),
            answers: answers
                .map(|(name, digest)| (name, Answer::Digest(number(digest))))
                .collect(),
            number: inputs.len(),
        });
    }
    if edited.is_empty() {
        Ok(inputs)
    } else {
        Err(edited)
    }
}

/// Fails for `edited`, the files whose answers in the crate's file `name` are
/// those of another text.
pub fn refuse(name: &str, edited: &BTreeSet<String>) -> ! {
    let files: Vec<&str> = edited.iter().map(String::as_str).collect();
    let own = env!("CARGO_PKG_NAME");
    panic!(
        "{} edited or gone since rust/{own}/tests/cases/{name} was written: {}\n\
         Write its digests and answers again, and read the diff:\n\
         NOMI_CASES_WRITE=1 cargo test --release --manifest-path rust/Cargo.toml -p {own}",
        files.len(),
        files.join(", ")
    )
}

fn number(digest: &str) -> u64 {
    u64::from_str_radix(digest, 16).unwrap_or_else(|e| panic!("{digest:?}: {e}"))
}

/// The file of a text's name. The name of a page's block is the page's, a `#`
/// and which of its blocks it is, from 1.
fn file_of(name: &str) -> &str {
    name.split_once('#').map_or(name, |(page, _)| page)
}

/// The texts of the files and the pages that a table of digests names, by their
/// names.
fn repository(table: &str) -> BTreeMap<String, Vec<u8>> {
    let mut texts = BTreeMap::new();
    let names = table.lines().filter_map(|line| line.rsplit(' ').next());
    for file in names.map(file_of).collect::<BTreeSet<&str>>() {
        let Ok(text) = std::fs::read(root().join(file)) else {
            continue;
        };
        if file.ends_with(".md") {
            let page = String::from_utf8_lossy(&text);
            let blocks = blocks(&page).zip(1..);
            texts.extend(blocks.map(|(x, n)| (format!("{file}#{n}"), x.into_bytes())));
        } else {
            texts.insert(file.to_string(), text);
        }
    }
    texts
}

/// The text of each fence of a page whose language is `nomi` or `nomi-run`.
fn blocks(page: &str) -> impl Iterator<Item = String> + '_ {
    let mut lines = page.lines();
    std::iter::from_fn(move || {
        lines.find(|line| {
            let info = line.strip_prefix("```").unwrap_or_default();
            matches!(info.split(' ').next(), Some("nomi" | "nomi-run"))
        })?;
        let body = lines.by_ref().take_while(|line| *line != "```");
        Some(body.map(|line| format!("{line}\n")).collect())
    })
}

/// Reads whole texts. A line `== population name` starts each. Then come
/// `source` and its answers, each a line of its name with the text after it,
/// in single quotes ([`json::Json::Text`]), or on the lines that follow, each
/// after a `|`.
pub fn texts(file: &str) -> Vec<Input> {
    let mut inputs: Vec<Input> = Vec::new();
    let mut lines = file.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(title) = line.strip_prefix("== ") {
            let (population, name) = title.split_once(' ').expect("a population and a name");
            inputs.push(Input {
                population: population.to_string(),
                name: name.to_string(),
                source: Vec::new(),
                answers: BTreeMap::new(),
                number: inputs.len(),
            });
            continue;
        }
        let input = inputs.last_mut().expect("a title before a text");
        let (what, text) = match line.split_once(' ') {
            Some((what, text)) => (what, json::parse(text).bytes()),
            None => {
                let mut body = Vec::new();
                while let Some(more) = lines.next_if(|x| x.starts_with('|')) {
                    body.push(&more[1..]);
                }
                (line, body.join("\n").into_bytes())
            }
        };
        if what == "source" {
            input.source = text;
        } else {
            input.answers.insert(what.to_string(), Answer::Text(text));
        }
    }
    inputs
}

/// `inputs` as [`texts`] reads them, with the answers of each in the order of
/// `answers`.
pub fn written(inputs: &[Input], answers: &[&str]) -> String {
    let mut out = String::new();
    for input in inputs {
        out += &format!("== {} {}\n", input.population, input.name);
        put(&mut out, "source", &input.source);
        for name in answers {
            if let Some(Answer::Text(text)) = input.answers.get(*name) {
                put(&mut out, name, text);
            }
        }
    }
    out
}

/// Writes the crate's own files of cases again, where that is asked for: each
/// input's `answers` are those that `answer` gives its text. Answers whether it
/// did. A line of `files.txt` gets the digest of the text that its name has now,
/// and one whose text is gone is left out.
#[allow(dead_code)]
pub fn write(answers: &[&str], answer: impl Fn(&[u8]) -> BTreeMap<String, Vec<u8>>) -> bool {
    if !json::is_writing() {
        return false;
    }
    let mut inputs = cases("texts.txt");
    for input in &mut inputs {
        let answers = answer(&input.source).into_iter();
        input.answers = answers.map(|(name, x)| (name, Answer::Text(x))).collect();
    }
    let table = read("files.txt");
    let repository = repository(&table);
    let mut lines = String::new();
    for line in table.lines() {
        let words = line.splitn(answers.len() + 2, ' ');
        let name = words.last().expect("a name");
        let Some(text) = repository.get(name) else {
            continue;
        };
        let given = answer(text);
        let digests = answers.iter().map(|x| match given.get(*x) {
            Some(text) => format!("{:016x}", digest(text)),
            None => "-".to_string(),
        });
        let digests = digests.collect::<Vec<_>>().join(" ");
        lines += &format!("{:016x} {digests} {name}\n", digest(text));
    }
    std::fs::write(json::committed("texts.txt"), written(&inputs, answers)).expect("texts.txt");
    std::fs::write(json::committed("files.txt"), lines).expect("files.txt");
    true
}

/// Writes the crate's own file `name` again, which has the form of `texts.txt`,
/// with `answers`, where that is asked for. Answers whether it did. Every other
/// line stays as it is.
#[allow(dead_code)]
pub fn correct(name: &str, mut answers: Corrections) -> bool {
    if !json::is_writing() {
        return false;
    }
    println!("{} inputs of {name} have other answers", answers.len());
    let file = read(name);
    let mut out = String::new();
    let add = |out: &mut String, left: BTreeMap<String, Option<Vec<u8>>>| {
        for (what, text) in left {
            text.iter().for_each(|x| put(out, &what, x));
        }
    };
    let mut lines = file.lines().peekable();
    let (mut number, mut left) = (0, BTreeMap::new());
    while let Some(line) = lines.next() {
        if line.starts_with("== ") {
            let next = answers.remove(&number).unwrap_or_default();
            add(&mut out, std::mem::replace(&mut left, next));
            number += 1;
        }
        let what = line.split(' ').next().unwrap_or_default();
        let Some(text) = left.remove(what) else {
            out += &format!("{line}\n");
            continue;
        };
        while lines.next_if(|x| x.starts_with('|')).is_some() {}
        add(&mut out, BTreeMap::from([(what.to_string(), text)]));
    }
    add(&mut out, left);
    assert!(answers.is_empty(), "answers of no input of {name}");
    std::fs::write(json::committed(name), out).unwrap_or_else(|e| panic!("{name}: {e}"));
    true
}

/// Adds a text: on lines of its own when it has more than one and nothing that
/// a line cannot show.
fn put(out: &mut String, name: &str, text: &[u8]) {
    let shown = std::str::from_utf8(text).ok().filter(|text| {
        // `escape_debug` escapes a mark, which a line shows on the character
        // before it. These are the accents, and the marks of Thai.
        let is_mark = |c: char| matches!(c, '\u{300}'..='\u{36f}' | '\u{e31}'..='\u{e4e}');
        let is_shown = |c: char| is_mark(c) || c.escape_debug().count() == 1;
        text.contains('\n') && text.chars().all(|c| "\n\t\"'\\".contains(c) || is_shown(c))
    });
    match shown {
        Some(text) => {
            *out += &format!("{name}\n");
            out.extend(text.split('\n').flat_map(|line| ["|", line, "\n"]));
        }
        None => *out += &format!("{name} {}\n", json::quote(text)),
    }
}
