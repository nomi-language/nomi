//! The plain notes that a lesson has below an error (`tour/public/lesson-notes.json`,
//! and `lessonNote` in tour-client.mjs): the first whose match finds the run's
//! first error.

use nomi_regex::Regex;
use serde_json::Value;

use super::shown::{has, Runner};
use crate::tour::in_a_directory;

/// The line of an error of the compiler's that belongs to the one above it.
const DETAIL: &str = r"^\S+:\d+:\d+: (help|note): ";

/// The first of the errors in `text`, with the lines that belong to it.
fn first(text: &str) -> String {
    let mut lines = text.split('\n');
    let mut out = lines.next().unwrap_or_default().to_string();
    for line in lines.take_while(|x| has(DETAIL, x)) {
        out += "\n";
        out += line;
    }
    out
}

/// What is wrong with the note `of`, the one of `all` at `i`.
fn check(runner: &Runner, all: &[Regex], i: usize, of: &Value, client: &str) -> Result<(), String> {
    let text = |name: &str| of[name].as_str().unwrap_or_default();
    let count = all[i].group_names().len();
    let named = text("note").split('$').skip(1);
    let named = named.filter_map(|x| x.chars().next()?.to_digit(10));
    if let Some(over) = named.max().filter(|x| *x as usize > count) {
        return Err(format!(
            "it names ${over}, and its match has {count} groups"
        ));
    }
    if let Some(to) = of["link"]["href"].as_str() {
        let page = format!("{}/{}.md", super::DIR, to.trim_matches('/'));
        if !crate::repository()?.join(&page).is_file() {
            return Err(format!("it links to {to}, and there is no {page}"));
        }
    }
    let example = text("example");
    if of["page"].as_bool() == Some(true) {
        if !example.is_empty() {
            return Err("the page writes what it answers, and it has an example".to_string());
        }
        let mut written = client.lines().flat_map(|x| x.split('"').skip(1).step_by(2));
        return match written.any(|x| all[i].contained_in(x)) {
            true => Ok(()),
            false => Err("tour-client.mjs writes nothing that its match finds".to_string()),
        };
    }
    let Err(error) = runner.compile(example)? else {
        return Err("its example compiles".to_string());
    };
    let error = first(&error);
    match all.iter().position(|x| x.contained_in(&error)) {
        Some(found) if found == i => Ok(()),
        Some(found) => Err(format!("note {found} comes before it, and finds:\n{error}")),
        None => Err(format!("no note finds the error of its example:\n{error}")),
    }
}

#[test]
fn a_note_finds_the_error_of_its_example() -> Result<(), String> {
    let repository = crate::repository()?;
    let read = |path: &str| {
        let text = std::fs::read_to_string(repository.join(path));
        text.map_err(|why| format!("{path}: {why}"))
    };
    let table: Value = serde_json::from_str(&read("tour/public/lesson-notes.json")?)
        .map_err(|why| why.to_string())?;
    let notes = table["notes"].as_array().ok_or("it has no notes")?;
    let matches = notes.iter().map(|x| x["match"].as_str().unwrap_or("("));
    let matches: Vec<Regex> = matches.map(Regex::compile).collect::<Result<_, _>>()?;
    let client = read("tour/src/lib/tour-client.mjs")?;
    let wrong = in_a_directory(|root| {
        let checked = notes.iter().enumerate().map(|(i, of)| {
            let checked = check(&Runner { root }, &matches, i, of, &client);
            checked.map_err(|why| format!("note {i}, {}: {why}", of["match"]))
        });
        Ok(checked.filter_map(Result::err).collect::<Vec<_>>())
    })?;
    println!("{} notes", notes.len());
    assert!(!notes.is_empty());
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("\n")),
    }
}
