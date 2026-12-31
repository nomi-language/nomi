//! Every function of the crate answers what the Go one does, but for the
//! differences [`KNOWN`] lists.
//!
//! `TestRegexExport` (internal/stdstrings/regexexport_test.go) writes one JSON
//! object to a line, a call's arguments and what the Go code answered.
//! `cases/patterns.txt` holds a sample of them with none of the differences,
//! and `NOMI_REGEX_CASES` names another file to read instead.

use std::collections::BTreeMap;

use nomi_regex::Regex;

// The reader's numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_REGEX_CASES", "patterns.txt");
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
    let mut written = BTreeMap::new();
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
        let answers = answers(op, &case, &compiled.1);
        let known_as = KNOWN.iter().position(|one| one.is(op, &case, &answers));
        if let Some((why, line)) = json::corrected(line, answers) {
            if let Some(at) = known_as {
                known[at] += 1;
                continue;
            }
            count.1 += 1;
            failures.push(format!("line {}, {line:.300}\n  {why}", n + 1));
            written.insert(n, line);
        }
    }
    for (op, (cases, differ)) in &counts {
        println!("{op}: {cases} cases, {differ} differ");
    }
    let total: usize = counts.values().map(|count| count.0).sum();
    println!("{total} cases checked, {} differ", failures.len());
    for (one, count) in KNOWN.iter().zip(known) {
        println!("known difference, {count} cases: {}, {}", one.op, one.class);
        let is_whole = std::env::var_os("NOMI_REGEX_CASES").is_some();
        assert!(
            count > 0 || !is_whole,
            "no case differs so now: take it off the list"
        );
    }
    for op in OPS {
        assert!(counts.contains_key(*op), "the file has no {op} case");
    }
    if json::write("NOMI_REGEX_CASES", "patterns.txt", file, &written) {
        return;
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
    /// How the crate's error begins, and Go's whole one.
    ours: &'static str,
    go: &'static str,
}

impl Known {
    fn is(&self, op: &str, case: &Json, answers: &Answers) -> bool {
        let is_ours = |x: &(&str, Option<Json>)| {
            let given = x.1.as_ref().filter(|_| x.0 == "error");
            given.is_some_and(|x| text(x).starts_with(self.ours))
        };
        let is_go = |x| text(x) == self.go;
        op == self.op && case.get("error").is_some_and(is_go) && answers.iter().any(is_ours)
    }
}

const KNOWN: &[Known] = &[Known {
    op: "suffix_of",
    class: "asked again of a regex whose first answer was that Go cannot compile \
            its pattern with the end of the text after it: Go then reads a nil \
            pointer, and the crate gives the first answer again",
    ours: "regexp: Compile(",
    go: "runtime error: invalid memory address or nil pointer dereference",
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

/// The answers of a case, by the names of its fields.
type Answers = Vec<(&'static str, Option<Json>)>;

fn answers(op: &str, case: &Json, re: &Result<Regex, String>) -> Answers {
    if op == "compile" {
        let names = re.as_ref().ok();
        let names = names.map(|re| Json::of_list(re.group_names(), Json::of_text));
        let error = re.as_ref().err().map(Json::of_text);
        return vec![("error", error), ("names", names)];
    }
    let re = re.as_ref();
    let re = re.unwrap_or_else(|why| panic!("{case:.300}: its pattern does not compile: {why}"));
    let input = text(field(case, "text"));
    let input = input.as_str();
    let groups =
        |found: Vec<Option<&str>>| Json::of_list(found, |x| Json::of_list(x, Json::of_text));
    let answer = match op {
        "suffix_of" => {
            let found = re.suffix_of(input);
            let error = found.as_ref().err().map(Json::of_text);
            return vec![("error", error), ("answer", found.ok().map(Json::Bool))];
        }
        "contained_in" => Json::Bool(re.contained_in(input)),
        "prefix_of" => Json::Bool(re.prefix_of(input)),
        "find_in" => Json::of_list(re.find_in(input), Json::of_text),
        "find_all_in" => Json::of_list(re.find_all_in(input), Json::of_text),
        "split_in" => Json::of_list(re.split_in(input), Json::of_text),
        "replace_in" => Json::of_text(re.replace_in(input, &text(field(case, "template")))),
        "capture_groups" => Json::of_list(re.capture_groups(input), groups),
        "capture_groups_all" => Json::of_list(re.capture_groups_all(input), groups),
        _ => panic!("no answer of {op}"),
    };
    vec![("answer", Some(answer))]
}

fn field<'a>(case: &'a Json, name: &str) -> &'a Json {
    case.get(name)
        .unwrap_or_else(|| panic!("no {name} in {case:.200?}"))
}

fn text(value: &Json) -> String {
    String::from_utf8(value.bytes()).expect("a text is UTF-8")
}
