//! A program's start and its end (internal/vm/main.go, boot.go and exit.go).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

use nomi_rt::{Find, Halt, HashKey, List, Map, Record, RecordKind, Step, Value, RESULT};

use crate::machine::{Machine, Stop};
use crate::output::Output;
use crate::parts::whole_payload;
use crate::program::{Failure, Program};

/// One finished run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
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

/// Runs a program for at most `steps` instructions: its boot, its `main`, and
/// then what the boot deferred.
pub fn run(program: &Program, steps: u64) -> Run {
    let mut machine = Machine::new(program, steps);
    let ending = program_run(program, &mut machine);
    let outcome = match cleaned_up(&mut machine, ending) {
        Ok(ending) => {
            machine.cx.output.stderr.push_str(&ending.report);
            Outcome::Exited(ending.status)
        }
        Err(Stop::OverBudget) => Outcome::OverBudget,
        Err(Stop::Halt(Halt::Unsupported(what))) => Outcome::Unsupported(what),
        Err(Stop::Halt(Halt::Malformed(what))) => Outcome::MachineError(what),
        Err(Stop::Halt(Halt::Fault(fault))) => Outcome::MachineError(fault.to_string()),
    };
    Run {
        outcome,
        output: machine.cx.output,
    }
}

/// The key a run hashes with: the one `NOMI_HASH_SEED` fixes, or else one
/// drawn at random, so that nobody outside the process can choose keys that
/// collide (rt/hashkey.go).
pub(crate) fn hash_key() -> HashKey {
    match std::env::var_os("NOMI_HASH_SEED") {
        Some(seed) => HashKey::from_text(seed.as_encoded_bytes()),
        None => {
            let drawn = RandomState::new();
            HashKey::from_seed(drawn.hash_one(0), drawn.hash_one(1))
        }
    }
}

/// How a program ended.
struct Ending {
    status: i32,
    /// What its failure prints.
    report: String,
}

impl Ending {
    fn failed(report: String) -> Ending {
        Ending { status: 1, report }
    }
}

fn program_run(program: &Program, machine: &mut Machine<'_>) -> Result<Ending, Stop> {
    let faulted = |place: &str, stop| match stop {
        Stop::Halt(Halt::Fault(fault)) => Ok(Ending::failed(format!("{place}{fault}"))),
        stop => Err(stop),
    };
    if let Some((boot, failure)) = program.boot().map_err(Stop::Halt)? {
        let startup = startup(machine).map_err(Stop::Halt)?;
        let result = match machine.call(boot, vec![startup]) {
            Ok(result) => result,
            Err(stop) => return faulted("boot() failed: ", stop),
        };
        let malformed = || Stop::Halt(Halt::malformed(format!("a boot answered {result:?}")));
        let record = result.as_variant();
        let record = record.filter(|r| r.variant_of(RESULT).is_some());
        let record = record.ok_or_else(malformed)?;
        if record.variant_of(RESULT) == Some("Err") {
            return failed(program, machine, record, &failure);
        }
        let app = whole_payload(record);
        let app = app.as_ref().and_then(Value::as_record).filter(|app| {
            let kind = app.desc().kind;
            matches!(kind, RecordKind::Struct | RecordKind::Anon)
        });
        machine.cx.app = Some(app.ok_or_else(malformed)?.clone());
    }
    let main = program.main().map_err(Stop::Halt)?;
    let result = match machine.call(main, Vec::new()) {
        Ok(result) => result,
        Err(stop) => return faulted("", stop),
    };
    let record = result.as_variant();
    match record.filter(|r| r.variant_of(RESULT) == Some("Err")) {
        Some(record) => failed(program, machine, record, &program.main_failure()),
        None => Ok(Ending {
            status: 0,
            report: String::new(),
        }),
    }
}

/// What the boot is given: the process's environment, no arguments, and the
/// scope the program's tasks run on.
fn startup(machine: &Machine<'_>) -> Result<Value, Halt> {
    let mut env = Map::default();
    for (name, value) in std::env::vars_os() {
        let [name, value] = [name, value].map(|text| Value::string(&*text.to_string_lossy()));
        let mut find = Find::new(machine.cx.hash_key, env, name);
        // No impl takes part in a String key.
        env = match find.step(&(), None)? {
            Step::Done(found) => find.put(found, value),
            Step::Call(never, _) => match never {},
        };
    }
    let scope = Value::Handle("concurrency.ConcurrentScope".into());
    let args = Value::List(List::EMPTY);
    Ok(machine.cx.program.prelude.startup(env, args, scope))
}

/// Reports the `Err` that the boot or `main` returned.
fn failed(
    program: &Program,
    machine: &mut Machine<'_>,
    record: &Record,
    failure: &Failure,
) -> Result<Ending, Stop> {
    let malformed = |what: &str| Stop::Halt(Halt::malformed(what));
    let payload = whole_payload(record).ok_or_else(|| malformed("an Err of nothing"))?;
    let unsupported = |what: &str| Err(Stop::Halt(Halt::unsupported(what)));
    let fields = payload.as_record();
    if fields.is_some_and(|r| *r.desc().name == *"assertions.AssertionFailure") {
        return unsupported("report of an assertion");
    }
    if failure.exits {
        let field = |name| fields.and_then(|r| r.field_named(name));
        return match (field("code"), field("message")) {
            (Some(Value::Int(code)), Some(Value::String(message))) => Ok(Ending {
                status: code.saturated() as i32,
                report: message.to_string(),
            }),
            _ => Err(malformed("an Exit without a code and a message")),
        };
    }
    let render = failure.render.and_then(|sym| program.resolve(sym).ok());
    let Some(render) = render else {
        return unsupported("render Row");
    };
    match machine.call(render, vec![payload]) {
        Ok(Value::String(text)) => Ok(Ending::failed(format!("error: {}", &*text))),
        Ok(other) => Err(malformed(&format!("a failure rendered {other:?}"))),
        Err(Stop::Halt(Halt::Fault(fault))) => Ok(Ending::failed(fault.to_string())),
        Err(stop) => Err(stop),
    }
}

/// Runs what the boot deferred, the last first, and adds what fails to the
/// program's end (`RunBootCleanup` in rt/startup.go). A program that stopped
/// where the engine cannot go on runs none of it.
fn cleaned_up(machine: &mut Machine<'_>, ending: Result<Ending, Stop>) -> Result<Ending, Stop> {
    let mut ending = ending?;
    let mut failures = Vec::new();
    while let Some(deferred) = machine.cx.boot_cleanup.pop() {
        match machine.finish(deferred.call) {
            Ok(_) => {}
            Err(Stop::Halt(Halt::Fault(fault))) => {
                failures.push(fault.of_cleanup(deferred.line).to_string());
            }
            Err(stop) => return Err(stop),
        }
    }
    if !failures.is_empty() {
        let failures = failures.join("; cleanup error: ");
        ending = match ending {
            Ending { status: 0, report } if report.is_empty() => Ending::failed(failures),
            Ending { status, report } => Ending {
                status,
                report: format!("{report}; cleanup error: {failures}"),
            },
        };
    }
    if !ending.report.is_empty() {
        ending.report.push('\n');
    }
    Ok(ending)
}

#[cfg(test)]
mod tests {
    use nomi_image::{Temp, ValShape};

    use super::*;
    use crate::testing::{Body, Build};

    fn outcome(program: &Program) -> (Outcome, String, String) {
        let ran = run(program, 10_000);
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
        b.main(main);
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
        b.main(main);
        // The deferred call has the field that was in force at the `defer`.
        assert_eq!(outcome(&b.program()).1, "replaced\napp\nreplaced\napp\n");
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
        b.main(main);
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
        b.main(main);
        match outcome(&b.program()).0 {
            Outcome::MachineError(what) => assert!(what.contains("name is not published")),
            other => panic!("{other:?}"),
        }
    }
}
