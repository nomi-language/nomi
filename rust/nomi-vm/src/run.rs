//! A program's start and its end (internal/vm/main.go, boot.go and exit.go).

use nomi_image::FuncId;
use nomi_report::write_assertion_failure;
use nomi_rt::{
    hash_key, Find, Halt, Leaves, List, Map, RecordKind, Rendering, Step, Value, RESULT,
};

use crate::failure;
use crate::output::Output;
use crate::parts::whole_payload;
use crate::program::{Failure, Program};
use crate::schedule::{Clock, MainLine, Stop};
use crate::world::Host;

/// One finished run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub outcome: Outcome,
    /// What it printed until then.
    pub output: Output,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The program ended with this status.
    Exited(i32),
    /// The engine does not run this yet, and stopped where it met it. The
    /// text names the missing thing in a stable form, such as `instr Iter`.
    Unsupported(String),
    /// The image is not one the compiler makes.
    MachineError(String),
    /// The program took more steps than it was allowed.
    OverBudget,
}

/// Runs a program for at most `steps` instructions: its boot, its `main`, the
/// end of its tasks, and then what the boot deferred.
pub fn run(program: &Program, steps: u64, clock: Clock) -> Ran {
    run_on(program, steps, clock, Host::default())
}

/// Runs a program as [`run`] does, with this around it.
pub fn run_on(program: &Program, steps: u64, clock: Clock, host: Host) -> Ran {
    let mut line = MainLine::new(program, steps);
    line.world.set_clock(clock);
    line.world.surround(host);
    let outcome = match run_main(program, &mut line) {
        Ok(ending) => {
            line.world.eprint(&ending.report);
            Outcome::Exited(ending.status)
        }
        Err(stop) => ended(stop),
    };
    let output = std::mem::take(&mut *line.world.output());
    Ran { outcome, output }
}

/// The outcome of a run that did not get to its end.
pub(crate) fn ended(stop: Stop) -> Outcome {
    match stop {
        Stop::OverBudget => Outcome::OverBudget,
        Stop::OverTime => Outcome::Unsupported("a time limit that is reached".to_owned()),
        Stop::Halt(halt) => halt.into(),
    }
}

/// The outcome of a run, or of a load, that this stopped.
impl From<Halt> for Outcome {
    fn from(halt: Halt) -> Outcome {
        match halt {
            Halt::Unsupported(what) => Outcome::Unsupported(what),
            Halt::Malformed(what) => Outcome::MachineError(what),
            Halt::Fault(fault) => Outcome::MachineError(fault.to_string()),
            Halt::Canceled => Outcome::MachineError("a canceled main line".to_owned()),
        }
    }
}

/// How a program ended.
pub(crate) struct Ending {
    pub(crate) status: i32,
    /// What its failure prints.
    pub(crate) report: String,
    /// The report is the program's own, an `Exit`'s or a failed assertion's,
    /// and says nothing of a cleanup that fails.
    own: bool,
}

impl Ending {
    fn failed(report: String) -> Ending {
        Ending {
            status: 1,
            report,
            own: false,
        }
    }
}

/// Runs a program's boot and its `main`, shuts its scope down, and runs what
/// the boot deferred (`entry` in internal/vm/main.go). A program
/// that stopped where the engine cannot go on runs none of that.
pub(crate) fn run_main(program: &Program, line: &mut MainLine<'_>) -> Result<Ending, Stop> {
    let mut ending = main_run(program, line)?;
    line.drain()?;
    if let Some(failures) = clean_up(line)? {
        match &mut ending {
            ending if ending.own => {}
            Ending { status: 0, .. } => ending = Ending::failed(failures),
            Ending { report, .. } => {
                report.push_str("; cleanup error: ");
                report.push_str(&failures);
            }
        }
    }
    if !ending.report.is_empty() {
        ending.report.push('\n');
    }
    Ok(ending)
}

fn main_run(program: &Program, line: &mut MainLine<'_>) -> Result<Ending, Stop> {
    let faulted = |place: &str, stop| match stop {
        Stop::Halt(Halt::Fault(fault)) => Ok(Ending::failed(format!("{place}{fault}"))),
        stop => Err(stop),
    };
    if let Some((func, failure)) = program.boot().map_err(Stop::Halt)? {
        let startup = startup(line).map_err(Stop::Halt)?;
        match boot(line, func, startup) {
            Ok(Ok(())) => {}
            Ok(Err(result)) => {
                return failed(program, line, error(&result)?, &failure);
            }
            Err(stop) => return faulted("boot() failed: ", stop),
        }
    }
    let main = program.main().map_err(Stop::Halt)?;
    let result = match line.call(main, Vec::new()) {
        Ok(result) => result,
        Err(stop) => return faulted("", stop),
    };
    let record = result.as_variant();
    if record.is_none_or(|r| r.variant_of(RESULT) != Some("Err")) {
        return Ok(Ending {
            status: 0,
            report: String::new(),
            own: false,
        });
    }
    let payload = error(&result)?;
    if failure::is_failure(&payload) {
        let mut report = Vec::new();
        let assertion = failure::read(&payload).map_err(Stop::Halt)?;
        write_assertion_failure(&mut report, &assertion, false);
        let report = String::from_utf8_lossy(&report);
        return Ok(Ending {
            status: 1,
            report: report.trim_end_matches('\n').to_owned(),
            own: true,
        });
    }
    failed(program, line, payload, &program.main_failure())
}

/// Runs the boot `func`, and publishes the app fields of the application
/// struct its `Ok` holds. Answers the `Err` when it is one.
pub(crate) fn boot(
    line: &mut MainLine<'_>,
    func: FuncId,
    startup: Value,
) -> Result<Result<(), Value>, Stop> {
    let result = line.call(func, vec![startup])?;
    let malformed = || Stop::Halt(Halt::malformed(format!("a boot answered {result:?}")));
    let record = result.as_variant();
    let record = record.filter(|r| r.variant_of(RESULT).is_some());
    let record = record.ok_or_else(malformed)?;
    if record.variant_of(RESULT) == Some("Err") {
        return Ok(Err(result));
    }
    let app = whole_payload(record);
    let app = app.as_ref().and_then(Value::as_record).filter(|app| {
        let kind = app.desc().kind;
        matches!(kind, RecordKind::Struct | RecordKind::Anon)
    });
    line.world.publish(Some(app.ok_or_else(malformed)?.clone()));
    Ok(Ok(()))
}

/// What the boot is given: the process's environment, the program's arguments,
/// and the scope its tasks run on.
fn startup(line: &MainLine<'_>) -> Result<Value, Halt> {
    let mut env = Map::default();
    for (name, value) in std::env::vars_os() {
        let [name, value] = [name, value].map(|text| Value::string(&*text.to_string_lossy()));
        let mut find = Find::new(*hash_key(), env, name);
        // No impl takes part in a String key.
        env = match find.step(&(), None)? {
            Step::Done(found) => find.put(found, value),
            Step::Call(never, _) => match never {},
        };
    }
    let args = line.world.args.iter().map(|arg| Value::string(&**arg));
    let args = Value::List(List::onto(args, List::EMPTY));
    let scope = line.world.scope_value();
    Ok(line.world.program.prelude.startup(env, args, scope))
}

/// What an `Err` holds.
fn error(result: &Value) -> Result<Value, Stop> {
    let payload = result.as_variant().and_then(|r| whole_payload(r));
    payload.ok_or_else(|| Stop::Halt(Halt::malformed("an Err of nothing")))
}

/// Reports what the `Err` holds that the boot or `main` returned.
fn failed(
    program: &Program,
    line: &mut MainLine<'_>,
    payload: Value,
    failure: &Failure,
) -> Result<Ending, Stop> {
    let malformed = |what: &str| Stop::Halt(Halt::malformed(what));
    if failure.exits {
        let fields = payload.as_record();
        let field = |name| fields.and_then(|r| r.field_named(name));
        return match (field("code"), field("message")) {
            (Some(Value::Int(code)), Some(Value::String(message))) => Ok(Ending {
                status: code.saturated() as i32,
                report: message.to_string(),
                own: true,
            }),
            _ => Err(malformed("an Exit without a code and a message")),
        };
    }
    let render = failure.render.and_then(|sym| program.resolve(sym).ok());
    let Some(render) = render else {
        // Nothing renders the error's type, so it reads as a row does.
        let text = match Rendering::new(Leaves::Row, payload, ()).step(&(), None) {
            Ok(Step::Done(text)) => text,
            Ok(Step::Call(never, _)) => match never {},
            Err(halt) => return Err(Stop::Halt(halt)),
        };
        return Ok(Ending::failed(format!("error: {}", &*text)));
    };
    match line.call(render, vec![payload]) {
        Ok(Value::String(text)) => Ok(Ending::failed(format!("error: {}", &*text))),
        Ok(other) => Err(malformed(&format!("a failure rendered {other:?}"))),
        Err(Stop::Halt(Halt::Fault(fault))) => Ok(Ending::failed(fault.to_string())),
        Err(stop) => Err(stop),
    }
}

/// Runs what the last boot deferred, the last first, and answers how it
/// failed (`RunBootCleanup` in rt/startup.go).
pub(crate) fn clean_up(line: &mut MainLine<'_>) -> Result<Option<String>, Stop> {
    let mut failures = Vec::new();
    loop {
        let Some(deferred) = line.world.boot_cleanup().pop() else {
            break;
        };
        match line.finish(deferred.call) {
            Ok(_) => {}
            Err(Stop::Halt(Halt::Fault(fault))) => {
                failures.push(fault.of_cleanup(deferred.pos.line).to_string());
            }
            Err(stop) => return Err(stop),
        }
    }
    Ok((!failures.is_empty()).then(|| failures.join("; cleanup error: ")))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use nomi_image::{Temp, ValShape};

    use super::*;
    use crate::testing::{Body, Build};
    use crate::world::Streams;

    fn outcome(program: &Program) -> (Outcome, String, String) {
        let ran = run(program, 10_000, Clock::Virtual);
        (ran.outcome, ran.output.stdout, ran.output.stderr)
    }

    /// A boot that defers "first" and then "second", and answers an app
    /// whose name is "app", before a `main` that `body` writes.
    fn booted(cleanup_fails: bool, body: impl FnOnce(&mut Body<'_>)) -> Program {
        let mut b = Build::new();
        let [app, boot, close, main] = ["m.App", "boot", "close", "main"].map(|n| b.symbol(n));
        b.func(close, 1, false, |f| {
            f.line = 3;
            f.intrinsic("io.print", &[Temp(1)]);
            if cleanup_fails {
                f.unreachable("closed");
            }
            f.unit();
        });
        b.func(boot, 1, false, |f| {
            f.field(Temp(1), "env");
            let texts = ["first", "second"].map(|t| f.text(t));
            f.line = 6;
            f.defer(1, false, close, &[texts[0]]);
            f.line = 7;
            f.defer(2, false, close, &[texts[1]]);
            let name = f.text("app");
            let app = f.structure(app, &["name"], &[name]);
            let ok = f.ok(app);
            f.ret(ok);
        });
        b.boot(boot);
        b.func(main, 0, false, body);
        b.program()
    }

    #[test]
    fn main_reads_what_the_boot_answered_and_then_its_cleanup_runs() {
        let program = booted(false, |f| {
            let name = f.app_field("$name");
            f.intrinsic("io.print", &[name]);
            f.unit();
        });
        assert_eq!(
            outcome(&program),
            (Outcome::Exited(0), "app\nsecond\nfirst\n".into(), "".into())
        );
    }

    #[test]
    fn a_boots_cleanup_that_fails_fails_the_program() {
        let program = booted(true, |f| f.unit());
        let report = "line 7: deferred cleanup failed: line 3: unreachable: closed; \
                      cleanup error: line 6: deferred cleanup failed: line 3: unreachable: closed\n";
        assert_eq!(
            outcome(&program),
            (Outcome::Exited(1), "second\nfirst\n".into(), report.into())
        );
        let program = booted(true, |f| {
            f.line = 9;
            f.unreachable("main");
            f.unit();
        });
        assert_eq!(
            outcome(&program).2,
            format!("line 9: unreachable: main; cleanup error: {report}")
        );
    }

    #[test]
    fn a_failed_assertion_in_main_is_reported_without_the_cleanup() {
        let program = booted(true, |f| {
            f.line = 9;
            let no = f.bool(false);
            f.assert(nomi_image::AssertKeyword::Assert, no, "no");
        });
        let report = "  line 9: assertion failed\n    assert no\n".to_owned();
        assert_eq!(
            outcome(&program),
            (Outcome::Exited(1), "second\nfirst\n".into(), report)
        );
    }

    #[test]
    fn an_err_that_nothing_renders_reads_as_a_row() {
        let program = booted(false, |f| {
            let text = f.text("no");
            let err = f.err(text);
            f.ret(err);
        });
        assert_eq!(outcome(&program).2, "error: \"no\"\n");
    }

    #[test]
    fn a_replaced_app_field_is_seen_by_what_the_function_calls() {
        let mut b = Build::new();
        let [app, boot, show, main, other] =
            ["m.App", "boot", "show", "main", "other"].map(|n| b.symbol(n));
        b.func(boot, 1, false, |f| {
            let name = f.text("app");
            let app = f.structure(app, &["name"], &[name]);
            let ok = f.ok(app);
            f.ret(ok);
        });
        b.boot(boot);
        b.func(show, 0, false, |f| {
            let name = f.app_field("$name");
            f.intrinsic("io.print", &[name]);
            f.unit();
        });
        // `other` answers a function that keeps the replaced field, and one
        // that does not.
        b.func(other, 0, false, |f| {
            f.defer(1, false, show, &[]);
            let name = f.text("replaced");
            f.replace("$name", name);
            f.call(show, &[]);
            let kept = f.keeping(show);
            let read = f.function(show, false, &[]);
            let both = f.list(&[kept, read]);
            f.ret(both);
        });
        b.func(main, 0, false, |f| {
            let functions = f.call(other, &[]);
            for i in 0..2 {
                let function = f.elem(functions, i);
                f.indirect(function, &[]);
            }
            f.unit();
        });
        // The deferred call has the field that was in force at the `defer`.
        assert_eq!(outcome(&b.program()).1, "replaced\napp\nreplaced\napp\n");
    }

    #[test]
    fn a_replaced_app_field_lasts_until_the_saved_ones_are_restored() {
        let program = booted(false, |f| {
            let show = |f: &mut Body<'_>| {
                let name = f.app_field("$name");
                f.intrinsic("io.print", &[name]);
            };
            let saved = f.saved();
            let name = f.text("replaced");
            f.replace("$name", name);
            show(f);
            f.restore(saved);
            show(f);
            f.unit();
        });
        let out = outcome(&program).1;
        assert_eq!(out, "replaced\napp\nsecond\nfirst\n");
    }

    #[test]
    fn a_boot_that_fails_ends_the_program_before_main() {
        let mut b = Build::new();
        let [boot, main] = ["boot", "main"].map(|n| b.symbol(n));
        b.func(boot, 1, false, |f| {
            f.line = 4;
            f.unreachable("no");
            f.unit();
        });
        b.boot(boot);
        b.func(main, 0, false, |f| f.unit());
        let report = "boot() failed: line 4: unreachable: no\n".to_owned();
        assert_eq!(
            outcome(&b.program()),
            (Outcome::Exited(1), "".into(), report)
        );
    }

    #[test]
    fn a_program_without_a_boot_has_no_app_fields() {
        let mut b = Build::new();
        let main = b.symbol("main");
        b.func(main, 0, false, |f| {
            let name = f.app_field("$name");
            let same = f.equal(ValShape::String, name, name);
            f.ret(same);
        });
        match outcome(&b.program()).0 {
            Outcome::MachineError(what) => assert!(what.contains("name is not published")),
            other => panic!("{other:?}"),
        }
    }

    /// A read inside a capture has the capture's input, and one outside the
    /// program's, from where the last such read left it.
    #[test]
    fn a_program_reads_its_standard_input() {
        let mut b = Build::new();
        let [inside, answer, next, main] =
            ["inside", "answer", "next", "main"].map(|n| b.symbol(n));
        b.func(inside, 0, false, |f| {
            let line = f.intrinsic("io.read_line", &[]);
            f.show(line);
            f.unit();
        });
        b.func(answer, 4, false, |f| f.ret(Temp(2)));
        b.func(next, 0, false, |f| {
            let input = f.intrinsic("io.standard_input", &[]);
            let two = f.int(2);
            let chunk = f.intrinsic("io.read_up_to", &[input, two]);
            f.ret(chunk);
        });
        b.func(main, 0, false, |f| {
            let line = f.intrinsic("io.read_line", &[]);
            f.show(line);
            let text = f.text("own\n");
            let [run, finish, next] =
                [inside, answer, next].map(|body| f.function(body, false, &[]));
            let seen = f.intrinsic("io.run_captured", &[text, run, finish]);
            f.show(seen);
            // A reader that a function feeds, two bytes at a time.
            let fed = f.intrinsic("io.Reader.from_fn", &[next]);
            for _ in 0..3 {
                let line = f.intrinsic("io.Reader.read_line", &[fed]);
                f.show(line);
            }
            f.unit();
        });
        let host = Host {
            input: Box::new("first\r\nsecond\nthird".as_bytes()),
            ..Host::default()
        };
        let ran = run_on(&b.program(), 10_000, Clock::Virtual, host);
        assert_eq!(ran.outcome, Outcome::Exited(0));
        let want =
            "Ok(Some(first))\nOk(Some(own))\n\nOk(Some(second))\nOk(Some(third))\nOk(None)\n";
        assert_eq!(ran.output.stdout, want);
    }

    /// Takes what is written to it.
    #[derive(Clone, Default)]
    struct Taken(Arc<Mutex<Vec<u8>>>);

    impl Write for Taken {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_program_writes_to_the_streams_it_is_given_and_nothing_is_held() {
        let program = booted(true, |f| {
            let text = f.text("main");
            f.intrinsic("io.print", &[text]);
            f.intrinsic("io.eprint", &[text]);
            f.unit();
        });
        let [out, err] = [Taken::default(), Taken::default()];
        let streams = Streams {
            out: Box::new(out.clone()),
            err: Box::new(err.clone()),
        };
        let host = Host {
            streams: Some(streams),
            ..Host::default()
        };
        let ran = run_on(&program, 10_000, Clock::Virtual, host);
        assert_eq!(ran.outcome, Outcome::Exited(1));
        assert_eq!(ran.output, Output::default());
        let text = |taken: &Taken| String::from_utf8(taken.0.lock().unwrap().clone()).unwrap();
        assert_eq!(text(&out), "main\nsecond\nfirst\n");
        assert!(text(&err).starts_with("main\nline 7: deferred cleanup failed"));
    }

    #[test]
    fn a_boot_is_given_the_programs_arguments() {
        let mut b = Build::new();
        let [app, boot, main] = ["m.App", "boot", "main"].map(|n| b.symbol(n));
        b.func(boot, 1, false, |f| {
            let args = f.field(Temp(1), "args");
            for i in 0..2 {
                let arg = f.elem(args, i);
                f.intrinsic("io.print", &[arg]);
            }
            let name = f.text("app");
            let app = f.structure(app, &["name"], &[name]);
            let ok = f.ok(app);
            f.ret(ok);
        });
        b.boot(boot);
        b.func(main, 0, false, |f| f.unit());
        let host = Host {
            args: vec!["one".to_owned(), "--two".to_owned()],
            ..Host::default()
        };
        let ran = run_on(&b.program(), 10_000, Clock::Virtual, host);
        assert_eq!(ran.output.stdout, "one\n--two\n");
    }
}
