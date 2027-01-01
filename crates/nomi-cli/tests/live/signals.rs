//! Signals to a running command, and to what `build` wrote.

use std::path::Path;
use std::process::Command;

use crate::child::{directory, nomi, settled, until, Child, Signal};
use crate::engine::engine;

/// One that comes after SIGINT. A test of Windows has that one alone.
#[cfg(unix)]
const SECOND: Signal = Signal::TERM;
#[cfg(windows)]
const SECOND: Signal = Signal::INT;

/// `nomi-rs run` of a program.
fn runs(name: &str, program: &str) -> Child {
    let dir = directory(name, &[("main.nomi", program)]);
    Child::start(nomi(&dir, &["run", "main.nomi"]))
}

/// The executable that `build` makes of a program.
fn built(name: &str, program: &str) -> Child {
    let dir = directory(name, &[("main.nomi", program)]);
    let app = format!("app{}", std::env::consts::EXE_SUFFIX);
    let mut build = nomi(&dir, &["build", "main.nomi", "-o", &app]);
    let built = build.env("NOMI_ENGINE_BIN", engine()).output().unwrap();
    assert!(built.status.success(), "{built:?}");
    Child::start(settled(Command::new(dir.join(app)), &dir))
}

/// Does `with` the program run by `run`, and with what `build` wrote of it.
fn each_way(name: &str, program: &str, with: fn(Child)) {
    with(runs(&format!("{name}-run"), program));
    with(built(&format!("{name}-built"), program));
}

#[cfg(unix)]
const SHOW: &str = r#"
fn show(got: Option<Signal>) -> String
    case got
        Some(signal) -> "${signal}"
        None         -> "closed"
    end
end
"#;

/// Its `main` sleeps, and what it deferred is not run. Its boot's cleanup is.
const SLEEPS: &str = r#"import
    std::duration.Duration
    std::io
    std::timer
end

struct App
    name: String
end

fn boot(_startup: Startup) -> Result<App, String>
    defer io.print("cleaned first")
    defer io.print("cleaned last")
    Ok(App{name: "app"})
end

fn main()
    defer io.print("deferred")
    io.print("ready")
    timer.sleep(Duration.seconds(600))
    io.print("slept")
end
"#;

#[test]
fn a_stop_runs_the_cleanup_and_the_status_is_the_signals() {
    each_way("stop", SLEEPS, |mut child| {
        child.says("ready");
        child.send(Signal::INT);
        child.says("cleaned last");
        child.says("cleaned first");
        child.exits(130);
    });
}

#[cfg(unix)]
#[test]
fn a_termination_runs_the_cleanup_and_has_its_own_status() {
    each_way("term", SLEEPS, |mut child| {
        child.says("ready");
        child.send(Signal::TERM);
        child.says("cleaned last");
        child.says("cleaned first");
        child.exits(143);
    });
}

/// The status is the first one's, and the rest of the cleanup is not run.
#[test]
fn a_second_stop_ends_it_at_once() {
    let program = SLEEPS.replace(
        "    defer io.print(\"cleaned last\")\n",
        "    defer timer.sleep(Duration.seconds(600))\n    defer io.print(\"cleaning\")\n",
    );
    each_way("second", &program, |mut child| {
        child.says("ready");
        child.send(Signal::INT);
        child.says("cleaning");
        child.send(SECOND);
        child.exits(130);
    });
}

/// `--watch` stops the run, whose boot cleans up, and a second signal does not
/// wait for that.
#[test]
fn a_second_stop_ends_a_watch_at_once() {
    let program = r#"import
    std::duration.Duration
    std::fs
    std::io
    std::timer
end

struct App
    name: String
end

fn clean()
    must fs.write_text("cleaning", "")
    timer.sleep(Duration.seconds(600))
end

fn boot(_startup: Startup) -> Result<App, String>
    defer clean()
    Ok(App{name: "app"})
end

fn main()
    io.print("ready")
    timer.sleep(Duration.seconds(600))
end
"#;
    let dir = directory("watch", &[("main.nomi", program)]);
    let mut child = Child::start(nomi(&dir, &["run", "--watch", "main.nomi"]));
    child.says("ready");
    child.send(Signal::INT);
    assert!(until(|| exists(&dir, "cleaning")));
    child.send(SECOND);
    child.exits(130);
}

/// Nothing reads what it prints, which ends it with a shell's status for
/// SIGPIPE.
#[cfg(unix)]
#[test]
fn a_closed_pipe_ends_a_program_that_prints() {
    let program = r#"import std::io

fn say(n: Int)
    io.print("line ${n}")
    say(n + 1)
end

fn main()
    say(0)
end
"#;
    each_way("pipe", program, |mut child| {
        child.says("line 0");
        child.closes_output();
        child.exits(141);
    });
}

/// No turn of its loop waits for anything.
#[test]
fn a_stop_ends_a_program_that_computes() {
    let program = r#"import std::io

fn spin(n: Int) -> Int
    spin(n + 1)
end

fn main()
    io.print("spinning")
    io.print(spin(0))
end
"#;
    each_way("spins", program, |mut child| {
        child.says("spinning");
        child.send(Signal::INT);
        child.exits(130);
    });
}

/// The process is the tests' and not one program's, so a signal ends it as it
/// ends one that handles none.
#[test]
fn a_stop_ends_a_run_of_tests_at_once() {
    let first = "test \"first\"\n    assert 1 == 1\nend\n";
    let waits = r#"import
    std::duration.Duration
    std::fs
    std::timer
end

fn write(name: String)
    must fs.write_text(name, "")
end

test "waits"
    defer write("deferred")
    write("waits")
    timer.sleep(Duration.seconds(600))
    assert 1 == 1
end
"#;
    for signal in [Signal::INT, SECOND] {
        let files = [("a_test.nomi", first), ("b_test.nomi", waits)];
        let dir = directory("tests", &files);
        let mut child = Child::start(nomi(&dir, &["test", ".", "--timeout", "0"]));
        child.says("ok a_test.nomi :: first");
        assert!(until(|| exists(&dir, "waits")));
        child.send(signal);
        child.dies_of(signal);
        assert!(!exists(&dir, "deferred"));
    }
}

fn exists(dir: &Path, name: &str) -> bool {
    dir.join(name).exists()
}

#[cfg(unix)]
#[test]
fn a_program_takes_each_hang_up() {
    let program = r#"import
    std::io
    std::signals.{self, Signal}
    std::streams.Stream
end

fn main() -> Result<Unit, signals.Error>
    concurrent scope
        hups = try signals.stream(scope, [Signal.Hangup])
        io.print("ready")
        io.print(show(Stream.next(hups)))
        io.print(show(Stream.next(hups)))
        io.print(show(Stream.next(hups)))
        io.print("done")
        Ok(Unit)
    end
end
"#;
    let mut child = runs("hang-ups", &format!("{program}{SHOW}"));
    child.says("ready");
    for _ in 0..3 {
        child.send(Signal::HUP);
        child.says("SIGHUP");
    }
    child.says("done");
    child.exits(0);
}

#[cfg(unix)]
#[test]
fn a_hang_up_ends_a_program_that_takes_none() {
    let mut child = runs("hang-up", SLEEPS);
    child.says("ready");
    child.send(Signal::HUP);
    child.dies_of(Signal::HUP);
}

/// Each of two streams has each arrival. The inner one ends with its block, and
/// once the outer one is stopped too, SIGHUP ends the program.
#[cfg(unix)]
#[test]
fn a_signal_goes_to_each_stream_until_that_ends() {
    let program = r#"import
    std::duration.Duration
    std::io
    std::signals.{self, Signal}
    std::streams.Stream
    std::timer
end

fn main()
    concurrent outer_scope
        outer = must signals.stream(outer_scope, [Signal.Hangup])

        concurrent inner_scope
            inner = must signals.stream(inner_scope, [Signal.Hangup])
            io.print("two")
            io.print("outer ${show(Stream.next(outer))}")
            io.print("inner ${show(Stream.next(inner))}")
        end

        io.print("one")
        io.print("outer ${show(Stream.next(outer))}")
        Stream.stop(outer)
        io.print("none")
        timer.sleep(Duration.seconds(600))
        io.print("slept")
    end
end
"#;
    let mut child = runs("two-streams", &format!("{program}{SHOW}"));
    child.says("two");
    child.send(Signal::HUP);
    child.says("outer SIGHUP");
    child.says("inner SIGHUP");
    child.says("one");
    child.send(Signal::HUP);
    child.says("outer SIGHUP");
    child.says("none");
    // `Stream.stop` does not wait for the end of the stream's task, and the
    // stream drops what comes until then.
    assert!(until(|| {
        child.send(Signal::HUP);
        child.is_over()
    }));
    child.dies_of(Signal::HUP);
}

#[cfg(unix)]
#[test]
fn a_wait_for_a_signal_that_is_timed_out_takes_none() {
    let program = r#"import
    std::duration.Duration
    std::io
    std::signals.{self, Signal}
    std::streams.Stream
    std::tasks.Task
end

fn wait(hups: Stream<Signal>, timeout: Duration) -> String
    case Task.with_timeout(timeout, fn -> Stream.next(hups))
        Ok(got) -> show(got)
        Err(_)  -> "tick"
    end
end

fn main() -> Result<Unit, signals.Error>
    concurrent scope
        hups = try signals.stream(scope, [Signal.Hangup])
        io.print(wait(hups, Duration.milliseconds(10)))
        io.print("ready")
        io.print(wait(hups, Duration.seconds(600)))
        Ok(Unit)
    end
end
"#;
    let mut child = runs("timed-wait", &format!("{program}{SHOW}"));
    child.says("tick");
    child.says("ready");
    child.send(Signal::HUP);
    child.says("SIGHUP");
    child.exits(0);
}

/// The drain ends the stream that a task of the program's waits on.
#[cfg(unix)]
#[test]
fn a_stop_ends_a_task_that_waits_for_a_signal() {
    let program = r#"import
    std::duration.Duration
    std::io
    std::signals.{self, Signal}
    std::streams.Stream
    std::tasks.Task
    std::timer
end

struct App
    work: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    defer io.print("cleanup")
    Ok(App{work: Startup.scope(startup)})
end

fn wait() -> Unit
    concurrent scope
        hups = must signals.stream(scope, [Signal.Hangup])
        io.print("ready")
        io.print("task ${show(Stream.next(hups))}")
    end
end

fn main()
    _ = Task.spawn(App.work, wait)
    timer.sleep(Duration.seconds(600))
    io.print("slept")
end
"#;
    let mut child = runs("drained", &format!("{program}{SHOW}"));
    child.says("ready");
    child.send(Signal::TERM);
    child.says("task closed");
    child.says("cleanup");
    child.exits(143);
}

/// The end of the stream says that the drain has begun, and a task that sleeps
/// keeps it going.
#[cfg(unix)]
#[test]
fn a_hang_up_during_the_drain_is_dropped() {
    let program = r#"import
    std::duration.Duration
    std::io
    std::signals.{self, Signal}
    std::streams.Stream
    std::tasks.Task
    std::timer
end

struct App
    streams: ConcurrentScope
    work:    ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{
        streams: Startup.scope(startup),
        work:    Startup.scope(startup),
    })
end

fn main()
    hups = must signals.stream(App.streams, [Signal.Hangup])
    _ = Task.spawn(App.work, fn -> timer.sleep(Duration.seconds(600)))
    io.print("ready")
    io.print(show(Stream.next(hups)))
    timer.sleep(Duration.seconds(600))
end
"#;
    let mut child = runs("dropped", &format!("{program}{SHOW}"));
    child.says("ready");
    child.send(Signal::TERM);
    child.says("closed");
    child.send(Signal::HUP);
    child.exits(143);
}

/// `main` returns during the drain, which ended the stream it waited on. The
/// drain, the boot's cleanup and the signal's status are as they would be.
#[cfg(unix)]
#[test]
fn a_main_that_returns_during_the_drain_does_not_end_it() {
    let program = r#"import
    std::actors.Actor
    std::duration.Duration
    std::io
    std::signals.{self, Signal}
    std::streams.Stream
    std::tasks.Task
    std::timer
end

struct App
    work: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    defer io.print("cleanup")
    Ok(App{work: Startup.scope(startup)})
end

fn work(started: Actor<Bool>) -> Unit
    defer io.print("work unwound")
    _ = Actor.update(started, fn _ -> True)
    timer.sleep(Duration.seconds(600))
end

fn wait_until_started(started: Actor<Bool>)
    if not (Actor.get(started, fn s -> s) |> Result.with_default(False)) then
        timer.sleep(Duration.milliseconds(5))
        wait_until_started(started)
    end
end

fn main()
    concurrent scope
        started = Actor.new(scope, False)
        _ = Task.spawn(App.work, fn -> work(started))
        wait_until_started(started)

        arrivals = must signals.stream(scope, [Signal.Hangup])
        io.print("waiting")
        io.print("main got ${Stream.next(arrivals)}")
    end
end
"#;
    each_way("returns", program, |mut child| {
        child.says("waiting");
        child.send(Signal::TERM);
        child.says("main got None");
        child.says("work unwound");
        child.says("cleanup");
        child.exits(143);
    });
}
