//! Tests that do not end by themselves (cmd/nomi/test_timeout_cli_test.go,
//! cmd/nomi/deadlock_cli_test.go).

use std::time::{Duration, Instant};

use crate::child::{directory, nomi, Child};

/// The lines of the report of `files`' tests, and the time that it took.
fn reports(name: &str, files: &[(&str, &str)], limit: &str) -> (Vec<String>, Duration) {
    let dir = directory(name, files);
    let began = Instant::now();
    let child = Child::start(nomi(&dir, &["test", ".", "--timeout", limit]));
    let (status, lines, errors) = child.ended();
    assert_eq!((status.code(), &*errors), (Some(1), ""), "{lines:#?}");
    (lines, began.elapsed())
}

const HELP: &str = "  help: `nomi test --timeout <duration>` sets how long a case may run (10s unless given), and `--timeout 0` removes the limit";

/// The tests after it run, and the next file's do too.
#[test]
fn a_test_that_computes_past_its_limit_is_stopped() {
    let spins = r#"fn spin(n: Int) -> Int
    spin(n + 1)
end

test "spins"
    assert spin(0) == 1
end

test "passes"
    assert 1 == 1
end
"#;
    let next = "test \"next\"\n    assert 1 == 1\nend\n";
    let files = [("a_test.nomi", spins), ("b_test.nomi", next)];
    let (lines, _) = reports("spins", &files, "200ms");
    let want = [
        "FAIL a_test.nomi :: spins",
        "  line 2: did not finish within 200ms, so it was stopped",
        "  it was running:",
        "    a_test.nomi:2 in spin",
        "    a_test.nomi:6 in spins",
        HELP,
        "ok a_test.nomi :: passes",
        "ok b_test.nomi :: next",
        "test result: FAILED. 2 passed, 1 failed",
    ];
    assert_eq!(lines, want);
}

/// Under a virtual clock a wait for the outside is no deadlock, and a limit is
/// of the time that passes outside.
#[test]
fn a_test_that_waits_for_the_outside_past_its_limit_is_stopped() {
    let waits = r#"import std::net
import std::net.{Listener}
import std::testing.Clock

group "outside"
    clock Clock.Virtual

    test "waits for a connection"
        listener = must net.listen("127.0.0.1:0")
        assert Listener.accept(listener) |> Result.ok?()
    end

    test "passes"
        assert 1 == 1
    end
end
"#;
    let (lines, _) = reports("outside", &[("wait_test.nomi", waits)], "500ms");
    let said = lines.join("\n");
    let starts = "FAIL wait_test.nomi :: outside / waits for a connection\n  line 10: did not finish within 500ms, so it was stopped\n  it was running:\n";
    assert!(said.starts_with(starts), "{said}");
    let ends = "ok wait_test.nomi :: outside / passes\ntest result: FAILED. 1 passed, 1 failed";
    assert!(said.ends_with(ends), "{said}");
}

/// It fails at once, long before its limit.
#[test]
fn a_test_that_nothing_can_wake_fails_at_once() {
    let waits = r#"import
    std::actors.Actor
    std::actors.Change
    std::actors.Turn.{self, Wait}
end

test "waits on itself"
    got =
        concurrent scope
            silent = Actor.new(scope, Unit)
            Actor.wait(silent, fn _ -> Wait as Turn<Change<Int, Unit>>)
        end
    assert got == Ok(1)
end

test "passes"
    assert 1 == 1
end
"#;
    let (lines, took) = reports("deadlock", &[("deadlock_test.nomi", waits)], "1h");
    assert_eq!(lines.len(), 6, "{lines:#?}");
    assert_eq!(lines[0], "FAIL deadlock_test.nomi :: waits on itself");
    let why = "  line 11: every task is waiting, so none can run again:";
    assert_eq!(lines[1], why);
    let waits = "    the test waits for an actor to answer a call";
    assert_eq!(lines[2], waits);
    assert!(lines[3].ends_with(" waits for a message to its actor"));
    assert_eq!(lines[4], "ok deadlock_test.nomi :: passes");
    assert!(took < Duration::from_secs(60));
}
