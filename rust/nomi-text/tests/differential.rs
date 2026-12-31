//! Every function of the crate answers what the Go runtime does.
//!
//! `TestTextExport` (rt/textexport_test.go) writes one JSON object to a line, a
//! call's arguments and what the Go code answered. `cases/texts.txt` holds a
//! sample of them, and NOMI_TEXT_CASES names another file to read instead.

use std::collections::BTreeMap;

use nomi_text::{codepoint, diff, grapheme, hash, literal};

// Some of the reader is for the tests of other crates.
#[allow(dead_code)]
mod json;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_TEXT_CASES", "texts.txt");
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut unanswered = 0;
    let mut failures = Vec::new();
    let mut written = BTreeMap::new();
    for (n, line) in file.lines().enumerate() {
        let case = Case(json::parse(line));
        let (kind, answers) = KINDS
            .iter()
            .find(|(kind, _)| *kind == case.string("kind"))
            .unwrap_or_else(|| panic!("line {}: no such kind: {line:.200}", n + 1));
        *counts.entry(kind).or_default() += 1;
        unanswered += usize::from(*kind == "text" && case.0.get("literal").is_none());
        if let Some((why, line)) = json::corrected(line, answers(&case)) {
            failures.push(format!("line {}, {line:.300}\n  {why}", n + 1));
            written.insert(n, line);
        }
    }
    let total: usize = counts.values().sum();
    println!(
        "{total} cases checked, {} differ: {counts:?}; {unanswered} texts have no literal, since the Go code panics on them",
        failures.len()
    );
    for (kind, _) in KINDS {
        assert!(counts.contains_key(kind), "the file has no {kind} case");
    }
    if json::write("NOMI_TEXT_CASES", "texts.txt", &file, &written) {
        return;
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

/// The answers of a case, by the names of its fields.
type Answers = Vec<(&'static str, Option<Json>)>;
type Answering = fn(&Case) -> Answers;

/// What the crate answers for each kind of case the Go test writes.
const KINDS: &[(&str, Answering)] = &[
    ("block", block),
    ("clusters", clusters),
    ("constants", constants),
    ("diff", diff),
    ("escape", escape),
    ("float", float),
    ("hash", string_hash),
    ("key", key),
    ("mix", mix),
    ("replay", replay),
    ("scalar", scalar),
    ("text", text),
    ("unquote", unquote),
];

/// 256 code points: each one's classifiers, whether its literal is itself in
/// quotes, and whether it is one cluster with each probe
/// (`codepointBlocks`).
fn block(case: &Case) -> Answers {
    const CLASSES: [fn(char) -> bool; 12] = [
        codepoint::is_letter,
        codepoint::is_white_space,
        codepoint::is_upper,
        codepoint::is_lower,
        codepoint::is_title,
        codepoint::is_mark,
        codepoint::is_number,
        codepoint::is_punctuation,
        codepoint::is_symbol,
        codepoint::is_separator,
        codepoint::is_control,
        codepoint::is_decimal_digit,
    ];
    const PROBES: [(&str, &str); 10] = [
        ("a", ""),
        ("", "a"),
        ("\r", ""),
        ("", "\u{300}"),
        ("\u{1100}", ""),
        ("\u{1160}", ""),
        ("\u{11a8}", ""),
        ("\u{1F600}\u{200d}", ""),
        ("\u{1F600}", "\u{200d}\u{1F600}"),
        ("\u{1F1E6}", ""),
    ];
    let first = case.int("first");
    // Each mask, and how many of the code points in a row have it.
    let mut runs: Vec<(i64, i64)> = Vec::new();
    for at in first..first + 256 {
        let mut mask = 0;
        if let Some(c) = codepoint::from_int(at) {
            let quoted = literal::string_literal(c.to_string().as_bytes()) == format!("\"{c}\"");
            let joined = PROBES.map(|(before, after)| {
                grapheme::length(format!("{before}{c}{after}").as_bytes()) == 1
            });
            let bits = CLASSES.iter().map(|is| is(c)).chain([quoted]).chain(joined);
            let bits = bits.enumerate();
            mask = bits.fold(0, |mask, (i, on)| mask | i64::from(on) << i);
        }
        match runs.last_mut() {
            Some((last, count)) if *last == mask => *count += 1,
            _ => runs.push((mask, 1)),
        }
    }
    let runs = runs.into_iter().flat_map(|(mask, count)| [mask, count]);
    vec![("runs", Some(Json::of_list(runs, Json::Int)))]
}

fn clusters(case: &Case) -> Answers {
    let s = case.bytes("text");
    let lens = grapheme::graphemes(&s).map(|c| c.len() as i64);
    vec![("lens", Some(Json::of_list(lens, Json::Int)))]
}

/// Everything about one string.
fn text(case: &Case) -> Answers {
    let s = case.bytes("text");
    let points = codepoint::codepoints(&s).map(|c| u32::from(c).into());
    let index = grapheme::Index::new(&s);
    let length = grapheme::length(&s);
    assert_eq!(index.count(), length, "the count of {s:x?}");
    let slice = |slice: &Json| {
        let [lo, hi, _] = slice.list() else {
            panic!("a slice is not three values: {slice}")
        };
        let (from, to) = (lo.hex() as i64, hi.hex() as i64);
        let part = grapheme::slice(&s, from, to);
        let indexed = &s[index.range(&s, from, to)];
        assert_eq!(part, indexed, "slice {from} {to} of {s:x?}");
        Json::List(vec![lo.clone(), hi.clone(), Json::of_text(part)])
    };
    let mut answers = clusters(case);
    answers.extend([
        ("points", Some(Json::of_list(points, Json::Int))),
        ("length", Some(Json::Int(length as i64))),
        ("reverse", Some(Json::of_text(grapheme::reverse(&s)))),
        ("slices", Some(Json::of_list(case.list("slices"), slice))),
    ]);
    // The Go code panics on the others.
    if case.0.get("literal").is_some() {
        let (quoted, body) = (
            literal::string_literal(&s),
            literal::string_literal_body(&s),
        );
        answers.extend([
            ("literal", Some(Json::of_text(quoted))),
            ("body", Some(Json::of_text(body))),
        ]);
    }
    answers
}

fn scalar(case: &Case) -> Answers {
    let got = codepoint::from_int(case.hex("n") as i64);
    let text = got.map(|c| Json::of_text(c.to_string()));
    vec![("ok", Some(Json::Bool(got.is_some()))), ("text", text)]
}

fn escape(case: &Case) -> Answers {
    let byte = u8::try_from(case.int("byte")).expect("a byte");
    let got = literal::decode_escape(byte);
    let rune = got.map_or(0, u32::from);
    vec![
        ("ok", Some(Json::Bool(got.is_some()))),
        ("rune", Some(Json::Int(rune.into()))),
    ]
}

fn unquote(case: &Case) -> Answers {
    let got = literal::unquote_string_literal(&case.bytes("text"));
    vec![
        ("ok", Some(Json::Bool(got.is_some()))),
        ("out", Some(Json::of_text(got.unwrap_or_default()))),
    ]
}

fn replay(case: &Case) -> Answers {
    let got = diff::replay_header(&case.source("run"));
    vec![("header", Some(Json::of_text(got)))]
}

fn diff(case: &Case) -> Answers {
    let (actual_expr, expected_expr) = (case.source("actual_expr"), case.source("expected_expr"));
    let (actual, expected) = (case.bytes("actual"), case.bytes("expected"));
    let header = case.source("header");
    let shown = diff::StringDiff::new(&actual_expr, &actual, &expected_expr, &expected);
    let d = diff::StringDiff {
        actual_expr: &actual_expr,
        actual: &actual,
        expected_expr: &expected_expr,
        expected: &expected,
        expected_line: usize::try_from(case.int("expected_line")).expect("a line"),
        header: &header,
    };
    let written = |indent, style| {
        let mut out = Vec::new();
        d.write(&mut out, indent, &style);
        Some(Json::Text(out))
    };
    vec![
        ("shown", Some(Json::Bool(shown.is_some()))),
        ("elided", Some(Json::of_text(d.elided_literal()))),
        ("plain", written("  ", diff::Style::PLAIN)),
        ("color", written("", diff::Style::COLOR)),
    ]
}

fn key(case: &Case) -> Answers {
    let k = hash::HashKey::from_text(&case.bytes("seed"));
    let parts = [k.sip0, k.sip1, k.mix0, k.mix1];
    vec![("key", Some(Json::of_list(parts, Json::of_hex)))]
}

fn string_hash(case: &Case) -> Answers {
    let k = hash::HashKey::from_text(&case.bytes("seed"));
    vec![("hash", Some(Json::of_hex(k.string(&case.bytes("text")))))]
}

fn mix(case: &Case) -> Answers {
    let k = hash::HashKey::from_text(&case.bytes("seed"));
    let (a, b) = (case.hex("a"), case.hex("b"));
    vec![
        ("mix", Some(Json::of_hex(k.mix(a, b)))),
        ("split", Some(Json::of_hex(hash::split_mix64(a)))),
        ("int", Some(Json::of_hex(hash::int(a as i64)))),
    ]
}

fn float(case: &Case) -> Answers {
    let got = hash::float(f64::from_bits(case.hex("bits")));
    vec![("hash", Some(Json::of_hex(got)))]
}

fn constants(_: &Case) -> Answers {
    vec![
        ("tuple", Some(Json::of_hex(hash::TUPLE_SEED))),
        ("unit", Some(Json::of_hex(hash::UNIT))),
        ("seed", Some(Json::of_text(hash::TEST_SEED))),
    ]
}

/// One line's object, and its fields by name.
struct Case(Json);

impl Case {
    fn field(&self, name: &str) -> &Json {
        self.0
            .get(name)
            .unwrap_or_else(|| panic!("no {name} in {:?}", self.0))
    }

    fn string(&self, name: &str) -> &str {
        self.field(name).string()
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        self.field(name).bytes()
    }

    /// An operand's source, which is UTF-8.
    fn source(&self, name: &str) -> String {
        String::from_utf8(self.bytes(name)).expect("source is UTF-8")
    }

    fn hex(&self, name: &str) -> u64 {
        self.field(name).hex()
    }

    fn int(&self, name: &str) -> i64 {
        self.field(name).int()
    }

    fn list(&self, name: &str) -> &[Json] {
        self.field(name).list()
    }
}
