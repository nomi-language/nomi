//! Runs the tests of an image and reports them, as `nomi test` does
//! (internal/vm/testrun.go, and `RunTestCases` in rt/testreport.go).
//!
//! Every test runs before the report is written. The report of a run the
//! engine could not finish would be a part of one, so there is none then.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nomi_host::{Display, FileSystem};
use nomi_image::{FuncId, Pos, TestCase, TestGroup};
use nomi_report::{case_label, report_run, Case, EarlyReturnFailure, Failure};
use nomi_rt::{Halt, Shared, Value};

use crate::assertion::Verdict;
use crate::drive::Drive;
use crate::frame::Ready;
use crate::native::Cx;
use crate::output::Output;
use crate::program::Program;
use crate::render;
use crate::run::{boot, clean_up, ended, run_main, Outcome, Ran};
use crate::schedule::{Clock, MainLine, Pace, Stop};
use crate::scope::Runs;
use crate::world::{locked, Host, World};

/// One image of a report.
pub struct Unit {
    pub program: Shared<Program>,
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
/// prints one report of them all. The clock of `pace` is for `main` and for
/// each test whose group names none.
pub fn run_tests(
    units: &[Unit],
    limit: Option<Duration>,
    steps: u64,
    pace: impl Into<Pace>,
) -> Ran {
    let pace = pace.into();
    let (kept, _) = Output::kept();
    let output = || std::mem::take(&mut *locked(&kept));
    let mut cases = Vec::new();
    for unit in units {
        let to = kept.clone();
        let host = Host {
            files: unit.files.clone(),
            display: unit.display.clone(),
            output: Some(Box::new(move |on, text| locked(&to).write(on, text))),
            ..Host::default()
        };
        let world = World::new(unit.program.clone(), steps, pace, host);
        let line = MainLine::new(Shared::new(world));
        let drive = Drive::start(line.world.clone(), run_unit(line, pace.clock, limit, unit));
        drive.finish(pace.workers);
        match drive.take().unwrap_or_else(|| Err(Stop::unended())) {
            Ok(ran) => cases.extend(ran),
            Err(stop) => {
                return Ran {
                    outcome: ended(stop),
                    output: output(),
                };
            }
        }
    }
    if cases.is_empty() {
        let outcome = Outcome::MachineError("the image holds no test".to_owned());
        return Ran {
            outcome,
            output: output(),
        };
    }
    let mut report = Vec::new();
    let failed = report_run(&mut report, false, "", &cases);
    let mut output = output();
    output.stdout.push_str(&String::from_utf8_lossy(&report));
    Ran {
        outcome: Outcome::Exited(failed.into()),
        output,
    }
}

fn run_unit(
    mut line: MainLine,
    clock: Clock,
    limit: Option<Duration>,
    unit: &Unit,
) -> impl Future<Output = Result<Vec<Case>, Stop>> + Send + 'static {
    let (main, label) = (unit.main, unit.label.clone());
    async move {
        if main {
            let ending = run_main(&mut line).await?;
            if ending.status != 0 || !ending.report.is_empty() {
                // The report would not say so.
                let what = format!("main failed before its tests: {}", ending.report.trim_end());
                return Err(Stop::Halt(Halt::malformed(what)));
            }
        }
        let program = line.world.program.clone();
        let mut cases = Vec::new();
        for test in program.tests() {
            let name = case_label(&label, program.str(test.name));
            let deadline = limit.map(|limit| Instant::now() + limit);
            line.world
                .schedule(|scheduler| scheduler.deadline = deadline);
            cases.push(match run_case(&mut line, clock, test).await {
                Err(Stop::OverTime) => {
                    let what = format!("a test that runs past its time limit: {name}");
                    return Err(Stop::Halt(Halt::unsupported(what)));
                }
                ran => Case { name, ..ran? },
            });
        }
        Ok(cases)
    }
}

/// Runs one test: its group's boot, its body, the end of its tasks, and what
/// the boot deferred. The caller names the case.
/// What it prints goes to its case, and it has the app fields of its own boot
/// alone.
async fn run_case(line: &mut MainLine, clock: Clock, test: &TestCase) -> Result<Case, Stop> {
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
    let failure = match run_body(line, test).await {
        Err(Stop::Halt(Halt::Fault(fault))) => Some(Failure::Fault(fault.to_string())),
        ended => ended?,
    };
    line.drain().await?;
    let failure = match (failure, clean_up(line).await?) {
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

async fn run_body(line: &mut MainLine, test: &TestCase) -> Result<Option<Failure>, Stop> {
    if let Some(failure) = run_boot(line, test.func, &test.group).await? {
        return Ok(Some(failure));
    }
    let body = Ready::Nomi(Runs::Test(test.func).into(), Vec::new());
    line.finish(body).await?;
    Ok(match line.own.verdict.take() {
        None => None,
        Some(Verdict::Assertion(failure)) => Some(Failure::Assertion(failure)),
        Some(Verdict::Early {
            line: at,
            expr,
            value,
        }) => Some(early(line, test.func, at.into(), expr, value).await?),
    })
}

/// Runs the boot of a test's group, when it has one. A boot that answers an
/// `Err` ends the test as a `try` on the boot's line would.
async fn run_boot(
    line: &mut MainLine,
    body: FuncId,
    group: &TestGroup,
) -> Result<Option<Failure>, Stop> {
    let Some(sym) = group.boot else {
        return Ok(None);
    };
    let program = line.world.program.clone();
    let startup = group
        .startup
        .ok_or_else(|| Halt::malformed("a boot with no startup"));
    let resolved = startup.and_then(|s| Ok((program.resolve(sym)?, program.resolve(s)?)));
    let (func, startup) = resolved.map_err(Stop::Halt)?;
    let startup = line.call(startup, Vec::new()).await?;
    match boot(line, func, startup).await? {
        Ok(()) => Ok(None),
        Err(result) => {
            let text = program.str(group.boot_text).to_string();
            let failure = early(line, body, group.boot_line.into(), text, result);
            failure.await.map(Some)
        }
    }
}

/// The failure of a test that `value` ended, which reads as a row does.
async fn early(
    line: &mut MainLine,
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
    let text = line.finish(Ready::Native(row, Pos::default(), vec![value]));
    let text = text.await?;
    let wrong = || Stop::Halt(Halt::malformed(format!("a row that reads {text:?}")));
    Ok(Failure::EarlyReturn(EarlyReturnFailure {
        line: at,
        expr,
        value: text.as_str().ok_or_else(wrong)?.to_string(),
    }))
}

#[cfg(test)]
mod tests;
