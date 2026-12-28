//! Runs the tests of an image and reports them, as `nomi test` does
//! (internal/vm/testrun.go, and `RunTestCases` in rt/testreport.go).
//!
//! Every test runs before the report is written. The report of a run the
//! engine could not finish would be a part of one, so there is none then.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nomi_host::{Display, FileSystem};
use nomi_image::{FuncId, Pos, TestCase, TestGroup};
use nomi_report::{case_label, report_run, Case, EarlyReturnFailure, Failure};
use nomi_rt::{Halt, Shared, Value};

use crate::assertion::Verdict;
use crate::frame::Ready;
use crate::native::Cx;
use crate::output::Output;
use crate::program::Program;
use crate::render;
use crate::run::{boot, clean_up, ended, run_main, Outcome, Ran};
use crate::schedule::{Clock, MainLine, Stop};
use crate::scope::Runs;

/// One image of a report.
pub struct Unit {
    pub program: Program,
    /// Its `main` runs before its tests.
    pub main: bool,
    /// The file a report names before each of its tests, or "".
    pub label: String,
    /// The file system it starts from.
    pub files: Shared<FileSystem>,
    /// What its `main` and its tests draw on.
    pub display: Option<Shared<Display>>,
}

/// Runs the tests of `units` in order, each unit for at most `steps`
/// instructions and each test for at most `limit` of the machine's time, and
/// prints one report of them all. `clock` is for `main` and for each test
/// whose group names none.
pub fn run_tests(units: &[Unit], limit: Option<Duration>, steps: u64, clock: Clock) -> Ran {
    let mut output = Output::default();
    let mut cases = Vec::new();
    for unit in units {
        let mut line = MainLine::new(&unit.program, steps);
        line.world.set_clock(clock);
        line.world.files = unit.files.clone();
        line.world.display = unit.display.clone();
        let ran = run_unit(&mut line, clock, limit, unit, &mut cases);
        let printed = std::mem::take(&mut *line.world.output());
        output.stdout.push_str(&printed.stdout);
        output.stderr.push_str(&printed.stderr);
        if let Err(stop) = ran {
            let outcome = ended(stop);
            return Ran { outcome, output };
        }
    }
    if cases.is_empty() {
        let outcome = Outcome::MachineError("the image holds no test".to_owned());
        return Ran { outcome, output };
    }
    let mut report = Vec::new();
    let failed = report_run(&mut report, false, "", &cases);
    output.stdout.push_str(&String::from_utf8_lossy(&report));
    Ran {
        outcome: Outcome::Exited(failed.into()),
        output,
    }
}

fn run_unit(
    line: &mut MainLine<'_>,
    clock: Clock,
    limit: Option<Duration>,
    unit: &Unit,
    cases: &mut Vec<Case>,
) -> Result<(), Stop> {
    if unit.main {
        let ending = run_main(&unit.program, line)?;
        if ending.status != 0 || !ending.report.is_empty() {
            // The report would not say so.
            let what = format!("main failed before its tests: {}", ending.report.trim_end());
            return Err(Stop::Halt(Halt::malformed(what)));
        }
    }
    for test in unit.program.tests() {
        let name = case_label(&unit.label, unit.program.str(test.name));
        line.deadline = limit.map(|limit| Instant::now() + limit);
        cases.push(match run_case(line, clock, test) {
            Err(Stop::OverTime) => {
                let what = format!("a test that runs past its time limit: {name}");
                return Err(Stop::Halt(Halt::unsupported(what)));
            }
            ran => Case { name, ..ran? },
        });
    }
    Ok(())
}

/// Runs one test: its group's boot, its body, the end of its tasks, and what
/// the boot deferred. The caller names the case.
/// What it prints goes to its case, and it has the app fields of its own boot
/// alone.
fn run_case(line: &mut MainLine<'_>, clock: Clock, test: &TestCase) -> Result<Case, Stop> {
    let clock = match test.group.virtual_clock {
        true => Clock::Virtual,
        false => clock,
    };
    line.start_test(clock);
    if test.group.virtual_clock {
        line.world.start_in_2000();
    }
    line.world.publish(None);
    let capture = line.own.captures.open_case();
    let failure = match run_body(line, test) {
        Err(Stop::Halt(Halt::Fault(fault))) => Some(Failure::Fault(fault.to_string())),
        ended => ended?,
    };
    line.drain()?;
    let failure = match (failure, clean_up(line)?) {
        (None, cleanup) => cleanup.map(Failure::Fault),
        (Some(Failure::Fault(text)), Some(cleanup)) => {
            Some(Failure::Fault(format!("{text}; cleanup: {cleanup}")))
        }
        // A report of its own says nothing of the cleanup.
        (failure, _) => failure,
    };
    let printed = line.own.captures.close(&capture);
    Ok(Case {
        name: String::new(),
        failure,
        output: printed.out.into_bytes(),
        rows: printed.rows,
    })
}

fn run_body(line: &mut MainLine<'_>, test: &TestCase) -> Result<Option<Failure>, Stop> {
    if let Some(failure) = run_boot(line, test.func, &test.group)? {
        return Ok(Some(failure));
    }
    let body = Ready::Nomi(Runs::Test(test.func).into(), Vec::new());
    line.finish(body)?;
    Ok(match line.own.verdict.take() {
        None => None,
        Some(Verdict::Assertion(failure)) => Some(Failure::Assertion(failure)),
        Some(Verdict::Early {
            line: at,
            expr,
            value,
        }) => Some(early(line, test.func, at.into(), expr, value)?),
    })
}

/// Runs the boot of a test's group, when it has one. A boot that answers an
/// `Err` ends the test as a `try` on the boot's line would.
fn run_boot(
    line: &mut MainLine<'_>,
    body: FuncId,
    group: &TestGroup,
) -> Result<Option<Failure>, Stop> {
    let Some(sym) = group.boot else {
        return Ok(None);
    };
    let program = line.world.program;
    let startup = group
        .startup
        .ok_or_else(|| Halt::malformed("a boot with no startup"));
    let resolved = startup.and_then(|s| Ok((program.resolve(sym)?, program.resolve(s)?)));
    let (func, startup) = resolved.map_err(Stop::Halt)?;
    let startup = line.call(startup, Vec::new())?;
    match boot(line, func, startup)? {
        Ok(()) => Ok(None),
        Err(result) => {
            let text = program.str(group.boot_text).to_string();
            early(line, body, group.boot_line.into(), text, result).map(Some)
        }
    }
}

/// The failure of a test that `value` ended, which reads as a row does.
fn early(
    line: &mut MainLine<'_>,
    body: FuncId,
    at: i64,
    expr: String,
    value: Value,
) -> Result<Failure, Stop> {
    let row = Arc::new(move |cx: &mut Cx<'_>, _: Pos, args: Vec<Value>| {
        let [value] = &args[..] else {
            return Err(Halt::malformed("a row of no value"));
        };
        render::row(cx, value, body)
    });
    let text = line.finish(Ready::Native(row, Pos::default(), vec![value]))?;
    let wrong = || Stop::Halt(Halt::malformed(format!("a row that reads {text:?}")));
    Ok(Failure::EarlyReturn(EarlyReturnFailure {
        line: at,
        expr,
        value: text.as_str().ok_or_else(wrong)?.to_string(),
    }))
}

#[cfg(test)]
mod tests;
