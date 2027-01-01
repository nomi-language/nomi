use nomi_image::{ArithOp, AssertKeyword, IterDomain, IterOp, SymbolId, Temp, ValShape};

use super::*;
use crate::concurrency::tests::say;
use crate::testing::{utf8, Body, Build};

/// The report of a program's tests.
fn report(b: Build) -> String {
    let run = run_tests(&[image(whole(b))], None, 100_000, Clock::Virtual).ran;
    let printed = utf8(run.output.stdout);
    let status = i32::from(printed.contains("FAIL"));
    assert_eq!(run.outcome, Outcome::Exited(status), "{printed}");
    assert_eq!(run.output.stderr, b"");
    printed
}

fn image(unit: Unit) -> TestFile {
    TestFile::Image(unit)
}

fn whole(b: Build) -> Unit {
    Unit {
        program: b.program(),
        main: false,
        label: String::new(),
        files: FileSystem::disk(None),
        display: None,
        stopper: Stopper::default(),
    }
}

/// The report of one test, "t", whose body stands from line 5.
fn tested(mut b: Build, body: impl FnOnce(&mut Body<'_>)) -> String {
    let t = b.symbol("t");
    b.func(t, 0, false, |f| {
        f.line = 5;
        body(f);
        f.unit();
    });
    b.test("t", t, None);
    report(b)
}

/// The report of a run in which the one test failed so.
fn failed(lines: &str) -> String {
    format!("FAIL t\n{lines}test result: FAILED. 0 passed, 1 failed\n")
}

const PASSED: &str = "ok t\ntest result: ok. 1 passed, 0 failed\n";

#[test]
fn a_bool_shows_its_operands() {
    let test = |keyword, a: i64, b: i64| {
        tested(Build::new(), |f| {
            let (a, b) = (f.int(a), f.int(b));
            f.observe(a, "a");
            // A literal says its value itself.
            f.observe(b, "2");
            let same = f.equal(ValShape::Int, a, b);
            f.assert(keyword, same, "a == 2");
        })
    };
    assert_eq!(test(AssertKeyword::Assert, 2, 2), PASSED);
    assert_eq!(test(AssertKeyword::Refute, 1, 2), PASSED);
    assert_eq!(
        test(AssertKeyword::Assert, 1, 2),
        failed(
            "  line 5: assertion failed\n    assert a == 2\n    values:\n      a\n        = 1\n"
        )
    );
    assert_eq!(
        test(AssertKeyword::Refute, 2, 2),
        failed("  line 5: refute failed\n    refute a == 2\n    values:\n      a\n        = 2\n")
    );
}

#[test]
fn an_option_or_a_result_holds_by_its_shape() {
    let test = |keyword, present: bool| {
        tested(Build::new(), |f| {
            let text = f.text("x");
            let some = f.option(present.then_some(text));
            f.assert(keyword, some, "found");
            let result = f.intrinsic("Option.to_result", &[some, text]);
            f.line = 6;
            f.assert(keyword, result, "result");
        })
    };
    assert_eq!(test(AssertKeyword::Assert, true), PASSED);
    assert_eq!(test(AssertKeyword::Refute, false), PASSED);
    assert_eq!(
        test(AssertKeyword::Assert, false),
        failed("  line 5: assertion failed\n    assert found\n    actual: None\n")
    );
    assert_eq!(
        test(AssertKeyword::Refute, true),
        failed("  line 5: refute failed\n    refute found\n    actual: Some(\"x\")\n")
    );
}

#[test]
fn a_pattern_that_does_not_match_shows_the_value_and_its_binding() {
    let out = tested(Build::new(), |f| {
        let (one, two) = (f.int(1), f.int(2));
        let xs = f.list(&[one, two]);
        f.observe(one, "dropped");
        let binding = f.binding("xs", "numbers()", xs);
        f.assert(AssertKeyword::Assert, xs, "[x] = xs");
        f.adjust(|a| {
            a.mismatch = true;
            a.binding = Some(binding);
        });
    });
    assert_eq!(
        out,
        failed(
            "  line 5: pattern did not match\n    assert [x] = xs\n    defined as:\n      \
             numbers()\n    actual: [1, 2]\n"
        )
    );
}

#[test]
fn an_assertable_says_why_it_failed() {
    let test = |fails: bool, keyword| {
        let mut b = Build::new();
        let [money, details, detail] = [
            "m.Money",
            "assertions.AssertionDetails",
            "assertions.AssertionDetail",
        ]
        .map(|n| b.symbol(n));
        tested(b, |f| {
            let subject = f.structure(money, &[], &[]);
            let [reason, actual, label, value] =
                ["too little", "1", "owed", "2"].map(|t| f.text(t));
            let actual = f.option(Some(actual));
            let expected = f.option(None);
            let row = f.structure(detail, &["label", "value"], &[label, value]);
            let rows = f.list(&[row]);
            let details = f.structure(
                details,
                &["reason", "actual", "expected", "details"],
                &[reason, actual, expected, rows],
            );
            let answer = f.option(fails.then_some(details));
            f.assert(keyword, subject, "paid");
            f.adjust(|a| a.answer = answer);
        })
    };
    assert_eq!(test(false, AssertKeyword::Assert), PASSED);
    assert_eq!(test(true, AssertKeyword::Refute), PASSED);
    assert_eq!(
        test(true, AssertKeyword::Assert),
        failed(
            "  line 5: too little\n    assert paid\n    details:\n      owed\n        = 2\n    \
             actual: 1\n"
        )
    );
}

/// `out == """a c"""`, over two lines, where `out` holds "a" and "b".
fn compared(f: &mut Body<'_>) {
    let (got, want) = (f.text("a\nb"), f.text("a\nc"));
    f.observe(got, "out");
    f.observe_block(want, "\"\"\"\na\nc\n\"\"\"", 8, ["out == ", ""]);
    let same = f.equal(ValShape::String, got, want);
    f.assert(
        AssertKeyword::Assert,
        same,
        "out == \"\"\"\n    a\n    c\n    \"\"\"",
    );
}

#[test]
fn two_strings_of_several_lines_show_their_diff() {
    let out = tested(Build::new(), compared);
    let want = "  line 5: assertion failed\n    assert out == \"\"\" lines 6-7 \"\"\"\n";
    assert!(out.contains(want), "{out}");
    assert!(out.contains("7 - │ c\n"), "{out}");
    assert!(out.contains("+ │ b\n"), "{out}");
    assert!(!out.contains("values:"), "{out}");
}

#[test]
fn a_functions_failed_assertion_is_what_it_returns() {
    let mut b = Build::new();
    let helper = b.symbol("helper");
    b.func(helper, 0, false, |f| {
        f.line = 9;
        compared(f);
        let never = f.unreachable("after a failed assertion");
        f.ret(never);
    });
    let out = tested(b, |f| {
        let failed = f.call(helper, &[]);
        let text = f.text("held");
        f.intrinsic("io.print", &[text]);
        f.attempt(failed, "helper()");
    });
    // The value a program holds has the rows and no diff.
    assert!(out.contains("held\n"), "{out}");
    assert!(out.contains("  line 9: assertion failed\n"), "{out}");
    assert!(out.contains("out\n        = \"a\\nb\"\n"), "{out}");
}

#[test]
fn a_check_answers_its_failure_as_a_value() {
    let out = tested(Build::new(), |f| {
        for n in [2, 1] {
            let (n, two) = (f.int(n), f.int(2));
            let same = f.equal(ValShape::Int, n, two);
            f.stage(n, "n");
            f.stage(same, "n |> same");
            let checked = f.assert(AssertKeyword::Check, same, "n |> same");
            f.assert(AssertKeyword::Assert, checked, "checked");
        }
    });
    assert!(out.contains("reason: \"check failed\""), "{out}");
    let out = tested(Build::new(), |f| {
        let no = f.bool(false);
        f.stage(no, "no");
        let checked = f.assert(AssertKeyword::Check, no, "no");
        let failure = f.proj(nomi_image::ProjKind::Payload, checked, "", 0);
        let text = f.intrinsic("assertions.AssertionFailure.format", &[failure]);
        f.intrinsic("io.print", &[text]);
        f.attempt(checked, "testing.check(no)");
    });
    assert_eq!(out.matches("line 5: check failed").count(), 2, "{out}");
}

#[test]
fn a_try_ends_a_test_and_shows_what_it_returned() {
    let out = tested(Build::new(), |f| {
        let text = f.text("no");
        let err = f.err(text);
        f.attempt(err, "load()");
    });
    assert_eq!(
        out,
        failed("  line 5: test returned early\n    load()\n    returned:\n      Err(\"no\")\n")
    );
}

/// A trap ends its own test, whose output is shown under it.
#[test]
fn a_trap_fails_its_test_and_the_next_one_runs() {
    let mut b = Build::new();
    let [a, z] = ["a", "z"].map(|n| b.symbol(n));
    b.func(a, 0, false, |f| {
        let text = f.text("printed");
        f.intrinsic("io.print", &[text]);
        f.line = 7;
        f.unreachable("no");
        f.unit();
    });
    b.func(z, 0, false, |f| f.unit());
    b.test("a", a, None);
    b.test("z", z, None);
    assert_eq!(
        report(b),
        "FAIL a\n  printed\n  line 7: unreachable: no\nok z\n\
         test result: FAILED. 1 passed, 1 failed\n"
    );
}

/// `row(n)`: asserts that n is less than 3, after `extra`. `rows` answers
/// 1, 2, 3 and 4.
fn table(b: &mut Build, extra: impl FnOnce(&mut Body<'_>)) -> SymbolId {
    let row = b.symbol("row");
    b.func(row, 1, false, |f| {
        f.line = 8;
        extra(f);
        let three = f.int(3);
        let small = f.less(Temp(1), three);
        f.observe(Temp(1), "n");
        f.assert(AssertKeyword::Assert, small, "n < 3");
        f.unit();
    });
    row
}

fn rows(f: &mut Body<'_>) -> Temp {
    let rows = [1, 2, 3, 4].map(|n| f.int(n));
    let rows = f.list(&rows);
    f.iter(IterOp::View, IterDomain::List, &[rows])
}

const ROW_3: &str = "line 8: assertion failed";

#[test]
fn a_table_reports_each_row_that_failed() {
    let mut b = Build::new();
    let row = table(&mut b, |_| {});
    let out = tested(b, |f| {
        let rows = rows(f);
        let row = f.function(row, false, &[]);
        f.subtests(rows, row, None);
        f.unreachable("after a table that failed");
    });
    assert!(out.contains("\n  2 of 4 subtests failed\n"), "{out}");
    assert_eq!(out.matches(ROW_3).count(), 2, "{out}");
    assert!(!out.contains("after a table"), "{out}");
    assert!(out.ends_with("2 passed, 2 failed\n"), "{out}");
}

/// `name(n)`: "row n", or a trap at line 12 for the row 2.
fn names(b: &mut Build) -> SymbolId {
    let name = b.symbol("name");
    b.func(name, 1, false, |f| {
        f.line = 12;
        let two = f.int(2);
        let second = f.equal(ValShape::Int, Temp(1), two);
        let more = f.branch(second);
        let never = f.unreachable("no name");
        f.ret(never);
        f.otherwise(more);
        let (text, n) = (f.text("row "), f.display(Temp(1), &[]));
        let name = f.concat(&[text, n]);
        f.ret(name);
    });
    name
}

#[test]
fn a_row_goes_by_its_name_and_one_whose_name_traps_does_not_run() {
    let mut b = Build::new();
    let row = table(&mut b, |f| {
        let n = f.display(Temp(1), &[]);
        f.intrinsic("io.print", &[n]);
    });
    let name = names(&mut b);
    let out = tested(b, |f| {
        let rows = rows(f);
        let [row, name] = [row, name].map(|s| f.function(s, false, &[]));
        f.subtests(rows, row, Some(name));
    });
    assert!(out.contains("3 of 4 subtests failed"), "{out}");
    assert!(out.contains("\"row 3\""), "{out}");
    assert!(
        out.contains("line 5: its name trapped: line 12: unreachable: no name"),
        "{out}"
    );
    assert!(out.contains("  1\n  3\n  4\n"), "{out}");
}

#[test]
fn a_row_that_traps_or_returns_early_ends_the_table() {
    let test = |traps: bool| {
        let mut b = Build::new();
        let row = table(&mut b, |f| {
            let two = f.int(2);
            let second = f.equal(ValShape::Int, Temp(1), two);
            let more = f.branch(second);
            if traps {
                f.unreachable("row 2");
            } else {
                let none = f.option(None);
                f.attempt(none, "none");
            }
            f.unit();
            f.otherwise(more);
        });
        tested(b, |f| {
            let rows = rows(f);
            let row = f.function(row, false, &[]);
            f.subtests(rows, row, None);
        })
    };
    // The row that passed counts, and so does what ended the table.
    let trap = test(true);
    assert!(trap.contains("line 8: unreachable: row 2"), "{trap}");
    assert!(trap.ends_with("1 passed, 1 failed\n"), "{trap}");
    let early = test(false);
    assert!(early.contains("  line 8: test returned early\n"), "{early}");
    assert!(early.contains("returned:\n      None\n"), "{early}");
}

#[test]
fn a_table_in_a_function_is_what_the_function_returns() {
    let mut b = Build::new();
    let row = table(&mut b, |_| {});
    let all = b.symbol("all");
    b.func(all, 0, false, |f| {
        let rows = rows(f);
        let row = f.function(row, false, &[]);
        f.line = 20;
        f.subtests(rows, row, None);
        let unit = f.temp();
        f.ret(unit);
    });
    let out = tested(b, |f| {
        let result = f.call(all, &[]);
        f.attempt(result, "all()");
    });
    assert!(out.contains("\n  2 of 4 subtests failed\n"), "{out}");
    assert_eq!(out.matches(ROW_3).count(), 2, "{out}");
}

#[test]
fn the_rows_of_a_table_inside_a_row_are_part_of_it() {
    let mut b = Build::new();
    let [inner, outer] = ["inner", "outer"].map(|n| b.symbol(n));
    b.func(inner, 1, false, |f| f.unit());
    b.func(outer, 1, false, |f| {
        let rows = rows(f);
        let inner = f.function(inner, false, &[]);
        f.subtests(rows, inner, None);
        f.unit();
    });
    let out = tested(b, |f| {
        let rows = rows(f);
        let outer = f.function(outer, false, &[]);
        f.subtests(rows, outer, None);
    });
    assert_eq!(out, "ok t (4 cases)\ntest result: ok. 4 passed, 0 failed\n");
}

/// Two tests that a boot starts, which defers "first" and then "second". The
/// boot answers an app whose name is "app" when `starts`.
fn booted(starts: bool, cleanup_fails: bool, body: impl Fn(&mut Body<'_>)) -> String {
    let mut b = Build::new();
    let [app, boot, startup, close, one, two] =
        ["m.App", "boot", "startup", "close", "one", "two"].map(|n| b.symbol(n));
    b.func(close, 1, false, |f| {
        f.line = 3;
        f.intrinsic("io.print", &[Temp(1)]);
        if cleanup_fails {
            f.unreachable("closed");
        }
        f.unit();
    });
    b.func(startup, 0, false, |f| {
        let given = f.text("app");
        let given = f.intrinsic("startup.read", &[given]);
        f.ret(given);
    });
    b.func(boot, 1, false, |f| {
        for (id, line, text) in [(1, 6, "first"), (2, 7, "second")] {
            f.line = line;
            let text = f.text(text);
            f.defer(id, false, close, &[text]);
        }
        let app = f.structure(app, &["name"], &[Temp(1)]);
        let answer = if starts { f.ok(app) } else { f.err(app) };
        f.ret(answer);
    });
    for (name, sym) in [("one", one), ("two", two)] {
        b.func(sym, 0, false, |f| {
            f.line = 9;
            body(f);
            f.unit();
        });
        b.test(name, sym, Some([boot, startup]));
    }
    report(b)
}

#[test]
fn a_boot_runs_for_each_test_and_its_cleanup_last_first() {
    let out = booted(true, false, |f| {
        let name = f.app_field("$name");
        f.intrinsic("io.print", &[name]);
        let other = f.text("replaced");
        f.replace("$name", other);
        let no = f.bool(false);
        f.assert(AssertKeyword::Assert, no, "no");
    });
    let output = "  app\n  second\n  first\n  line 9: assertion failed\n";
    assert_eq!(out.matches(output).count(), 2, "{out}");
}

#[test]
fn a_boot_that_answers_an_err_ends_the_test_before_its_body() {
    let out = booted(false, false, |f| {
        f.unreachable("the body runs");
    });
    let want = "  line 2: test returned early\n";
    assert_eq!(out.matches(want).count(), 2, "{out}");
    assert!(
        out.contains("returned:\n      Err(App{name: \"app\"})"),
        "{out}"
    );
    assert!(out.contains("  second\n  first\n"), "{out}");
}

#[test]
fn a_cleanup_that_fails_fails_a_test_that_passed() {
    let cleanup = "line 7: deferred cleanup failed: line 3: unreachable: closed; \
                   cleanup error: line 6: deferred cleanup failed: line 3: unreachable: closed";
    let passed = booted(true, true, |_| {});
    assert!(passed.contains(&format!("  {cleanup}\n")), "{passed}");
    let trapped = booted(true, true, |f| {
        f.unreachable("body");
    });
    let both = format!("  line 9: unreachable: body; cleanup: {cleanup}\n");
    assert!(trapped.contains(&both), "{trapped}");
    let failed = booted(true, true, |f| {
        let no = f.bool(false);
        f.assert(AssertKeyword::Assert, no, "no");
    });
    assert!(failed.contains("line 9: assertion failed"), "{failed}");
    assert!(!failed.contains("cleanup"), "{failed}");
}

#[test]
fn what_a_test_deferred_runs_when_an_assertion_ends_it() {
    let mut b = Build::new();
    let say = b.symbol("say");
    b.func(say, 1, false, |f| {
        f.intrinsic("io.print", &[Temp(1)]);
        f.unit();
    });
    let out = tested(b, |f| {
        let texts = ["last", "on error"].map(|t| f.text(t));
        f.defer(1, false, say, &[texts[0]]);
        f.defer(2, true, say, &[texts[1]]);
        let no = f.bool(false);
        f.assert(AssertKeyword::Assert, no, "no");
    });
    assert!(out.contains("  on error\n  last\n"), "{out}");
    assert!(out.contains("line 5: assertion failed"), "{out}");
}

#[test]
fn a_row_reads_by_the_programs_own_debug_and_names_a_function() {
    let mut b = Build::new();
    let [tag, inspect, double] = ["m.Tag", "inspect", "m.double"].map(|n| b.symbol(n));
    b.func(inspect, 1, false, |f| {
        let text = f.text("<tag>");
        f.ret(text);
    });
    b.debugs(tag, inspect);
    b.func(double, 1, false, |f| {
        let sum = f.arith(ArithOp::Add, Temp(1), Temp(1));
        f.ret(sum);
    });
    let out = tested(b, |f| {
        let tag = f.structure(tag, &[], &[]);
        let double = f.function(double, false, &[]);
        let both = f.list(&[tag, double]);
        f.observe(both, "both");
        let no = f.bool(false);
        f.assert(AssertKeyword::Assert, no, "no");
    });
    assert!(
        out.contains("both\n        = [<tag>, <func: double>]\n"),
        "{out}"
    );
}

/// Two tests, of which the first does what `bad` does before "after". A boot
/// starts each, and defers "closed".
fn blocked(clock: Clock, bad: impl Fn(&mut Body<'_>)) -> Tested {
    let mut b = Build::new();
    let [app, boot, startup, close, one, two] =
        ["m.App", "boot", "startup", "close", "one", "two"].map(|n| b.symbol(n));
    b.func(close, 0, false, |f| {
        say(f, "closed");
        f.unit();
    });
    b.func(startup, 0, false, |f| f.unit());
    b.func(boot, 1, false, |f| {
        f.defer(1, false, close, &[]);
        let app = f.structure(app, &[], &[]);
        let ok = f.ok(app);
        f.ret(ok);
    });
    b.func(one, 0, false, |f| {
        say(f, "before");
        bad(f);
        say(f, "after");
        f.unit();
    });
    b.func(two, 0, false, |f| f.unit());
    b.test("one", one, Some([boot, startup]));
    b.test("two", two, Some([boot, startup]));
    run_tests(&[image(whole(b))], None, 1000, clock)
}

#[test]
fn a_test_the_engine_cannot_run_is_blocked_and_the_next_one_runs() {
    for clock in [Clock::Virtual, Clock::Real] {
        let run = blocked(clock, |f| {
            f.intrinsic("no.such", &[]);
        });
        assert_eq!(run.blocked.as_deref(), Some("host no.such"));
        assert_eq!(run.ran.outcome, Outcome::Exited(1));
        let want = "BLOCKED one unsupported: host no.such\n  before\n  closed\nok two\n  closed\n\
                    test result: BLOCKED. 1 passed, 0 failed, 1 blocked\n";
        assert_eq!(utf8(run.ran.output.stdout), want);
    }
}

/// A program may write bytes that are no text, and a report holds them as they
/// are.
#[test]
fn a_test_may_print_what_is_not_utf_8() {
    let mut b = Build::new();
    let t = b.symbol("t");
    b.func(t, 0, false, |f| {
        let text = f.text("é");
        let octets = f.intrinsic("strings.String.to_bytes", &[text]);
        let [from, to] = [0, 1].map(|at| f.int(at));
        let half = f.intrinsic("bytes.Bytes.slice", &[octets, from, to]);
        let output = f.intrinsic("io.standard_output", &[]);
        f.intrinsic("io.Writer.write", &[output, half]);
        f.unit();
    });
    b.test("t", t, None);
    let run = run_tests(&[image(whole(b))], None, 1000, Clock::Virtual).ran;
    assert_eq!(run.outcome, Outcome::Exited(0));
    let want = b"ok t\n  \xc3\ntest result: ok. 1 passed, 0 failed\n";
    assert_eq!(run.output.stdout, want);
}

#[test]
fn one_report_covers_every_image_and_follows_what_main_printed() {
    let unit = |name: &str, main: bool| {
        let mut b = Build::new();
        let [start, t] = ["main", "t"].map(|n| b.symbol(n));
        b.func(start, 0, false, |f| {
            let text = f.text("main ran");
            f.intrinsic("io.print", &[text]);
            f.unit();
        });
        b.func(t, 0, false, |f| f.unit());
        b.test(name, t, None);
        Unit {
            program: b.program(),
            main,
            label: String::new(),
            files: FileSystem::disk(None),
            display: None,
            stopper: Stopper::default(),
        }
    };
    let run = run_tests(
        &[unit("a", true), unit("b", false)].map(image),
        None,
        1000,
        Clock::Virtual,
    )
    .ran;
    assert_eq!(run.outcome, Outcome::Exited(0));
    let want = "main ran\nok a\nok b\ntest result: ok. 2 passed, 0 failed\n";
    assert_eq!(utf8(run.output.stdout), want);
}

#[test]
fn an_image_with_no_test_has_no_report() {
    let run = run_tests(&[image(whole(Build::new()))], None, 1000, Clock::Virtual).ran;
    let what = "the image holds no test".to_owned();
    assert_eq!(run.outcome, Outcome::MachineError(what));
}

#[test]
fn a_report_names_each_images_file_and_has_those_that_did_not_load() {
    let unit = |label: &str| {
        let mut b = Build::new();
        let t = b.symbol("t");
        b.func(t, 0, false, |f| f.unit());
        b.test("t", t, None);
        Unit {
            label: label.to_owned(),
            ..whole(b)
        }
    };
    let [a, c] = ["a_test.nomi", "c_test.nomi"].map(|label| image(unit(label)));
    let failed = TestFile::Failed(b"FAIL b_test.nomi: no\n".to_vec());
    let run = run_tests(&[a, failed, c], None, 1000, Clock::Virtual).ran;
    let want = "ok a_test.nomi :: t\nFAIL b_test.nomi: no\nok c_test.nomi :: t\n\
                test result: FAILED. 2 passed, 1 failed\n";
    assert_eq!(utf8(run.output.stdout), want);
}

/// One that waits and one that computes. The test after it is over in time.
#[test]
fn a_test_that_runs_past_its_limit_fails_and_says_where_it_was() {
    for waits in [true, false] {
        let mut b = Build::new();
        let [quick, slow] = ["quick", "slow"].map(|n| b.symbol(n));
        b.func(quick, 0, false, |f| f.unit());
        b.func(slow, 0, false, |f| {
            if waits {
                let hour = f.int(3_600_000_000_000);
                let hour = f.duration(hour);
                f.intrinsic("timer.sleep", &[hour]);
                f.unit();
            } else {
                f.tail(slow, &[]);
            }
        });
        b.test("slow", slow, None);
        b.test("quick", quick, None);
        let limit = Some(Duration::from_millis(20));
        let run = run_tests(&[image(whole(b))], limit, u64::MAX, Clock::Real).ran;
        let printed = utf8(run.output.stdout);
        // The body of a test keeps its frame when it calls last.
        let calls = "    :1 in slow\n".repeat(if waits { 1 } else { 2 });
        let want = format!(
            "FAIL slow\n  line 1: did not finish within 20ms, so it was stopped\n  \
             it was running:\n{calls}  help: "
        );
        assert!(printed.starts_with(&want), "{printed}");
        assert!(printed.contains("\nok quick\n"), "{printed}");
    }
}
