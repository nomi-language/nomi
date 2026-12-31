//! The answers that the server is held to with no Go.
//!
//! `tests/cases/questions.txt` has programs in the form of nomi-syntax's
//! `tests/sources`. The `source` of a program is a line of JSON that says what
//! the client has open, as the export's `program.json` does, and then its files,
//! each after a line `// FILE: <path>`, or `// OPEN: <path>` for a document whose
//! text is not its file's. `, with no line feed at its end` can follow the path.
//!
//! Each kind of question is an answer of the program, with a line for each
//! question: what is asked, ` => ` and what the server says. A question is its
//! place alone, `document` for the document that the program names, or the
//! fields of a row of the export. The parts of a long answer are on the lines
//! below it, each after two spaces.
//!
//! `tests/cases/not_yet.txt` has questions that the server does not answer as it
//! should, in the same form, with the answers that it should give. The line of
//! JSON says why, as `not_yet`. A question that gets its answer belongs in the
//! other file, and the test fails until it is there.
//!
//! `NOMI_CASES_WRITE=1` writes the answers of `questions.txt` again. Those of
//! `not_yet.txt` are written by hand, since the server does not give them.
//!
//! An answer has the documentation of std, its names and its places, so a change
//! of std changes some.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use nomi_lsp::library::Library;
use serde_json::{json, Value};

use crate::sources::{self, Answer, Corrections, Input};
use crate::{actions, completions, drawn, opened, places, Client, Failed, NEED_FOLDER};

/// How long an answer can be that is on the line of its question.
const LONGEST: usize = 160;

#[test]
fn the_answers_are_those_of_the_cases() -> Result<(), Failed> {
    let programs = sources::cases("questions.txt");
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut wrong = 0;
    let mut corrections = Corrections::new();
    for (program, answers) in programs.iter().zip(all_answers(&programs)?) {
        for (kind, want) in &program.answers {
            let own = &answers[kind];
            *counts.entry(kind).or_default() += questions(own).count();
            if !want.is(own.as_bytes()) {
                wrong += 1;
                want.show(program, kind, own.as_bytes());
                let its = corrections.entry(program.number).or_default();
                its.insert(kind.clone(), Some(own.clone().into_bytes()));
            }
        }
    }
    println!("{} programs, {counts:?}", programs.len());
    if sources::correct("NOMI_LSP_CASES", "questions.txt", corrections) {
        return Ok(());
    }
    match wrong {
        0 => Ok(()),
        _ => Err(format!("{wrong} kinds of question have another answer").into()),
    }
}

#[test]
fn what_is_not_yet_answered_is_still_not() -> Result<(), Failed> {
    let programs = sources::cases("not_yet.txt");
    let mut answered = Vec::new();
    for (program, answers) in programs.iter().zip(all_answers(&programs)?) {
        for (kind, want) in &program.answers {
            let own: BTreeSet<&str> = parts(&answers[kind]).into_iter().collect();
            let is_same = |x: &&str| own.contains(x);
            let same = parts(asked(want)?).into_iter().filter(is_same);
            answered.extend(same.map(|x| format!("{} {kind}: {x}", program.name)));
        }
    }
    match answered.is_empty() {
        true => Ok(()),
        false => Err(format!("these have their answers now:\n{}", answered.concat()).into()),
    }
}

/// The text of an answer, which has the questions too.
fn asked(answer: &Answer) -> Result<&str, Failed> {
    match answer {
        Answer::Text(text) => Ok(std::str::from_utf8(text)?),
        Answer::Digest(_) => Err("an answer that is no text".into()),
    }
}

/// Each question of an answer's text, with what is said to it.
fn parts(text: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if !line.starts_with("  ") {
            starts.push(at);
        }
        at += line.len();
    }
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    starts.iter().zip(ends).map(|(&x, y)| &text[x..y]).collect()
}

/// What the server says to every question of each of `programs`, by their kind.
fn all_answers(programs: &[Input]) -> Result<Vec<BTreeMap<String, String>>, Failed> {
    let library = Arc::new(Library::load().map_err(|x| x.to_string())?);
    let temp = std::env::temp_dir().canonicalize()?;
    static TIMES: AtomicUsize = AtomicUsize::new(0);
    let time = TIMES.fetch_add(1, Ordering::Relaxed);
    let temp = temp.join(format!("nomi-lsp-cases-{}-{time}", std::process::id()));
    let next = AtomicUsize::new(0);
    let found = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |x| x.get()) {
            scope.spawn(|| loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some(program) = programs.get(n) else {
                    return;
                };
                let answers = answers(program, &temp.join(n.to_string()), &library);
                let answers = answers.map_err(|why| format!("{}: {why}", program.name));
                found.lock().unwrap().insert(n, answers);
            });
        }
    });
    _ = std::fs::remove_dir_all(&temp);
    let found = found.into_inner()?.into_values();
    Ok(found.collect::<Result<_, _>>()?)
}

/// What the server says to every question of a `program`, by their kind.
fn answers(
    program: &Input,
    temp: &Path,
    library: &Arc<Library>,
) -> Result<BTreeMap<String, String>, Failed> {
    let needs_folder = NEED_FOLDER.iter().any(|x| program.answers.contains_key(*x));
    let of = read(std::str::from_utf8(&program.source)?)?;
    let mut client = opened(&of, temp, library, needs_folder)?;
    let mut out = BTreeMap::new();
    for (kind, had) in &program.answers {
        let mut said = String::new();
        for question in questions(asked(had)?) {
            said += &said_to(&mut client, kind, question)?;
        }
        out.insert(kind.clone(), said);
    }
    client.close();
    Ok(out)
}

/// The questions of an answer's text.
fn questions(text: &str) -> impl Iterator<Item = &str> {
    let lines = text.lines().filter(|x| !x.starts_with("  "));
    lines.map(|x| {
        let end = match x.starts_with('{') {
            true => {
                let mut values = serde_json::Deserializer::from_str(x).into_iter::<Value>();
                values.next();
                values.byte_offset()
            }
            false => x.find(" =>").unwrap_or(x.len()),
        };
        &x[..end]
    })
}

/// The row of the export that a question is.
fn row(question: &str) -> Result<Value, Failed> {
    Ok(match question {
        "document" => json!({}),
        _ if question.starts_with('{') => serde_json::from_str(question)?,
        at => json!({ "at": at }),
    })
}

/// A question with what the server says to it.
fn said_to(client: &mut Client, kind: &str, question: &str) -> Result<String, Failed> {
    let row = row(question)?;
    let place = places::PLACES.iter().find(|x| x.0 == kind);
    let drawn = drawn::DRAWN.iter().find(|x| x.0 == kind);
    let answer = match (kind, place, drawn) {
        (_, Some(of), _) => places::own(client, *of, &row)?,
        (_, _, Some(of)) => drawn::own(client, *of, &row)?.1.into(),
        ("code_action", ..) => actions::own(client, &row)?,
        ("resolve", ..) => completions::own_docs(client, &row)?,
        ("completion", ..) => {
            let (items, is_incomplete) = completions::own(client, &row)?;
            let end = if is_incomplete { " and more" } else { "" };
            return Ok(format!("{question} =>\n{}{end}\n", listed(&items)));
        }
        _ => crate::own(client, kind, &row)?,
    };
    let line = answer.to_string();
    Ok(match answer.as_array() {
        Some(items) if line.len() > LONGEST => {
            let items = items.iter().map(|x| format!("  {x}\n"));
            format!("{question} =>\n{}", items.collect::<String>())
        }
        _ => format!("{question} => {line}\n"),
    })
}

/// The items of a completion. The first three of a kind are whole, and there are
/// the labels alone of the others: a list can have hundreds.
fn listed(items: &[Value]) -> String {
    let mut had = BTreeMap::<(u64, bool), usize>::new();
    let mut out = String::new();
    let mut labels = 0;
    for item in items {
        let of = (
            item["kind"].as_u64().unwrap_or_default(),
            item["additional"].is_null(),
        );
        let count = had.entry(of).or_default();
        *count += 1;
        if *count <= 3 {
            labels = 0;
            out += &format!("\n  {item}");
            continue;
        }
        let start = if labels % 10 == 0 { "\n  " } else { ", " };
        labels += 1;
        out += start;
        out += item["label"].as_str().unwrap_or_default();
    }
    match out.strip_prefix('\n') {
        Some(out) => out.to_string(),
        None => "  nothing".to_string(),
    }
}

const NO_END: &str = ", with no line feed at its end";

/// The program that a `source` writes, as a `program.json` of the export.
fn read(source: &str) -> Result<Value, Failed> {
    let (first, rest) = source.split_once('\n').unwrap_or((source, ""));
    let mut out: Value = serde_json::from_str(first)?;
    let mut texts: Vec<(&str, &str, String)> = Vec::new();
    for line in rest.split_inclusive('\n') {
        let title = line.trim_end();
        let marks = [("// FILE: ", "files"), ("// OPEN: ", "open")];
        let of = marks
            .iter()
            .find_map(|x| Some((x.1, title.strip_prefix(x.0)?)));
        match of {
            Some((of, path)) => texts.push((of, path, String::new())),
            None => texts.last_mut().ok_or("a text with no file")?.2 += line,
        }
    }
    for (of, path, mut text) in texts {
        let path = match path.strip_suffix(NO_END) {
            Some(path) => {
                text.pop();
                path
            }
            None => path,
        };
        out[of][path] = text.into();
    }
    Ok(out)
}
