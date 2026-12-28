//! Every report reads as the Go runtime's does.
//!
//! `NOMI_REPORT_CASES` names a file `TestReportExport`
//! (rt/reportexport_test.go) wrote: one JSON object to a line, what happened
//! in a run and what the Go reporter printed for it. Without the variable the
//! test checks nothing and says so.

use std::collections::BTreeMap;

use nomi_report::*;

// The reader's hexadecimal numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let Some(path) = std::env::var_os("NOMI_REPORT_CASES") else {
        println!("skipped: NOMI_REPORT_CASES names no file of cases");
        return;
    };
    let file = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for (n, line) in file.lines().enumerate() {
        let case = json::parse(line);
        let (kind, check) = CHECKS
            .iter()
            .find(|(kind, _)| *kind == field(&case, "kind").string())
            .unwrap_or_else(|| panic!("line {}: no check of this kind: {line:.200}", n + 1));
        *counts.entry(kind).or_default() += 1;
        if let Err(why) = check(&case) {
            failures.push(format!("line {}, {kind}: {why}", n + 1));
        }
    }
    let total: usize = counts.values().sum();
    println!(
        "{total} cases checked, {} differ: {counts:?}",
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
type Check = fn(&Json) -> Outcome;

/// The check of each kind of case the Go test writes.
const CHECKS: &[(&str, Check)] = &[
    ("format", format),
    ("judge", judge),
    ("name_trap", name_trap),
    ("operand", operand),
    ("report", report),
    ("run", run),
    ("subtests", subtests),
];

fn same<T: PartialEq + std::fmt::Debug>(what: &str, got: T, want: T) -> Outcome {
    if got == want {
        return Ok(());
    }
    Err(format!("{what}: {got:?}, and Go {want:?}"))
}

/// Holds what `write` prints, and whether it answers that the run failed, to
/// the case's, with color off and on.
fn printed(case: &Json, write: impl Fn(&mut Vec<u8>, bool) -> bool) -> Outcome {
    for (name, color) in [("plain", false), ("color", true)] {
        let mut out = Vec::new();
        let failed = write(&mut out, color);
        let show = |s: &[u8]| s.escape_ascii().to_string();
        same(name, show(&out), show(&bytes(case, name)))?;
        same("failed", failed, flag(case, "failed"))?;
    }
    Ok(())
}

fn run(case: &Json) -> Outcome {
    let cases = list(case, "cases", test);
    let file = text(case, "file");
    printed(case, |out, color| {
        let mut reporter = Reporter::new(out, color);
        reporter.cases(&file, &cases);
        reporter.summary()
    })
}

fn report(case: &Json) -> Outcome {
    printed(case, |out, color| {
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

fn format(case: &Json) -> Outcome {
    let got = match failure(field(case, "failure")) {
        Some(Failure::Assertion(f)) => format_assertion_failure(&f),
        Some(Failure::EarlyReturn(f)) => format_early_return_failure(&f),
        other => panic!("no format of {other:?}"),
    };
    same("text", got, text(case, "text"))
}

fn judge(case: &Json) -> Outcome {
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
    same_failure(case, got)
}

fn same_failure(case: &Json, got: Option<AssertionFailure>) -> Outcome {
    let want = failure(field(case, "failure"));
    same(
        "failure",
        got.map(|f| Failure::Assertion(Box::new(f))),
        want,
    )
}

fn name_trap(case: &Json) -> Outcome {
    let (expr, trap) = (text(case, "expr"), text(case, "trap"));
    let got = subtest_name_trap_failure(field(case, "line").int(), &expr, &trap);
    same_failure(case, Some(got))
}

fn subtests(case: &Json) -> Outcome {
    let got = subtests_failure(
        field(case, "line").int(),
        &text(case, "expr"),
        size(case, "total"),
        list(case, "failed", subtest),
    );
    same_failure(case, got)
}

fn operand(case: &Json) -> Outcome {
    let mut rows = Vec::new();
    record_operand(
        &mut rows,
        &text(case, "expr"),
        &text(case, "value"),
        flag(case, "suppress"),
        flag(case, "literal"),
    );
    same("rows", rows, list(case, "rows", observed))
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
