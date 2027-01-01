//! A few whole reports, as a reader sees them. The differential test holds
//! the rest.

use nomi_report::*;

fn observed(expr: &str, value: &str) -> Observed {
    Observed {
        expr: expr.to_string(),
        value: value.to_string(),
        pipeline: Vec::new(),
    }
}

fn comparison(line: i64) -> AssertionFailure {
    let site = Site {
        line,
        keyword: Keyword::Assert,
        expr: "total == limit",
    };
    let mut rows = Vec::new();
    record_operand(&mut rows, "total", "4", true, false);
    record_operand(&mut rows, "limit", "5", true, false);
    record_operand(&mut rows, "1_000", "1000", true, true);
    site.judge_bool(false, None, rows)
        .expect("a False subject fails")
}

fn case(name: &str, failure: Option<Failure>, output: &str, rows: usize) -> Case {
    Case {
        name: name.to_string(),
        failure,
        output: output.as_bytes().to_vec(),
        rows,
        blocked: None,
    }
}

#[test]
fn a_run_with_each_ending() {
    let row = SubtestFailure {
        row: "2".to_string(),
        failure: comparison(9),
    };
    let table = subtests_failure(8, "cases", 3, vec![row]).expect("a row failed");
    let early = EarlyReturnFailure {
        line: 12,
        expr: "try parse(raw)".to_string(),
        value: "None".to_string(),
    };
    let cases = [
        case("passes", None, "one\n\ntwo\n", 0),
        case("passes rows", None, "", 1),
        case(
            "fails a row",
            Some(Failure::Assertion(Box::new(table))),
            "",
            3,
        ),
        case("ends early", Some(Failure::EarlyReturn(early)), "", 0),
        case(
            "traps",
            Some(Failure::Fault("line 4: no\nhelp: x".to_string())),
            "before",
            2,
        ),
    ];
    let mut out = Vec::new();
    let mut reporter = Reporter::new(&mut out, false);
    reporter.cases("a_test.nomi", &cases);
    assert!(reporter.summary());
    let want = "\
ok a_test.nomi :: passes
  one

  two
ok a_test.nomi :: passes rows (1 case)
FAIL a_test.nomi :: fails a row
  subtest 2: line 9: assertion failed
    assert total == limit
    values:
      total
        = 4
      limit
        = 5
  1 of 3 subtests failed
FAIL a_test.nomi :: ends early
  line 12: test returned early
    try parse(raw)
    returned:
      None
FAIL a_test.nomi :: traps
  before
  line 4: no
  help: x
test result: FAILED. 6 passed, 3 failed
";
    assert_eq!(String::from_utf8_lossy(&out), want);
}

/// The rows that failed in the table of a row's own test are under that row.
#[test]
fn a_table_in_a_row_of_a_table() {
    let failed = |row: &str, failure| SubtestFailure {
        row: row.to_string(),
        failure,
    };
    let inner = vec![failed("1", comparison(4)), failed("3", comparison(4))];
    let inner = subtests_failure(3, "limits", 3, inner).expect("a row failed");
    let rows = vec![failed("\"a\"", inner), failed("\"b\"", comparison(9))];
    let table = subtests_failure(8, "names", 5, rows).expect("a row failed");
    let want = "\
subtest \"a\": line 3: 2 of 3 subtests failed
  subtests limits
  subtest 1: line 4: assertion failed
    assert total == limit
    values:
      total
        = 4
      limit
        = 5
  subtest 3: line 4: assertion failed
    assert total == limit
    values:
      total
        = 4
      limit
        = 5
subtest \"b\": line 9: assertion failed
  assert total == limit
  values:
    total
      = 4
    limit
      = 5
2 of 5 subtests failed";
    assert_eq!(format_assertion_failure(&table), want);
}

#[test]
fn a_run_with_no_tests_passes() {
    let mut out = Vec::new();
    assert!(!Reporter::new(&mut out, false).summary());
    assert_eq!(out, b"test result: ok. 0 passed, 0 failed\n");
}

#[test]
fn a_blocked_and_an_unchanged_test_are_counted_apart() {
    let mut out = Vec::new();
    let mut reporter = Reporter::new(&mut out, false);
    reporter.result("adds", None, b"", CaseCount::unchanged(9));
    reporter.blocked("draws", &["a.nomi:1:2: no\nhelp: y".to_string()], b"");
    assert!(reporter.summary());
    let want = "\
ok adds (9 cases, unchanged)
BLOCKED draws a.nomi:1:2: no
  help: y
test result: BLOCKED. 9 passed, 0 failed, 1 blocked; 0 ran, 9 unchanged
";
    assert_eq!(String::from_utf8_lossy(&out), want);
}

/// Every part of an assertion's report, in the order they are written: the
/// operand the diff shows and the function that names itself have no row.
#[test]
fn every_part_of_an_assertion() {
    let stage = |expr: &str, value: &str| Stage {
        expr: expr.to_string(),
        value: value.to_string(),
    };
    let pipeline = vec![stage("seed", "0"), stage("seed\n|> util.grow()", "1")];
    let binding = Binding {
        name: "subject".to_string(),
        expr: "seed\n|> util.grow()".to_string(),
        value: "1".to_string(),
        pipeline: pipeline.clone(),
    };
    let piped = Observed {
        pipeline,
        ..observed("subject", "1")
    };
    let rows = vec![
        piped,
        observed("text", r#""a\nb  \n""#),
        observed("util.grow", &function_row_text("grow")),
        observed("grow", &function_row_text("double")),
    ];
    let site = Site {
        line: 7,
        keyword: Keyword::Check,
        expr: "subject",
    };
    let answer = AssertableDetails {
        reason: "not equal".to_string(),
        actual: "a\nb".to_string(),
        expected: Some("a\nc".to_string()),
        details: vec![Detail {
            label: "at".to_string(),
            value: "line 2".to_string(),
        }],
    };
    let failure = site
        .judge_assertable(Some(answer), Some(binding), rows)
        .expect("an answer fails a check");
    let want = "\
line 7: not equal
  check subject
  defined as:
    seed
    |> util.grow()
  pipeline values:
    seed
      = 0
    seed
    |> util.grow()
      = 1
  values:
    grow
      = <func: double>
  pipeline values:
    seed
      = 0
    |> util.grow()
      = 1
  expected (-) and actual (+) differ

        │ a
      - │ c
      + │ b
  details:
    at
      = line 2";
    assert_eq!(format_assertion_failure(&failure), want);
}
