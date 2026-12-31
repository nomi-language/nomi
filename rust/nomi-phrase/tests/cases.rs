//! Every function answers what the Go host function of its name does.
//!
//! `TestPhraseExport` (internal/stdphraseformat) writes one JSON object to a
//! line, a call's arguments and the Go function's answer. `cases/phrases.txt`
//! holds a sample of them, and NOMI_PHRASE_CASES names another file to read
//! instead.

use std::collections::BTreeMap;

use nomi_locale::Data;
use nomi_phrase::{format_raw, load_raw, noun_raw, Tables};

// The reader's hexadecimal numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[path = "../../nomi-locale/tests/programs/mod.rs"]
mod programs;
use json::Json;

const FUNCTIONS: [&str; 3] = [
    "phrase/format.format_raw",
    "phrase/format.load_raw",
    "phrase/format.noun_raw",
];

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_PHRASE_CASES", "phrases.txt");
    let mut programs: BTreeMap<String, Data> = BTreeMap::new();
    let mut declared: BTreeMap<String, Tables> = BTreeMap::new();
    let mut counts = FUNCTIONS.map(|name| (name, 0, 0));
    let mut failures = Vec::new();
    let mut written = BTreeMap::new();
    for (n, committed) in file.lines().enumerate() {
        let line = json::parse(committed);
        let field = |name| line.get(name).unwrap_or_else(|| panic!("no {name}"));
        if let Some(name) = line.get("tables") {
            let read = Tables::read(&texts(field("phrases")), &texts(field("nouns")));
            declared.insert(name.string().to_string(), read);
            continue;
        }
        let Some(name) = line.get("name").map(Json::string) else {
            let name = field("data").string().to_string();
            programs.insert(name, programs::program(&line));
            continue;
        };
        let data = &programs[field("data").string()];
        let args = field("args").list();
        let given = |i: usize| text(&args[i]);
        let list = |i: usize| texts(&args[i]);
        let got = match name {
            "phrase/format.format_raw" => {
                let kinds: Vec<i64> = args[3].list().iter().map(Json::int).collect();
                let [catalogs, numbers, keys, shown] = [2, 4, 5, 6].map(list);
                vec![format_raw(
                    data,
                    &given(0),
                    &given(1),
                    &catalogs,
                    &kinds,
                    &numbers,
                    &keys,
                    &shown,
                )]
            }
            "phrase/format.load_raw" => load_raw(data, &declared[&given(0)], &given(1), &given(2)),
            "phrase/format.noun_raw" => vec![noun_raw(data, &given(0), &given(1))],
            _ => panic!("line {}: no check of {name}", n + 1),
        };
        let want = match field("want") {
            list @ Json::List(_) => texts(list),
            one => vec![text(one)],
        };
        let count = counts.iter_mut().find(|count| count.0 == name);
        let (_, cases, differ) = count.expect("a function there is a check of");
        *cases += 1;
        if got != want {
            *differ += 1;
            let answer = got.iter().map(|x| json::quote(x.as_bytes()));
            let answer = answer.collect::<Vec<_>>().join(",");
            let answer = match field("want") {
                Json::List(_) => format!("[{answer}]"),
                _ => answer,
            };
            written.insert(n, json::with(committed, "want", &answer));
            let args: Vec<String> = args.iter().map(shown).collect();
            let args = args.join(", ");
            failures.push(format!(
                "line {}, {name}: {args}:\n    {got:?}, and Go\n    {want:?}",
                n + 1
            ));
        }
    }
    let mut total = 0;
    for (name, cases, differ) in counts {
        println!("{name}: {cases} cases, {differ} differ");
        assert!(cases > 0, "the file has no case of {name}");
        total += cases;
    }
    println!("{total} cases checked, {} differ", failures.len());
    if json::write("NOMI_PHRASE_CASES", "phrases.txt", &file, &written) {
        return;
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(40)].join("\n")
    );
}

fn shown(arg: &Json) -> String {
    match arg {
        Json::String(_) | Json::Text(_) => format!("{:?}", text(arg)),
        Json::List(items) if matches!(items.first(), Some(Json::String(_) | Json::Text(_))) => {
            format!("{:?}", texts(arg))
        }
        _ => format!("{arg:?}"),
    }
}

/// A text. Go cuts a character in two in the reason it refuses one escape
/// (rust/go-defects.md), and the part left reads as U+FFFD.
fn text(v: &Json) -> String {
    String::from_utf8_lossy(&v.bytes()).into_owned()
}

fn texts(v: &Json) -> Vec<String> {
    v.list().iter().map(text).collect()
}
