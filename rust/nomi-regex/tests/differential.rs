//! Every function of the crate answers what the committed cases say.
//!
//! Each line of `cases/patterns.txt` is one JSON object: a call's arguments and
//! its answer.

use std::collections::BTreeMap;

use nomi_regex::Regex;

// The reader's numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
use json::Json;

#[test]
fn every_case_agrees() {
    let file = json::cases("patterns.txt");
    // A test's thread has 2 MiB of stack, and a pattern nested as deep as is
    // allowed takes up to 16 in a build that is not optimized.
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
        if let Some((why, line)) = json::corrected(line, answers) {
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
    for op in OPS {
        assert!(counts.contains_key(*op), "the file has no {op} case");
    }
    if json::write("patterns.txt", file, &written) {
        return;
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}

/// What there are cases of.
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

/// A group is left out of a match only by what is around it.
#[test]
fn a_group_says_whether_a_match_can_lack_it() {
    let of = |pattern: &str| {
        let groups = nomi_regex::groups(pattern)?;
        let one = |x: nomi_regex::Group| format!("{}{}", x.name, if x.optional { "?" } else { "" });
        Some(groups.into_iter().map(one).collect::<Vec<_>>().join(" "))
    };
    for (pattern, want) in [
        (r"\((\d+)-(?P<unit>\w+)?", " unit?"),
        ("(?<a>x(?<b>y)|z)(?:(?<c>w))*", "a b? c?"),
        ("(?<a>(?<b>x)){0,2}(?<c>y)+(?<d>z){2,}", "a? b? c d"),
        (r"[(](?i)\Q(\E(?<a>x*)", "a"),
        ("(?<a>x)|(?<a>y)", "a? a?"),
        ("x", ""),
    ] {
        assert_eq!(of(pattern).as_deref(), Some(want), "{pattern}");
    }
    assert_eq!(of("("), None);
}
