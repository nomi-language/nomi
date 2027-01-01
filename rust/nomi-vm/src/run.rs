//! A program's start and its end.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_host::Standard;
use nomi_image::FuncId;
use nomi_report::write_assertion_failure;
use nomi_rt::{hash_key, Find, Halt, List, Map, RecordKind, Shared, Step, Value, RESULT};

use crate::drive::{Drive, Pumped};
use crate::failure;
use crate::output::{write_standard, Output};
use crate::parts::whole_payload;
use crate::program::{Failure, Program};
use crate::render::row_text;
use crate::schedule::{Clock, MainLine, Pace, Stop};
use crate::signals;
use crate::world::{locked, Host, World};

/// One finished run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub outcome: Outcome,
    /// What it printed until then, unless its [`Host`] took that.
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
    /// Its [`Host::stopper`] stopped it.
    Stopped,
}

impl Outcome {
    /// The status that a process which ran the program ends with, and what the
    /// engine says when it did not run the program to its end: 3 for what it
    /// does not run yet, and 2 for what it could not.
    pub fn end(&self) -> (i32, Option<String>) {
        match self {
            Outcome::Exited(status) => (*status, None),
            Outcome::Unsupported(what) => (3, Some(format!("unsupported: {what}"))),
            Outcome::MachineError(what) => (2, Some(format!("machine error: {what}"))),
            Outcome::OverBudget => (2, Some("over budget".to_owned())),
            Outcome::Stopped => (1, Some("stopped".to_owned())),
        }
    }
}

/// Runs a program for at most `steps` instructions: its boot, its `main`, the
/// end of its tasks, and then what the boot deferred.
pub fn run(program: &Shared<Program>, steps: u64, pace: impl Into<Pace>) -> Ran {
    run_on(program, steps, pace, Host::default())
}

/// Runs a program as [`run`] does, with this around it.
pub fn run_on(program: &Shared<Program>, steps: u64, pace: impl Into<Pace>, host: Host) -> Ran {
    let pace = pace.into();
    let mut session = Session::paced(program.clone(), steps, pace, host);
    session.drive.finish(pace.workers);
    session.ran().unwrap_or_else(|| Ran {
        outcome: ended(Stop::unended()),
        output: Output::default(),
    })
}

/// Runs a program for another one, with no arguments and no input, and answers
/// what it printed, or how it failed. It is given `env` beside the process's
/// environment. What it writes to standard error goes to the process's.
pub fn run_for_another(
    program: &Shared<Program>,
    env: Vec<(String, String)>,
) -> Result<Result<Vec<u8>, String>, Outcome> {
    let printed = Arc::new(Mutex::new(Vec::new()));
    let to = printed.clone();
    let host = Host {
        env,
        output: Some(Box::new(move |on, octets| match on {
            Standard::Output => locked(&to).extend_from_slice(octets),
            Standard::Error => write_standard(on, octets),
        })),
        ..Host::default()
    };
    let pace = Pace::from(Clock::Real);
    let world = Shared::new(World::new(program.clone(), u64::MAX, pace, host));
    let mut line = MainLine::new(world.clone());
    let drive = Drive::start(world, async move { run_main(&mut line).await });
    drive.finish(pace.workers);
    let ending = drive.take().unwrap_or_else(|| Err(Stop::unended()));
    let error = ending.map_err(ended)?.error;
    let printed = std::mem::take(&mut *locked(&printed));
    Ok(error.map_or(Ok(printed), Err))
}

/// A program's run that whoever holds it drives, a pump at a time. It needs
/// no thread and never waits for time to pass, so a page can hold one.
pub struct Session {
    drive: Shared<Drive<Outcome>>,
    kept: Arc<Mutex<Output>>,
}

impl Session {
    /// Starts the program of an image. Answers why when it is not one the
    /// engine can run.
    pub fn load(image: &[u8], steps: u64, clock: Clock, host: Host) -> Result<Session, Outcome> {
        let program = Program::load(image).map_err(|halt| ended(Stop::Halt(halt)))?;
        Ok(Session::start(Shared::new(program), steps, clock, host))
    }

    /// Starts a program that may take `steps` instructions. None of it runs
    /// before the first pump.
    pub fn start(program: Shared<Program>, steps: u64, clock: Clock, host: Host) -> Session {
        Session::paced(program, steps, clock.into(), host)
    }

    fn paced(program: Shared<Program>, steps: u64, pace: Pace, mut host: Host) -> Session {
        let (kept, sink) = Output::kept();
        host.output.get_or_insert(sink);
        if let Some(profile) = &program.profile {
            profile.start();
        }
        let world = Shared::new(World::new(program, steps, pace, host));
        let line = MainLine::new(world.clone());
        Session {
            drive: Drive::start(world, run_whole_program(line)),
            kept,
        }
    }

    /// Runs what can run, for at most `quota` instructions, and says why it
    /// goes on no longer.
    pub fn pump(&mut self, quota: u64) -> Pumped {
        self.drive.pump(quota)
    }

    /// Lets time pass by a [`Clock::Moved`].
    pub fn advance(&mut self, time: Duration) {
        self.drive.advance(time);
    }

    /// Ends the program where it stands. Nothing that it deferred runs.
    pub fn stop(&mut self) {
        self.drive.stop();
    }

    /// How the run ended, once, when it is over and was not stopped.
    pub fn ran(&mut self) -> Option<Ran> {
        let outcome = self.drive.take()?;
        let output = std::mem::take(&mut *locked(&self.kept));
        Some(Ran { outcome, output })
    }
}

/// Runs a program from its boot to its end, and writes how it failed.
pub(crate) async fn run_whole_program(mut line: MainLine) -> Outcome {
    let ended_as = run_main(&mut line).await;
    let program = &line.world.program;
    if let Some(profile) = &program.profile {
        let said = profile.finish(program);
        line.world.write(Standard::Error, said.as_bytes());
    }
    match ended_as {
        Ok(ending) => {
            let report = ending.report.as_bytes();
            line.world.write(Standard::Error, report);
            Outcome::Exited(ending.status)
        }
        Err(stop) => ended(stop),
    }
}

/// The outcome of a run that did not get to its end.
pub(crate) fn ended(stop: Stop) -> Outcome {
    match stop {
        Stop::OverBudget => Outcome::OverBudget,
        Stop::Asked => Outcome::Stopped,
        Stop::OverTime(_) => Outcome::Unsupported("a time limit that is reached".to_owned()),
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
    /// The failure in short, for a program that ran this one. A status of 0 is
    /// none.
    error: Option<String>,
    /// The report is the program's own, an `Exit`'s or a failed assertion's,
    /// and says nothing of a cleanup that fails.
    own: bool,
}

impl Ending {
    fn ok() -> Ending {
        Ending {
            status: 0,
            report: String::new(),
            error: None,
            own: false,
        }
    }

    pub(crate) fn failed(report: String) -> Ending {
        Ending {
            status: 1,
            error: Some(report.clone()),
            report,
            own: false,
        }
    }
}

/// Runs a program's boot and its `main`, shuts its scope down, and runs what
/// the boot deferred. A program that stopped where the engine cannot go on runs
/// none of that.
///
/// A signal that stops the program shuts its scope down while `main` goes on.
/// Once that is done, `main` is given up where it stands. One that its stopper
/// stops has unwound by then, and all of the rest is done for it too.
pub(crate) async fn run_main(line: &mut MainLine) -> Result<Ending, Stop> {
    let world = line.world.clone();
    let ran = boot_and_main(line).await;
    line.can_be_stopped(false);
    let was_asked = matches!(ran, Err(Stop::Asked));
    let mut ending = if was_asked { None } else { ran? };
    let stopped = signals::main_is_over(&world);
    match &stopped {
        None => line.drain().await?,
        Some((task, _)) => {
            if ending.is_some() {
                line.answer_of(task).await?;
            }
            world.abandon_tasks();
            // Nothing is said of how `main` ended.
            ending = None;
        }
    }
    let failures = clean_up(line).await?;
    if was_asked {
        return Err(Stop::Asked);
    }
    let error = ending.as_ref().and_then(|x| x.error.clone());
    let error = match (error, &failures) {
        (Some(error), Some(failures)) => Some(format!("{error}; cleanup error: {failures}")),
        (error, failures) => error.or_else(|| failures.clone()),
    };
    let mut ending = match (ending.take(), failures) {
        (None, None) => Ending::ok(),
        (None, Some(failures)) => Ending::failed(format!("nomi: {failures}")),
        (Some(Ending { status: 0, .. }), Some(failures)) => Ending::failed(failures),
        (Some(mut ending), Some(failures)) if !ending.own => {
            ending.report.push_str("; cleanup error: ");
            ending.report.push_str(&failures);
            ending
        }
        (Some(ending), _) => ending,
    };
    if let Some((_, status)) = stopped {
        ending.status = status;
    }
    ending.error = error;
    if !ending.report.is_empty() {
        ending.report.push('\n');
    }
    Ok(ending)
}

/// Runs a program's boot and its `main`. Answers how they ended, or `None` when
/// a signal stopped the program.
async fn boot_and_main(line: &mut MainLine) -> Result<Option<Ending>, Stop> {
    let world = line.world.clone();
    if let Some(failed) = boot_run(line).await? {
        return Ok(Some(failed));
    }
    if world.stops_on_signals {
        signals::hear_stops(&world).map_err(Stop::Halt)?;
    }
    signals::unless_stopped(&world, main_run(line)).await
}

/// Runs a program's boot, when it has one. Answers how the program ended when
/// that failed.
pub(crate) async fn boot_run(line: &mut MainLine) -> Result<Option<Ending>, Stop> {
    let booting = line.world.program.boot().map_err(Stop::Halt)?;
    let Some((func, failure)) = booting else {
        return Ok(None);
    };
    let startup = startup(line).map_err(Stop::Halt)?;
    Ok(match boot(line, func, startup).await {
        Ok(Ok(())) => None,
        Ok(Err(result)) => Some(failed(line, error(&result)?, &failure).await?),
        Err(stop) => Some(faulted("boot() failed: ", stop)?),
    })
}

/// How a program ended that this stopped.
pub(crate) fn faulted(place: &str, stop: Stop) -> Result<Ending, Stop> {
    match stop {
        Stop::Halt(Halt::Fault(fault)) => Ok(Ending::failed(format!("{place}{fault}"))),
        stop => Err(stop),
    }
}

/// Runs a program's `main`.
pub(crate) async fn main_run(line: &mut MainLine) -> Result<Ending, Stop> {
    let program = line.world.program.clone();
    let main = program.main().map_err(Stop::Halt)?;
    let result = match line.call(main, Vec::new()).await {
        Ok(result) => result,
        Err(stop) => return faulted("", stop),
    };
    let record = result.as_variant();
    if record.is_none_or(|r| r.variant_of(RESULT) != Some("Err")) {
        return Ok(Ending::ok());
    }
    let payload = error(&result)?;
    if failure::is_failure(&payload) {
        let mut report = Vec::new();
        let assertion = failure::read(&payload).map_err(Stop::Halt)?;
        write_assertion_failure(&mut report, &assertion, &line.world.looks(Standard::Error));
        let report = String::from_utf8_lossy(&report);
        return Ok(Ending {
            status: 1,
            report: report.trim_end_matches('\n').to_owned(),
            error: Some(assertion.to_string()),
            own: true,
        });
    }
    failed(line, payload, &program.main_failure()).await
}

/// Runs the boot `func`, and publishes the app fields of the application
/// struct its `Ok` holds. Answers the `Err` when it is one.
pub(crate) async fn boot(
    line: &mut MainLine,
    func: FuncId,
    startup: Value,
) -> Result<Result<(), Value>, Stop> {
    let result = line.call(func, vec![startup]).await?;
    let malformed = || Stop::Halt(Halt::malformed(format!("a boot answered {result:?}")));
    let record = result.as_variant();
    let record = record.filter(|r| r.variant_of(RESULT).is_some());
    let record = record.ok_or_else(malformed)?;
    if record.variant_of(RESULT) == Some("Err") {
        return Ok(Err(result));
    }
    let app = whole_payload(record);
    let app = app.filter(|app| {
        let kind = app.as_record().map(|app| app.desc().kind);
        matches!(kind, Some(RecordKind::Struct | RecordKind::Anon))
    });
    line.world
        .publish(Some(Shared::new(app.ok_or_else(malformed)?)));
    Ok(Ok(()))
}

/// What the boot is given: the process's environment, the program's arguments,
/// and the scope its tasks run on.
fn startup(line: &MainLine) -> Result<Value, Halt> {
    let mut env = Map::default();
    let own = std::env::vars_os();
    let own = own.map(|x| <[_; 2]>::from(x).map(|x| x.to_string_lossy().into_owned()));
    let given = line.world.env.iter().cloned().map(<[_; 2]>::from);
    for [name, value] in own.chain(given) {
        let [name, value] = [name, value].map(Value::string);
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
    let payload = result.as_variant().and_then(whole_payload);
    payload.ok_or_else(|| Stop::Halt(Halt::malformed("an Err of nothing")))
}

/// Reports what the `Err` holds that the boot or `main` returned.
async fn failed(line: &mut MainLine, payload: Value, failure: &Failure) -> Result<Ending, Stop> {
    let malformed = |what: &str| Stop::Halt(Halt::malformed(what));
    if failure.exits {
        let fields = payload.as_record();
        let field = |name| fields.and_then(|r| r.field_named(name));
        return match (field("code"), field("message")) {
            (Some(Value::Int(code)), Some(Value::String(message))) => {
                let status = code.saturated() as i32;
                Ok(Ending {
                    status,
                    report: message.to_string(),
                    error: (status != 0).then(|| message.to_string()),
                    own: true,
                })
            }
            _ => Err(malformed("an Exit without a code and a message")),
        };
    }
    let program = &line.world.program;
    let render = failure.render.and_then(|sym| program.resolve(sym).ok());
    let Some(render) = render else {
        // Nothing renders the error's type, so it reads as a row does.
        let text = row_text(program, payload).map_err(Stop::Halt)?;
        return Ok(Ending::failed(format!("error: {}", &*text)));
    };
    match line.call(render, vec![payload]).await {
        Ok(Value::String(text)) => Ok(Ending::failed(format!("error: {}", &*text))),
        Ok(other) => Err(malformed(&format!("a failure rendered {other:?}"))),
        Err(Stop::Halt(Halt::Fault(fault))) => Ok(Ending::failed(fault.to_string())),
        Err(stop) => Err(stop),
    }
}

/// Runs what the last boot deferred, the last first, and answers how it failed.
pub(crate) async fn clean_up(line: &mut MainLine) -> Result<Option<String>, Stop> {
    let mut failures = Vec::new();
    loop {
        let Some(deferred) = line.world.boot_cleanup().pop() else {
            break;
        };
        match line.finish(deferred.call).await {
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
    use nomi_image::{Temp, ValShape};

    use super::*;
    use crate::testing::{utf8, Body, Build};

    fn outcome(program: &Shared<Program>) -> (Outcome, String, String) {
        let ran = run(program, 10_000, Clock::Virtual);
        (
            ran.outcome,
            utf8(ran.output.stdout),
            utf8(ran.output.stderr),
        )
    }

    /// A boot that defers "first" and then "second", and answers an app
    /// whose name is "app", before a `main` that `body` writes.
    fn booted(cleanup_fails: bool, body: impl FnOnce(&mut Body<'_>)) -> Shared<Program> {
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
    fn a_program_that_another_ran_answers_its_output_or_its_error() {
        let another = |program| run_for_another(&program, Vec::new());
        let ends = booted(false, |f| f.unit());
        assert_eq!(another(ends), Ok(Ok(b"second\nfirst\n".to_vec())));
        let cleanup = "cleanup error: line 7: deferred cleanup failed: line 3: \
                       unreachable: closed; cleanup error: line 6: deferred cleanup \
                       failed: line 3: unreachable: closed";
        // Unlike the report of one, the error is a line, with the cleanup's.
        let asserts = booted(true, |f| {
            f.line = 9;
            let no = f.bool(false);
            f.assert(nomi_image::AssertKeyword::Assert, no, "no");
        });
        let error = format!("line 9: assertion failed; {cleanup}");
        assert_eq!(another(asserts), Ok(Err(error)));
        // Another may ask for its own environment.
        let mut b = Build::new();
        let [app, boot, main] = ["m.App", "boot", "main"].map(|n| b.symbol(n));
        b.func(boot, 1, false, |f| {
            let env = f.field(Temp(1), "env");
            let app = f.structure(app, &["env"], &[env]);
            let ok = f.ok(app);
            f.ret(ok);
        });
        b.boot(boot);
        b.func(main, 0, false, |f| {
            let env = f.app_field("$env");
            f.show(env);
            f.unit();
        });
        let env = vec![("NOMI_ANOTHER".to_owned(), "given".to_owned())];
        let out = run_for_another(&b.program(), env).unwrap().unwrap();
        assert!(utf8(out).contains("NOMI_ANOTHER => given"));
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

    /// A call has its caller's app fields until it replaces one. The caller's
    /// stay as they were however the call ends.
    #[test]
    fn a_replaced_app_field_is_not_the_callers() {
        let mut b = Build::new();
        let names = ["m.App", "boot", "show", "main", "returns", "hands_on"];
        let [app, boot, show, main, returns, hands_on] = names.map(|n| b.symbol(n));
        let [fails, calls] = ["fails", "calls"].map(|n| b.symbol(n));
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
        let replace = |f: &mut Body<'_>, text: &str| {
            let name = f.text(text);
            f.replace("$name", name);
        };
        b.func(returns, 0, false, |f| {
            replace(f, "returns");
            f.call(show, &[]);
            f.unit();
        });
        b.func(hands_on, 0, false, |f| {
            replace(f, "hands on");
            f.tail(show, &[]);
        });
        b.func(fails, 0, false, |f| {
            f.defer(1, false, show, &[]);
            replace(f, "fails");
            let no = f.option(None);
            f.attempt(no, "no");
            f.unit();
        });
        b.func(calls, 0, false, |f| {
            replace(f, "calls");
            for callee in [returns, hands_on, fails] {
                f.call(callee, &[]);
                f.call(show, &[]);
            }
            f.unit();
        });
        b.func(main, 0, false, |f| {
            f.call(calls, &[]);
            f.call(show, &[]);
            f.unit();
        });
        let shown = "returns\ncalls\nhands on\ncalls\ncalls\ncalls\napp\n";
        assert_eq!(outcome(&b.program()).1, shown);
    }

    /// A function value that kept the app fields its caller has reads and
    /// replaces them as any call does, and one that kept others has those.
    #[test]
    fn a_function_value_has_the_app_fields_it_kept() {
        let mut b = Build::new();
        let [shows, replaces] = ["shows", "replaces"].map(|n| b.symbol(n));
        b.func(shows, 0, false, |f| {
            let name = f.app_field("$name");
            f.intrinsic("io.print", &[name]);
            f.unit();
        });
        b.func(replaces, 0, false, |f| {
            let name = f.text("callee");
            f.replace("$name", name);
            f.call(shows, &[]);
            f.unit();
        });
        let [app, boot, main] = ["m.App", "boot", "main"].map(|n| b.symbol(n));
        b.func(boot, 1, false, |f| {
            let name = f.text("app");
            let app = f.structure(app, &["name"], &[name]);
            let ok = f.ok(app);
            f.ret(ok);
        });
        b.boot(boot);
        b.func(main, 0, false, |f| {
            let (before, changes) = (f.keeping(shows), f.keeping(replaces));
            f.indirect(before, &[]);
            f.indirect(changes, &[]);
            f.call(shows, &[]);
            let name = f.text("caller");
            f.replace("$name", name);
            let after = f.keeping(shows);
            f.defer(1, false, shows, &[]);
            for shows in [before, after, before] {
                f.indirect(shows, &[]);
            }
            f.indirect(changes, &[]);
            f.unit();
        });
        let shown = "app\ncallee\napp\napp\ncaller\napp\ncallee\ncaller\n";
        assert_eq!(outcome(&b.program()).1, shown);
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
        assert_eq!(utf8(ran.output.stdout), want);
    }

    #[test]
    fn a_program_writes_to_the_sink_it_is_given_and_nothing_is_held() {
        let program = booted(true, |f| {
            let text = f.text("main");
            f.intrinsic("io.print", &[text]);
            f.intrinsic("io.eprint", &[text]);
            f.unit();
        });
        let (taken, sink) = Output::kept();
        let host = Host {
            output: Some(sink),
            ..Host::default()
        };
        let ran = run_on(&program, 10_000, Clock::Virtual, host);
        assert_eq!(ran.outcome, Outcome::Exited(1));
        assert_eq!(ran.output, Output::default());
        let taken = locked(&taken);
        assert_eq!(taken.stdout, b"main\nsecond\nfirst\n");
        let report = "main\nline 7: deferred cleanup failed";
        assert!(taken.stderr.starts_with(report.as_bytes()));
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
        assert_eq!(ran.output.stdout, b"one\n--two\n");
    }
}
