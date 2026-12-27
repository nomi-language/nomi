//! Every function of the crate answers what the Go one does, but for the
//! differences [`KNOWN`] lists.
//!
//! `NOMI_REGEX_CASES` names a file `TestRegexExport`
//! (internal/stdstrings/regexexport_test.go) wrote: one JSON object to a
//! line, a call's arguments and what the Go code answered. Without the
//! variable the test checks nothing and says so.

use std::collections::BTreeMap;

use nomi_regex::Regex;

// The reader's numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let Some(path) = std::env::var_os("NOMI_REGEX_CASES") else {
        println!("skipped: NOMI_REGEX_CASES names no file of cases");
        return;
    };
    let file = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    // A test's thread has 2 MiB of stack, and a pattern nested as deep as Go
    // allows takes up to 16 in a build that is not optimized.
    let checks = std::thread::Builder::new().stack_size(64 << 20);
    let done = checks.spawn(move || check_all(&file)).expect("a thread");
    if let Err(failure) = done.join() {
        std::panic::resume_unwind(failure);
    }
}

fn check_all(file: &str) {
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut known = vec![0; KNOWN.len()];
    // The cases of one pattern follow its compile.
    let mut compiled = (String::new(), Regex::compile(""));
    for (n, line) in file.lines().enumerate() {
        let case = json::parse(line);
        let op = field(&case, "op").string();
        let pattern = text(field(&case, "pattern"));
        if op == "compile" {
            let re = Regex::compile(&pattern);
            compiled = (pattern, re);
        } else {
            assert!(pattern == compiled.0, "line {}: not compiled", n + 1);
        }
        let count = counts.entry(op.to_string()).or_default();
        count.0 += 1;
        if let Err(why) = check(op, &case, &compiled.1) {
            if let Some(at) = KNOWN.iter().position(|one| one.is(op, &why)) {
                known[at] += 1;
                continue;
            }
            count.1 += 1;
            failures.push(format!(
                "line {}, {op} of {:.200?}: {why}",
                n + 1,
                compiled.0
            ));
        }
    }
    for (op, (cases, differ)) in &counts {
        println!("{op}: {cases} cases, {differ} differ");
    }
    let total: usize = counts.values().map(|count| count.0).sum();
    println!("{total} cases checked, {} differ", failures.len());
    for (one, count) in KNOWN.iter().zip(known) {
        println!("known difference, {count} cases: {}, {}", one.op, one.class);
        assert!(count > 0, "no case differs so now: take it off the list");
    }
    for op in OPS {
        assert!(counts.contains_key(*op), "the file has no {op} case");
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}

/// A difference from Go that is left as it is.
struct Known {
    op: &'static str,
    /// The calls that differ, and why.
    class: &'static str,
    /// How the crate's answer begins, and Go's whole one, as [`same`] shows
    /// them.
    ours: &'static str,
    go: &'static str,
}

impl Known {
    fn is(&self, op: &str, why: &str) -> bool {
        op == self.op
            && why.starts_with(self.ours)
            && why.ends_with(&format!(", and Go {}", self.go))
    }
}

const KNOWN: &[Known] = &[Known {
    op: "suffix_of",
    class: "asked again of a regex whose first answer was that Go cannot compile \
            its pattern with the end of the text after it: Go then reads a nil \
            pointer, and the crate gives the first answer again",
    ours: "Err(\"regexp: Compile(",
    go: "Err(\"runtime error: invalid memory address or nil pointer dereference\")",
}];

/// What the Go test writes cases of.
const OPS: &[&str] = &[
    "compile",
    "contained_in",
    "prefix_of",
    "suffix_of",
    "find_in",
    "find_all_in",
    "split_in",
    "replace_in",
    "capture_groups",
    "capture_groups_all",
];

fn check(op: &str, case: &Json, re: &Result<Regex, String>) -> Result<(), String> {
    let want_error = case.get("error").map(text);
    if op == "compile" {
        return match (re, want_error) {
            (Err(why), Some(want)) => same(why, &want),
            (Ok(re), None) => same(re.group_names(), &texts(field(case, "names"))[..]),
            (Ok(_), Some(want)) => Err(format!("compiles, and Go says {want:.300}")),
            (Err(why), None) => Err(format!("does not compile, and in Go it does: {why:.300}")),
        };
    }
    let re = re.as_ref().map_err(|_| "did not compile".to_string())?;
    let input = text(field(case, "text"));
    let input = input.as_str();
    if op == "suffix_of" {
        let want = match want_error {
            Some(why) => Err(why),
            None => Ok(field(case, "answer") == &Json::Bool(true)),
        };
        return same(&re.suffix_of(input), &want);
    }
    let answer = field(case, "answer");
    match op {
        "contained_in" => same(&Json::Bool(re.contained_in(input)), answer),
        "prefix_of" => same(&Json::Bool(re.prefix_of(input)), answer),
        "find_in" => same(&Vec::from_iter(re.find_in(input)), &refs(&texts(answer))),
        "find_all_in" => same(&re.find_all_in(input), &refs(&texts(answer))),
        "split_in" => same(&re.split_in(input), &refs(&texts(answer))),
        "replace_in" => {
            let template = text(field(case, "template"));
            same(&re.replace_in(input, &template), &text(answer))
                .map_err(|why| format!("{why}, with {template:?}"))
        }
        "capture_groups" => same(
            &owned(Vec::from_iter(re.capture_groups(input))),
            &matches(answer),
        ),
        "capture_groups_all" => same(&owned(re.capture_groups_all(input)), &matches(answer)),
        _ => panic!("no check of {op}"),
    }
    .map_err(|why| format!("on {input:.300?}: {why}"))
}

fn same<T: PartialEq + std::fmt::Debug + ?Sized>(got: &T, want: &T) -> Result<(), String> {
    if got == want {
        return Ok(());
    }
    Err(format!("{got:.300?}, and Go {want:.300?}"))
}

fn field<'a>(case: &'a Json, name: &str) -> &'a Json {
    case.get(name)
        .unwrap_or_else(|| panic!("no {name} in {case:.200?}"))
}

fn text(value: &Json) -> String {
    String::from_utf8(value.bytes()).expect("a text is UTF-8")
}

fn texts(value: &Json) -> Vec<String> {
    value.list().iter().map(text).collect()
}

fn refs(texts: &[String]) -> Vec<&str> {
    texts.iter().map(String::as_str).collect()
}

type Matches = Vec<Vec<Option<String>>>;

fn owned(found: Vec<Vec<Option<&str>>>) -> Matches {
    let group = |text: Option<&str>| text.map(str::to_string);
    let groups = |one: Vec<Option<&str>>| one.into_iter().map(group).collect();
    found.into_iter().map(groups).collect()
}

/// The groups of each match, a group a list of none or one.
fn matches(value: &Json) -> Matches {
    let group = |group: &Json| group.list().first().map(text);
    let groups = |one: &Json| one.list().iter().map(group).collect();
    value.list().iter().map(groups).collect()
}
