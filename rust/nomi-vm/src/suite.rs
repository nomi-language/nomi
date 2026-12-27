//! Runs the tests of an image and reports them, as `nomi test` does
//! (internal/vm/testrun.go, and `RunTestCases` in rt/testreport.go).
//!
//! Every test runs before the report is written. The report of a run the
//! engine could not finish would be a part of one, so there is none then.

use std::rc::Rc;

use nomi_image::{FuncId, Pos, TestCase, TestGroup};
use nomi_report::{report_run, Case, EarlyReturnFailure, Failure};
use nomi_rt::{Halt, Value};

use crate::assertion::Verdict;
use crate::frame::Ready;
use crate::machine::{Machine, Stop};
use crate::native::Cx;
use crate::output::Output;
use crate::program::Program;
use crate::render;
use crate::run::{boot, clean_up, ended, run_main, Outcome, Run};
use crate::scope::Runs;

/// One image of a report.
pub struct Unit {
    pub program: Program,
    /// Its `main` runs before its tests.
    pub main: bool,
}

/// Runs the tests of `units` in order, each unit for at most `steps`
/// instructions, and prints one report of them all. `label` is the file a
/// report names before each test, or "".
pub fn run_tests(units: &[Unit], label: &str, steps: u64) -> Run {
    let mut output = Output::default();
    let mut cases = Vec::new();
    for unit in units {
        let mut machine = Machine::new(&unit.program, steps);
        let ran = run_unit(&mut machine, unit, &mut cases);
        output.stdout.push_str(&machine.cx.output.stdout);
        output.stderr.push_str(&machine.cx.output.stderr);
        if let Err(stop) = ran {
            let outcome = ended(stop);
            return Run { outcome, output };
        }
    }
    if cases.is_empty() {
        let outcome = Outcome::MachineError("the image holds no test".to_owned());
        return Run { outcome, output };
    }
    let mut report = Vec::new();
    let failed = report_run(&mut report, false, label, &cases);
    output.stdout.push_str(&String::from_utf8_lossy(&report));
    Run {
        outcome: Outcome::Exited(failed.into()),
        output,
    }
}

fn run_unit(machine: &mut Machine<'_>, unit: &Unit, cases: &mut Vec<Case>) -> Result<(), Stop> {
    if unit.main {
        let ending = run_main(&unit.program, machine)?;
        if ending.status != 0 || !ending.report.is_empty() {
            // The report would not say so.
            let what = format!("main failed before its tests: {}", ending.report.trim_end());
            return Err(Stop::Halt(Halt::malformed(what)));
        }
    }
    for test in unit.program.tests() {
        cases.push(run_case(machine, test)?);
    }
    Ok(())
}

/// Runs one test: its group's boot, its body, and what the boot deferred.
/// What it prints goes to its case, and it has the app fields of its own boot
/// alone.
fn run_case(machine: &mut Machine<'_>, test: &TestCase) -> Result<Case, Stop> {
    machine.cx.app = None;
    let capture = machine.cx.open_case();
    let failure = match run_body(machine, test) {
        Err(Stop::Halt(Halt::Fault(fault))) => Some(Failure::Fault(fault.to_string())),
        ended => ended?,
    };
    let failure = match (failure, clean_up(machine)?) {
        (None, cleanup) => cleanup.map(Failure::Fault),
        (Some(Failure::Fault(text)), Some(cleanup)) => {
            Some(Failure::Fault(format!("{text}; cleanup: {cleanup}")))
        }
        // A report of its own says nothing of the cleanup.
        (failure, _) => failure,
    };
    let printed = machine.cx.close(capture).map_err(Stop::Halt)?;
    Ok(Case {
        name: machine.cx.program.str(test.name).to_string(),
        failure,
        output: printed.out.into_bytes(),
        rows: machine.cx.rows.take(),
    })
}

fn run_body(machine: &mut Machine<'_>, test: &TestCase) -> Result<Option<Failure>, Stop> {
    if let Some(failure) = run_boot(machine, test.func, &test.group)? {
        return Ok(Some(failure));
    }
    let body = Ready::Nomi(Runs::Test(test.func).into(), Vec::new());
    machine.finish(body)?;
    Ok(match machine.cx.verdict.take() {
        None => None,
        Some(Verdict::Assertion(failure)) => Some(Failure::Assertion(failure)),
        Some(Verdict::Early { line, expr, value }) => {
            Some(early(machine, test.func, line.into(), expr, value)?)
        }
    })
}

/// Runs the boot of a test's group, when it has one. A boot that answers an
/// `Err` ends the test as a `try` on the boot's line would.
fn run_boot(
    machine: &mut Machine<'_>,
    body: FuncId,
    group: &TestGroup,
) -> Result<Option<Failure>, Stop> {
    let Some(sym) = group.boot else {
        return Ok(None);
    };
    let program = machine.cx.program;
    let startup = group
        .startup
        .ok_or_else(|| Halt::malformed("a boot with no startup"));
    let resolved = startup.and_then(|s| Ok((program.resolve(sym)?, program.resolve(s)?)));
    let (func, startup) = resolved.map_err(Stop::Halt)?;
    let startup = machine.call(startup, Vec::new())?;
    match boot(machine, func, startup)? {
        Ok(()) => Ok(None),
        Err(result) => {
            let text = program.str(group.boot_text).to_string();
            early(machine, body, group.boot_line.into(), text, result).map(Some)
        }
    }
}

/// The failure of a test that `value` ended, which reads as a row does.
fn early(
    machine: &mut Machine<'_>,
    body: FuncId,
    line: i64,
    expr: String,
    value: Value,
) -> Result<Failure, Stop> {
    let row = Rc::new(move |cx: &mut Cx<'_>, _: Pos, args: Vec<Value>| {
        let [value] = &args[..] else {
            return Err(Halt::malformed("a row of no value"));
        };
        render::row(cx, value, body)
    });
    let text = machine.finish(Ready::Native(row, Pos::default(), vec![value]))?;
    let wrong = || Stop::Halt(Halt::malformed(format!("a row that reads {text:?}")));
    Ok(Failure::EarlyReturn(EarlyReturnFailure {
        line,
        expr,
        value: text.as_str().ok_or_else(wrong)?.to_string(),
    }))
}

#[cfg(test)]
mod tests;
