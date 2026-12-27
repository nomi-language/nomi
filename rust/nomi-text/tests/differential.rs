//! Every function of the crate answers what the Go runtime does.
//!
//! `NOMI_TEXT_CASES` names a file `TestTextExport` (rt/textexport_test.go)
//! wrote: one JSON object to a line, a call's arguments and what the Go code
//! answered. Without the variable the test checks nothing and says so.

use std::collections::BTreeMap;

use nomi_text::{codepoint, diff, grapheme, hash, literal};

#[test]
fn every_exported_case_agrees() {
    let Some(path) = std::env::var_os("NOMI_TEXT_CASES") else {
        println!("skipped: NOMI_TEXT_CASES names no file of cases");
        return;
    };
    let file = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut unanswered = 0;
    let mut failures = Vec::new();
    for (n, line) in file.lines().enumerate() {
        let case = Case(json::parse(line));
        let kind = CHECKS
            .iter()
            .find(|(kind, _)| *kind == case.string("kind"))
            .unwrap_or_else(|| panic!("line {}: no check of this kind: {line:.200}", n + 1));
        *counts.entry(kind.0).or_default() += 1;
        unanswered += usize::from(kind.0 == "text" && case.0.get("literal").is_none());
        if let Err(why) = kind.1(&case) {
            failures.push(format!("line {}, {}: {why}", n + 1, kind.0));
        }
    }
    let total: usize = counts.values().sum();
    println!(
        "{total} cases checked, {} differ: {counts:?}; {unanswered} texts have no literal, since the Go code panics on them",
        failures.len()
    );
    for (kind, _) in CHECKS {
        assert!(counts.contains_key(kind), "the file has no {kind} case");
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

type Outcome = Result<(), String>;
type Check = fn(&Case) -> Outcome;

/// The check of each kind of case the Go test writes.
const CHECKS: &[(&str, Check)] = &[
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

fn same<T: PartialEq + std::fmt::Debug>(what: &str, got: T, want: T) -> Outcome {
    if got == want {
        return Ok(());
    }
    Err(format!("{what}: {got:?}, and Go {want:?}"))
}

/// [`same`] of two texts, shown as text.
fn same_text(what: &str, got: &[u8], want: &[u8]) -> Outcome {
    if got == want {
        return Ok(());
    }
    let show = |s: &[u8]| s.escape_ascii().to_string();
    Err(format!("{what}: {}, and Go {}", show(got), show(want)))
}

/// 256 code points: each one's classifiers, whether its literal is itself in
/// quotes, and whether it is one cluster with each probe
/// (`codepointBlocks`).
fn block(case: &Case) -> Outcome {
    const CLASSES: [fn(char) -> bool; 11] = [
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
    let mut at = case.int("first");
    for run in case.list("runs").chunks_exact(2) {
        for _ in 0..run[1].int() {
            let mut got = 0;
            if let Some(c) = codepoint::from_int(at) {
                let quoted =
                    literal::string_literal(c.to_string().as_bytes()) == format!("\"{c}\"");
                let joined = PROBES.map(|(before, after)| {
                    grapheme::length(format!("{before}{c}{after}").as_bytes()) == 1
                });
                let bits = CLASSES.iter().map(|is| is(c)).chain([quoted]).chain(joined);
                got = bits
                    .enumerate()
                    .fold(0, |mask, (i, on)| mask | i64::from(on) << i);
            }
            same(&format!("the mask of U+{at:04X}"), got, run[0].int())?;
            at += 1;
        }
    }
    same("the end of the block", at, case.int("first") + 256)
}

fn clusters(case: &Case) -> Outcome {
    let s = case.bytes("text");
    let lens: Vec<i64> = grapheme::graphemes(&s).map(|c| c.len() as i64).collect();
    same(&format!("the clusters of {s:x?}"), lens, case.ints("lens"))
}

/// Everything about one string.
fn text(case: &Case) -> Outcome {
    let s = case.bytes("text");
    clusters(case)?;
    let points: Vec<i64> = codepoint::codepoints(&s)
        .map(|c| u32::from(c).into())
        .collect();
    same("codepoints", points, case.ints("points"))?;
    same("length", grapheme::length(&s) as i64, case.int("length"))?;
    same_text("reverse", &grapheme::reverse(&s), &case.bytes("reverse"))?;
    let index = grapheme::Index::new(&s);
    same("count", index.count() as i64, case.int("length"))?;
    for slice in case.list("slices") {
        let [lo, hi, want] = slice.list() else {
            return Err("a slice is not three values".to_string());
        };
        let (lo, hi, want) = (lo.hex() as i64, hi.hex() as i64, want.bytes());
        let what = format!("slice {lo} {hi} of {s:x?}");
        same_text(&what, grapheme::slice(&s, lo, hi), &want)?;
        same_text(&what, &s[index.range(&s, lo, hi)], &want)?;
    }
    let (quoted, body) = (
        literal::string_literal(&s),
        literal::string_literal_body(&s),
    );
    if case.0.get("literal").is_some() {
        same_text("literal", quoted.as_bytes(), &case.bytes("literal"))?;
        same_text("literal body", body.as_bytes(), &case.bytes("body"))?;
    }
    Ok(())
}

fn scalar(case: &Case) -> Outcome {
    let got = codepoint::from_int(case.hex("n") as i64);
    same("is a codepoint", got.is_some(), case.bool("ok"))?;
    got.map_or(Ok(()), |c| {
        same_text("text", c.to_string().as_bytes(), &case.bytes("text"))
    })
}

fn escape(case: &Case) -> Outcome {
    let byte = u8::try_from(case.int("byte")).map_err(|e| e.to_string())?;
    let got = literal::decode_escape(byte);
    same("is an escape", got.is_some(), case.bool("ok"))?;
    let got = got.map_or(0, u32::from);
    same("escape", i64::from(got), case.int("rune"))
}

fn unquote(case: &Case) -> Outcome {
    let text = case.bytes("text");
    let got = literal::unquote_string_literal(&text);
    let what = format!("unquote {}", text.escape_ascii());
    same(&what, got.is_some(), case.bool("ok"))?;
    same_text(&what, &got.unwrap_or_default(), &case.bytes("out"))
}

fn replay(case: &Case) -> Outcome {
    let got = diff::replay_header(&case.source("run"));
    same_text("header", got.as_bytes(), &case.bytes("header"))
}

fn diff(case: &Case) -> Outcome {
    let (actual_expr, expected_expr) = (case.source("actual_expr"), case.source("expected_expr"));
    let (actual, expected) = (case.bytes("actual"), case.bytes("expected"));
    let header = case.source("header");
    let shown = diff::StringDiff::new(&actual_expr, &actual, &expected_expr, &expected);
    same("is shown", shown.is_some(), case.bool("shown"))?;
    let d = diff::StringDiff {
        actual_expr: &actual_expr,
        actual: &actual,
        expected_expr: &expected_expr,
        expected: &expected,
        expected_line: usize::try_from(case.int("expected_line")).map_err(|e| e.to_string())?,
        header: &header,
    };
    let elided = d.elided_literal();
    same_text("elided", elided.as_bytes(), &case.bytes("elided"))?;
    for (what, indent, style) in [
        ("plain", "  ", diff::Style::PLAIN),
        ("color", "", diff::Style::COLOR),
    ] {
        let mut out = Vec::new();
        d.write(&mut out, indent, &style);
        same_text(what, &out, &case.bytes(what))?;
    }
    Ok(())
}

fn key(case: &Case) -> Outcome {
    let k = hash::HashKey::from_text(&case.bytes("seed"));
    let want: Vec<u64> = case.list("key").iter().map(Json::hex).collect();
    same("key", vec![k.sip0, k.sip1, k.mix0, k.mix1], want)
}

fn string_hash(case: &Case) -> Outcome {
    let k = hash::HashKey::from_text(&case.bytes("seed"));
    same("hash", k.string(&case.bytes("text")), case.hex("hash"))
}

fn mix(case: &Case) -> Outcome {
    let k = hash::HashKey::from_text(&case.bytes("seed"));
    let (a, b) = (case.hex("a"), case.hex("b"));
    same("mix", k.mix(a, b), case.hex("mix"))?;
    same("split_mix64", hash::split_mix64(a), case.hex("split"))?;
    same("int", hash::int(a as i64), case.hex("int"))
}

fn float(case: &Case) -> Outcome {
    let got = hash::float(f64::from_bits(case.hex("bits")));
    same("float", got, case.hex("hash"))
}

fn constants(case: &Case) -> Outcome {
    same("the tuple seed", hash::TUPLE_SEED, case.hex("tuple"))?;
    same("Unit's hash", hash::UNIT, case.hex("unit"))?;
    let seed = hash::TEST_SEED.as_bytes();
    same_text("the test seed", seed, &case.bytes("seed"))
}

use json::Json;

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

    fn ints(&self, name: &str) -> Vec<i64> {
        self.list(name).iter().map(Json::int).collect()
    }

    fn bool(&self, name: &str) -> bool {
        self.field(name) == &Json::Bool(true)
    }
}

/// As much of JSON as the file has: its strings are ASCII with no escapes,
/// and its numbers are integers. Anything else panics.
mod json {
    #[derive(Debug, PartialEq)]
    pub enum Json {
        Bool(bool),
        Int(i64),
        String(String),
        List(Vec<Json>),
        Object(Vec<(String, Json)>),
    }

    impl Json {
        pub fn get(&self, name: &str) -> Option<&Json> {
            let Json::Object(fields) = self else {
                panic!("not an object: {self:?}")
            };
            Some(&fields.iter().find(|(key, _)| key == name)?.1)
        }

        pub fn string(&self) -> &str {
            match self {
                Json::String(s) => s,
                _ => panic!("not a string: {self:?}"),
            }
        }

        pub fn int(&self) -> i64 {
            match self {
                Json::Int(n) => *n,
                _ => panic!("not an integer: {self:?}"),
            }
        }

        pub fn list(&self) -> &[Json] {
            match self {
                Json::List(items) => items,
                _ => panic!("not a list: {self:?}"),
            }
        }

        /// A string of 16 hexadecimal digits.
        pub fn hex(&self) -> u64 {
            u64::from_str_radix(self.string(), 16).expect("hexadecimal digits")
        }

        /// A string of base64, with its padding.
        pub fn bytes(&self) -> Vec<u8> {
            let mut out = Vec::new();
            for group in self.string().as_bytes().chunks(4) {
                let digits = group.iter().take_while(|&&b| b != b'=').count();
                let bits = group[..digits]
                    .iter()
                    .fold(0, |bits, &b| bits << 6 | sextet(b))
                    << (6 * (4 - digits));
                out.extend_from_slice(&u32::to_be_bytes(bits)[1..digits]);
            }
            out
        }
    }

    fn sextet(b: u8) -> u32 {
        u32::from(match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("not base64: {b:#x}"),
        })
    }

    pub fn parse(text: &str) -> Json {
        let mut rest = text;
        let value = value(&mut rest);
        assert!(rest.is_empty(), "text after the value: {rest:.100}");
        value
    }

    fn eat(rest: &mut &str, prefix: &str) -> bool {
        let after = rest.strip_prefix(prefix);
        *rest = after.unwrap_or(rest);
        after.is_some()
    }

    fn value(rest: &mut &str) -> Json {
        if eat(rest, "true") {
            Json::Bool(true)
        } else if eat(rest, "false") {
            Json::Bool(false)
        } else if rest.starts_with('"') {
            Json::String(string(rest))
        } else if eat(rest, "[") {
            Json::List(items(rest, "]", value))
        } else if eat(rest, "{") {
            Json::Object(items(rest, "}", |rest| {
                let name = string(rest);
                assert!(eat(rest, ":"), "no colon at {rest:.100}");
                (name, value(rest))
            }))
        } else {
            let end = rest
                .find(|c: char| c != '-' && !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let (digits, after) = rest.split_at(end);
            let n = digits
                .parse()
                .unwrap_or_else(|e| panic!("{e} at {rest:.100}"));
            *rest = after;
            Json::Int(n)
        }
    }

    fn string(rest: &mut &str) -> String {
        assert!(eat(rest, "\""), "no string at {rest:.100}");
        let (s, after) = rest.split_once('"').expect("a string ends");
        assert!(s.is_ascii() && !s.contains('\\'), "an escape in {s:.100}");
        *rest = after;
        s.to_string()
    }

    fn items<T>(rest: &mut &str, end: &str, item: impl Fn(&mut &str) -> T) -> Vec<T> {
        let mut out = Vec::new();
        while !eat(rest, end) {
            assert!(out.is_empty() || eat(rest, ","), "no comma at {rest:.100}");
            out.push(item(rest));
        }
        out
    }
}
