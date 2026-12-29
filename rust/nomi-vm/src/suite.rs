//! Runs the tests of an image and reports them, as `nomi test` does
//! (internal/vm/testrun.go, and `RunTestCases` in rt/testreport.go).
//!
//! Every test runs before the report is written. A test that meets something
//! the engine does not implement is blocked, and the others run. When the
//! engine cannot go on for another reason there is no report, since what it
//! has would be a part of one.

use std::sync::Arc;
use std::time::Duration;

use nomi_host::{Display, FileSystem, Standard};
use nomi_image::{FuncId, Pos, TestCase, TestGroup};
use nomi_report::{Blocked, Case, EarlyReturnFailure, Failure, Reporter};
use nomi_rt::{Halt, Shared, Value, Values};

use crate::assertion::Verdict;
use crate::drive::Drive;
use crate::frame::Ready;
use crate::limit;
use crate::native::Cx;
use crate::output::Output;
use crate::program::Program;
use crate::render;
use crate::run::{boot, clean_up, ended, run_main, Outcome, Ran};
use crate::schedule::{Clock, MainLine, Pace, Stop};
use crate::scope::Runs;
use crate::stopper::Stopper;
use crate::world::{locked, Host, World};

/// What a report covers, in its order.
pub enum TestFile {
    Image(Unit),
    /// One that did not load, as the report says it.
    Failed(Vec<u8>),
}

/// The image of a test file.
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
    /// What can stop its run.
    pub stopper: Stopper,
}

/// What a run of tests came to.
pub struct Tested {
    /// Its status and its report.
    pub ran: Ran,
    /// What the first test that is blocked met, when one is.
    pub blocked: Option<String>,
}

/// A run that did not get to its report.
impl From<Ran> for Tested {
    fn from(ran: Ran) -> Tested {
        Tested { ran, blocked: None }
    }
}

/// The tests of one image that ran, in its order.
#[derive(Default)]
pub struct Cases {
    pub cases: Vec<Case>,
    /// What the first test that is blocked met, when one is.
    pub blocked: Option<String>,
    /// What was printed outside every test.
    pub output: Output,
}

/// Runs the tests of `unit` that `only` names, or all, for at most `steps`
/// instructions and each for at most `limit` of the machine's time. The clock
/// of `pace` is for `main` and for each test whose group names none. An error
/// is the run of an engine that could not go on, which has no report.
pub fn run_unit(
    unit: &Unit,
    only: Option<Vec<String>>,
    limit: Option<Duration>,
    steps: u64,
    pace: impl Into<Pace>,
) -> Result<Cases, Ran> {
    let pace = pace.into();
    let (kept, sink) = Output::kept();
    let host = Host {
        files: unit.files.clone(),
        display: unit.display.clone(),
        output: Some(sink),
        stopper: unit.stopper.clone(),
        ..Host::default()
    };
    let world = World::new(unit.program.clone(), steps, pace, host);
    let line = MainLine::new(Shared::new(world));
    let drive = Drive::start(
        line.world.clone(),
        run_cases(line, pace.clock, limit, unit.main, only, false),
    );
    drive.finish(pace.workers);
    let ran = drive.take().unwrap_or_else(|| Err(Stop::unended()));
    let output = std::mem::take(&mut *locked(&kept));
    match ran {
        Ok(ran) => Ok(Cases { output, ..ran }),
        Err(stop) => {
            let outcome = ended(stop);
            Err(Ran { outcome, output })
        }
    }
}

/// Runs the tests of `files` in order, each as [`run_unit`] does, and prints
/// one report of them all.
pub fn run_tests(
    files: &[TestFile],
    limit: Option<Duration>,
    steps: u64,
    pace: impl Into<Pace>,
) -> Tested {
    let pace = pace.into();
    let mut output = Output::default();
    let mut blocked = None;
    let mut ran = Vec::new();
    for file in files {
        let TestFile::Image(unit) = file else {
            ran.push(Vec::new());
            continue;
        };
        let (more, stopped) = match run_unit(unit, None, limit, steps, pace) {
            Ok(image) => {
                blocked = blocked.or(image.blocked);
                ran.push(image.cases);
                (image.output, None)
            }
            Err(ran) => (ran.output, Some(ran.outcome)),
        };
        output.stdout.extend(more.stdout);
        output.stderr.extend(more.stderr);
        if let Some(outcome) = stopped {
            return Ran { outcome, output }.into();
        }
    }
    let mut all = files.iter().zip(&ran);
    if all.all(|(file, cases)| matches!(file, TestFile::Image(_)) && cases.is_empty()) {
        let outcome = Outcome::MachineError("the image holds no test".to_owned());
        return Ran { outcome, output }.into();
    }
    let mut reporter = Reporter::new(&mut output.stdout, false);
    for (file, cases) in files.iter().zip(&ran) {
        match file {
            TestFile::Image(unit) => reporter.cases(&unit.label, cases),
            TestFile::Failed(report) => reporter.failed_file(report),
        }
    }
    let outcome = Outcome::Exited(reporter.summary().into());
    let ran = Ran { outcome, output };
    Tested { ran, blocked }
}

async fn run_cases(
    mut line: MainLine,
    clock: Clock,
    limit: Option<Duration>,
    main: bool,
    only: Option<Vec<String>>,
    shown: bool,
) -> Result<Cases, Stop> {
    if main {
        let ending = run_main(&mut line).await?;
        if ending.status != 0 || !ending.report.is_empty() {
            // The report would not say so.
            let what = format!("main failed before its tests: {}", ending.report.trim_end());
            return Err(Stop::Halt(Halt::malformed(what)));
        }
    }
    let program = line.world.program.clone();
    let mut ran = Cases::default();
    for test in program.tests() {
        let name = &**program.str(test.name);
        if only
            .as_ref()
            .is_some_and(|only| !only.iter().any(|n| n == name))
        {
            continue;
        }
        let (case, blocked) = run_case(&mut line, clock, limit, shown, test).await?;
        ran.blocked = ran.blocked.or(blocked);
        ran.cases.push(case);
    }
    Ok(ran)
}

/// What a run of tests prints when it is over, and whether it failed.
pub type Reports = Shared<dyn Fn(&[Case]) -> (Vec<u8>, bool) + Send + Sync>;

/// The report that `nomi test` prints. `label` is the file that it names
/// before each test, or "". What the tests printed was in the program's output
/// as they printed it, and is not in the report again.
pub fn text_report(label: String) -> Reports {
    Shared::new(move |cases: &[Case]| {
        let mut cases = cases.to_vec();
        cases.iter_mut().for_each(|case| case.output.clear());
        let mut report = Vec::new();
        let mut reporter = Reporter::new(&mut report, false);
        reporter.cases(&label, &cases);
        let failed = reporter.summary();
        (report, failed)
    })
}

/// Runs the tests of one image that `only` names, or all, and writes what
/// `reports` says of them as output of the program. What a test prints is
/// there as it is printed.
pub(crate) async fn run_to_report(
    line: MainLine,
    clock: Clock,
    main: bool,
    only: Option<Vec<String>>,
    reports: Reports,
) -> Outcome {
    let world = line.world.clone();
    let ran = match run_cases(line, clock, None, main, only, true).await {
        Ok(ran) => ran,
        Err(stop) => return ended(stop),
    };
    let (report, failed) = reports(&ran.cases);
    world.write(Standard::Output, &report);
    Outcome::Exited(failed.into())
}

/// Runs one test for at most `limit`, and answers what blocked it, when
/// something did. What it prints goes to its case, and to the program's output
/// too when it is `shown`. It has the app fields of its own boot alone.
async fn run_case(
    line: &mut MainLine,
    clock: Clock,
    limit: Option<Duration>,
    shown: bool,
    test: &TestCase,
) -> Result<(Case, Option<String>), Stop> {
    let clock = match test.group.virtual_clock {
        true => Clock::Virtual,
        false => clock,
    };
    line.allow(limit);
    line.start_test(clock);
    if test.group.virtual_clock {
        line.world.start_in_2000();
    }
    line.world.publish(None);
    let capture = line.own.captures.open_case(shown);
    let captures = line.own.captures.clone();
    let (mut blocked, mut late, mut was_asked) = (None, None, false);
    let mut ended = run_whole(line, test).await;
    let failure = loop {
        match ended {
            Ok(failure) => break late.or(failure),
            Err(Stop::Halt(Halt::Unsupported(what))) => {
                blocked.get_or_insert(what);
            }
            Err(Stop::OverTime(stack)) => {
                let limit = limit.unwrap_or_default();
                let text = limit::reached(&line.world.program, test.func, limit, &stack);
                late.get_or_insert(Failure::Fault(text));
            }
            Err(Stop::Asked) => was_asked = true,
            Err(stop) => return Err(stop),
        }
        // Nothing of it goes on, but what its boot deferred still runs, as
        // after a test that fails. How that ends says no more of the test.
        line.allow(limit);
        line.world.abandon_tasks();
        line.own.captures.clone_from(&captures);
        line.can_be_stopped(false);
        ended = clean_up(line).await.map(|_| None);
    };
    if was_asked {
        return Err(Stop::Asked);
    }
    let printed = line.own.captures.close(&capture);
    let case = Case {
        name: line.world.program.str(test.name).to_string(),
        failure,
        output: printed.out,
        rows: printed.rows,
        blocked: blocked.as_ref().map(|what| Blocked {
            why: format!("unsupported: {what}"),
            line: None,
        }),
    };
    Ok((case, blocked))
}

/// Runs a test's group's boot, its body, the end of its tasks, and what the
/// boot deferred. Answers how it failed.
async fn run_whole(line: &mut MainLine, test: &TestCase) -> Result<Option<Failure>, Stop> {
    let failure = match run_body(line, test).await {
        Err(Stop::Halt(Halt::Fault(fault))) => Some(Failure::Fault(fault.to_string())),
        ended => ended?,
    };
    line.can_be_stopped(false);
    line.drain().await?;
    Ok(match (failure, clean_up(line).await?) {
        (None, cleanup) => cleanup.map(Failure::Fault),
        (Some(Failure::Fault(text)), Some(cleanup)) => {
            Some(Failure::Fault(format!("{text}; cleanup: {cleanup}")))
        }
        // A report of its own says nothing of the cleanup.
        (failure, _) => failure,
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
    let row = Arc::new(move |cx: &mut Cx<'_>, _: Pos, args: Values| {
        let [value] = &args[..] else {
            return Err(Halt::malformed("a row of no value"));
        };
        render::row(cx, value, body)
    });
    let text = line.finish(Ready::Native(row, Pos::default(), [value].into()));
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
