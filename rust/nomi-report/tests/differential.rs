//! Every report reads as the Go runtime's does.
//!
//! `TestReportExport` (rt/reportexport_test.go) writes one JSON object to a
//! line, what happened in a run and what the Go reporter printed for it.
//! `cases/reports.txt` holds a sample of them, and `NOMI_REPORT_CASES` names
//! another file to read instead.

use std::collections::BTreeMap;

use nomi_report::*;

// The reader's hexadecimal numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_REPORT_CASES", "reports.txt");
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut written = BTreeMap::new();
    for (n, line) in file.lines().enumerate() {
        let case = json::parse(line);
        let (kind, answers) = KINDS
            .iter()
            .find(|(kind, _)| *kind == field(&case, "kind").string())
            .unwrap_or_else(|| panic!("line {}: no such kind: {line:.200}", n + 1));
        *counts.entry(kind).or_default() += 1;
        if let Some((why, line)) = json::corrected(line, answers(&case)) {
            failures.push(format!("line {}, {line:.300}\n  {why}", n + 1));
            written.insert(n, line);
        }
    }
    let total: usize = counts.values().sum();
    println!(
        "{total} cases checked, {} differ: {counts:?}",
        failures.len()
    );
    for (kind, _) in KINDS {
        assert!(counts.contains_key(kind), "the file has no {kind} case");
    }
    if json::write("NOMI_REPORT_CASES", "reports.txt", &file, &written) {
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
type Answering = fn(&Json) -> Answers;

/// What the crate answers for each kind of case the Go test writes.
const KINDS: &[(&str, Answering)] = &[
    ("format", format),
    ("judge", judge),
    ("name_trap", name_trap),
    ("operand", operand),
    ("report", report),
    ("run", run),
    ("subtests", subtests),
];

/// What `write` prints with color off and on, and whether it answers that the
/// run failed.
fn printed(write: impl Fn(&mut Vec<u8>, bool) -> bool) -> Answers {
    let [(plain, failed), (color, is_same)] = [false, true].map(|color| {
        let mut out = Vec::new();
        let failed = write(&mut out, color);
        (Json::Text(out), failed)
    });
    assert_eq!(
        failed, is_same,
        "whether it failed, without color and with it"
    );
    vec![
        ("plain", Some(plain)),
        ("color", Some(color)),
        ("failed", Some(Json::Bool(failed))),
    ]
}

fn run(case: &Json) -> Answers {
    let cases = list(case, "cases", test);
    let file = text(case, "file");
    printed(|out, color| {
        let mut reporter = Reporter::new(out, color);
        reporter.cases(&file, &cases);
        reporter.summary()
    })
}

fn report(case: &Json) -> Answers {
    printed(|out, color| {
        let mut reporter = Reporter::new(out, color);
        for call in field(case, "calls").list() {
            match field(call, "call").string() {
                "result" => {
                    let test = test(field(call, "case"));
                    let failure = test.failure.as_ref();
                    let count = CaseCount::new(test.rows, failure);
                    reporter.result(&test.name, failure, &test.output, count);
                }
                "unchanged" => {
                    let count = CaseCount::unchanged(size(call, "rows"));
                    reporter.result(&text(call, "name"), None, b"", count);
                }
                "blocked" => {
                    let reasons = list(call, "reasons", |reason| utf8(reason.bytes()));
                    reporter.blocked(&text(call, "name"), &reasons, &bytes(call, "output"));
                }
                "fail" => {
                    let why = text(call, "text");
                    let failure = match field(call, "as").string() {
                        "rendered" => LoadFailure::Rendered(why.as_bytes()),
                        "lines" => LoadFailure::Lines(&why),
                        _ => LoadFailure::Text(&why),
                    };
                    reporter.fail(&text(call, "name"), failure);
                }
                other => panic!("no call {other}"),
            }
        }
        reporter.summary()
    })
}

fn format(case: &Json) -> Answers {
    let got = match failure(field(case, "failure")) {
        Some(Failure::Assertion(f)) => format_assertion_failure(&f),
        Some(Failure::EarlyReturn(f)) => format_early_return_failure(&f),
        other => panic!("no format of {other:?}"),
    };
    vec![("text", Some(Json::of_text(got)))]
}

fn judge(case: &Json) -> Answers {
    let expr = text(case, "expr");
    let site = Site {
        line: field(case, "line").int(),
        keyword: match field(case, "keyword").string() {
            "assert" => Keyword::Assert,
            "refute" => Keyword::Refute,
            "check" => Keyword::Check,
            other => panic!("no keyword {other}"),
        },
        expr: &expr,
    };
    let (binding, values) = (binding(case), list(case, "values", observed));
    let got = match field(case, "subject").string() {
        "bool" => site.judge_bool(flag(case, "held"), binding, values),
        "shape" => (!site.holds(flag(case, "held")))
            .then(|| site.shape_failure(&text(case, "actual"), binding, values)),
        "pattern" => Some(site.failure(
            "pattern did not match",
            &text(case, "actual"),
            binding,
            values,
        )),
        "assertable" => {
            let answer = (!flag(case, "held")).then(|| AssertableDetails {
                reason: text(case, "reason"),
                actual: text(case, "actual"),
                expected: flag(case, "has_expected").then(|| text(case, "expected")),
                details: list(case, "details", detail),
            });
            site.judge_assertable(answer, binding, values)
        }
        other => panic!("no subject {other}"),
    };
    failed(got)
}

fn failed(got: Option<AssertionFailure>) -> Answers {
    let none = || object(vec![("type", Json::String("none".to_string()))]);
    vec![("failure", Some(got.map_or_else(none, |x| of_assertion(&x))))]
}

fn name_trap(case: &Json) -> Answers {
    let (expr, trap) = (text(case, "expr"), text(case, "trap"));
    let got = subtest_name_trap_failure(field(case, "line").int(), &expr, &trap);
    failed(Some(got))
}

fn subtests(case: &Json) -> Answers {
    let got = subtests_failure(
        field(case, "line").int(),
        &text(case, "expr"),
        size(case, "total"),
        list(case, "failed", subtest),
    );
    failed(got)
}

fn operand(case: &Json) -> Answers {
    let mut rows = Vec::new();
    record_operand(
        &mut rows,
        &text(case, "expr"),
        &text(case, "value"),
        flag(case, "suppress"),
        flag(case, "literal"),
    );
    vec![("rows", Some(Json::of_list(&rows, of_observed)))]
}

fn field<'a>(of: &'a Json, name: &str) -> &'a Json {
    of.get(name)
        .unwrap_or_else(|| panic!("no {name} in {of:?}"))
}

fn bytes(of: &Json, name: &str) -> Vec<u8> {
    field(of, name).bytes()
}

fn utf8(text: Vec<u8>) -> String {
    String::from_utf8(text).expect("only a test's output may be no UTF-8")
}

fn text(of: &Json, name: &str) -> String {
    utf8(bytes(of, name))
}

fn flag(of: &Json, name: &str) -> bool {
    field(of, name) == &Json::Bool(true)
}

fn size(of: &Json, name: &str) -> usize {
    usize::try_from(field(of, name).int()).expect("a count")
}

fn list<T>(of: &Json, name: &str, read: impl Fn(&Json) -> T) -> Vec<T> {
    field(of, name).list().iter().map(read).collect()
}

fn test(of: &Json) -> Case {
    Case {
        name: text(of, "name"),
        failure: failure(field(of, "failure")),
        output: bytes(of, "output"),
        rows: size(of, "rows"),
        blocked: None,
    }
}

fn failure(of: &Json) -> Option<Failure> {
    Some(match field(of, "type").string() {
        "none" => return None,
        "assertion" => Failure::Assertion(Box::new(assertion(of))),
        "early" => Failure::EarlyReturn(EarlyReturnFailure {
            line: field(of, "line").int(),
            expr: text(of, "expr"),
            value: text(of, "value"),
        }),
        "fault" => Failure::Fault(text(of, "text")),
        other => panic!("no failure {other}"),
    })
}

fn assertion(of: &Json) -> AssertionFailure {
    AssertionFailure {
        line: field(of, "line").int(),
        keyword: text(of, "keyword"),
        expr: text(of, "expr"),
        actual: text(of, "actual"),
        reason: text(of, "reason"),
        binding: binding(of),
        values: list(of, "values", observed),
        details: list(of, "details", detail),
        diff: list(of, "diff", diff).pop(),
        subtests: list(of, "subtests", subtest),
    }
}

fn binding(of: &Json) -> Option<Binding> {
    let read = |b: &Json| Binding {
        name: text(b, "name"),
        expr: text(b, "expr"),
        value: text(b, "value"),
        pipeline: list(b, "pipeline", stage),
    };
    list(of, "binding", read).pop()
}

fn stage(of: &Json) -> Stage {
    Stage {
        expr: text(of, "expr"),
        value: text(of, "value"),
    }
}

fn observed(of: &Json) -> Observed {
    Observed {
        expr: text(of, "expr"),
        value: text(of, "value"),
        pipeline: list(of, "pipeline", stage),
    }
}

fn detail(of: &Json) -> Detail {
    Detail {
        label: text(of, "label"),
        value: text(of, "value"),
    }
}

fn diff(of: &Json) -> Diff {
    Diff {
        actual_expr: text(of, "actual_expr"),
        actual: text(of, "actual"),
        expected_expr: text(of, "expected_expr"),
        expected: text(of, "expected"),
        expected_line: size(of, "expected_line"),
        header: text(of, "header"),
    }
}

fn subtest(of: &Json) -> SubtestFailure {
    SubtestFailure {
        row: text(of, "row"),
        failure: assertion(field(of, "failure")),
    }
}

fn object(fields: Vec<(&str, Json)>) -> Json {
    let fields = fields.into_iter().map(|(name, x)| (name.to_string(), x));
    Json::Object(fields.collect())
}

/// What [`assertion`] reads.
fn of_assertion(of: &AssertionFailure) -> Json {
    object(vec![
        ("actual", Json::of_text(&of.actual)),
        ("binding", Json::of_list(&of.binding, of_binding)),
        ("details", Json::of_list(&of.details, of_detail)),
        ("diff", Json::of_list(&of.diff, of_diff)),
        ("expr", Json::of_text(&of.expr)),
        ("keyword", Json::of_text(&of.keyword)),
        ("line", Json::Int(of.line)),
        ("reason", Json::of_text(&of.reason)),
        ("subtests", Json::of_list(&of.subtests, of_subtest)),
        ("type", Json::String("assertion".to_string())),
        ("values", Json::of_list(&of.values, of_observed)),
    ])
}

fn of_binding(of: &Binding) -> Json {
    object(vec![
        ("expr", Json::of_text(&of.expr)),
        ("name", Json::of_text(&of.name)),
        ("pipeline", Json::of_list(&of.pipeline, of_stage)),
        ("value", Json::of_text(&of.value)),
    ])
}

fn of_stage(of: &Stage) -> Json {
    object(vec![
        ("expr", Json::of_text(&of.expr)),
        ("value", Json::of_text(&of.value)),
    ])
}

fn of_observed(of: &Observed) -> Json {
    object(vec![
        ("expr", Json::of_text(&of.expr)),
        ("pipeline", Json::of_list(&of.pipeline, of_stage)),
        ("value", Json::of_text(&of.value)),
    ])
}

fn of_detail(of: &Detail) -> Json {
    object(vec![
        ("label", Json::of_text(&of.label)),
        ("value", Json::of_text(&of.value)),
    ])
}

fn of_diff(of: &Diff) -> Json {
    object(vec![
        ("actual", Json::of_text(&of.actual)),
        ("actual_expr", Json::of_text(&of.actual_expr)),
        ("expected", Json::of_text(&of.expected)),
        ("expected_expr", Json::of_text(&of.expected_expr)),
        ("expected_line", Json::Int(of.expected_line as i64)),
        ("header", Json::of_text(&of.header)),
    ])
}

fn of_subtest(of: &SubtestFailure) -> Json {
    object(vec![
        ("failure", of_assertion(&of.failure)),
        ("row", Json::of_text(&of.row)),
    ])
}
