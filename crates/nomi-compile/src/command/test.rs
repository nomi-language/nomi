//! `nomi test`: runs the tests of a file, or of each file below a directory,
//! and reports them.
//!
//! The files' tests run one file at a time, in order. What a file's run needs
//! is made ahead of it, on other threads, while the tests of the files before
//! it run (`super::ahead`). So a file, what it imports and what it embeds may
//! be read before an earlier file's tests have ended: a test that writes any of
//! these for a later file does not count on that file to see it.
//!
//! A file none of whose tests is to run is read and not compiled, when what
//! was kept says so of the whole program (`super::kept`, [`super::passes`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use nomi_check::diagnostic::Diagnostic;
use nomi_check::render::Report as Said;
use nomi_effects::Cases as Walks;
use nomi_host::{is_colored, FileSystem};
use nomi_project::files::slashed;
use nomi_regex::Regex;
use nomi_report::{Blocked, Case, Counts, LoadFailure, Reporter};
use nomi_text::path::has_drive;
use nomi_text::quote::quote;
use nomi_vm::{
    run_unit, write_standard, Cases, Clock, Outcome, Output, Program, Standard, Stopper, Unit,
};

use super::ahead::ahead;
use super::files::{self, shown};
use super::kept::{Found, Known};
use super::passes::{Decided, Pass, Passes, Which};
use super::program::{checked, read, read_std, warn, For, Missing, Unmade};
use super::watch::watch;
use super::{is_flag, takes_all_calls, unknown_flag, Ended, Words};
use crate::cases::{listed, nearest, on_line, Place};
use crate::load::test_directory;
use crate::records::{self, Tested};
use crate::{lines, Compiled};

pub const USAGE: &str = "usage: nomi test [path] [--line N] [--run <regexp>] [--reaching <file>:<line>] [--format text|json] [--timeout <duration>] [--all | --changed] [--watch]";

/// How long each test may run unless the command says.
const LIMIT: Duration = Duration::from_secs(10);

/// The tests that a run is of.
#[derive(Clone, Default)]
struct Selection {
    line: Option<i64>,
    name: Option<Arc<Regex>>,
}

/// A line of a file, whose path is whole.
struct Line {
    file: PathBuf,
    line: i64,
}

/// The file and the line that `<file>:<line>` names. The colon of a drive of
/// Windows is the file's, as in `C:/a.nomi:3`.
fn place(at: &str) -> Option<(&str, i64)> {
    let is_whole = has_drive(at) && at[2..].starts_with(['/', '\\']);
    let drive = if is_whole { 2 } else { 0 };
    let (file, line) = at.split_at(drive + at[drive..].find(':')?);
    let line = line[1..].parse().ok().filter(|&x| x > 0)?;
    (!file.is_empty()).then_some((file, line))
}

/// How each file of a run is tested.
#[derive(Default)]
struct How {
    /// How long each test may run.
    limit: Option<Duration>,
    which: Which,
    /// Only the tests whose code reaches the function there run.
    reaching: Option<Line>,
}

struct Options {
    path: String,
    of: Selection,
    is_json: bool,
    is_watched: bool,
    how: How,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut path = None;
    let mut of = Selection::default();
    let mut how = How {
        limit: Some(LIMIT),
        ..How::default()
    };
    let (mut is_json, mut is_watched) = (false, false);
    let usage = || USAGE.to_string();
    let mut words = Words::of(args);
    while let Some(word) = words.next() {
        match word {
            "--line" => {
                let line = words.next().ok_or_else(usage)?;
                let wrong = |_| format!("nomi test: invalid --line {}", quote(line.as_bytes()));
                of.line = Some(line.parse().map_err(wrong)?);
                continue;
            }
            "--all" | "--changed" => {
                let which = match word {
                    "--all" => Which::All,
                    _ => Which::Changed,
                };
                if ![Which::default(), which].contains(&how.which) {
                    return Err(format!(
                        "nomi test: --all and --changed cannot be used together\n{USAGE}"
                    ));
                }
                how.which = which;
                continue;
            }
            "--watch" => {
                is_watched = true;
                continue;
            }
            _ if takes_all_calls(word) => continue,
            _ => {}
        }
        if let Some(pattern) = words.value(word, "--run") {
            let pattern = pattern.ok_or_else(usage)?;
            let wrong = |why| {
                let pattern = quote(pattern.as_bytes());
                format!("nomi test: invalid --run {pattern}: {why}")
            };
            of.name = Some(Arc::new(Regex::compile(pattern).map_err(wrong)?));
        } else if let Some(at) = words.value(word, "--reaching") {
            let at = at.ok_or_else(usage)?;
            let (file, line) = place(at).ok_or_else(|| {
                let at = quote(at.as_bytes());
                format!("nomi test: invalid --reaching {at}: want <file>:<line>")
            })?;
            let file = files::whole(Path::new(file));
            how.reaching = Some(Line { file, line });
        } else if let Some(time) = words.value(word, "--timeout") {
            how.limit = time_limit(time.ok_or_else(usage)?)?;
        } else if let Some(format) = words.value(word, "--format") {
            is_json = match format.ok_or_else(usage)? {
                "text" => false,
                "json" => true,
                other => {
                    let other = quote(other.as_bytes());
                    return Err(format!(
                        "nomi test: unknown test format {other} (want text or json)"
                    ));
                }
            };
        } else if is_flag(word) {
            return Err(unknown_flag("nomi test", word, USAGE));
        } else if path.is_some() {
            let word = quote(word.as_bytes());
            return Err(format!("nomi test: unexpected argument {word}\n{USAGE}"));
        } else {
            path = Some(word.to_string());
        }
    }
    Ok(Options {
        path: path.unwrap_or_else(|| ".".into()),
        of,
        is_json,
        is_watched,
        how,
    })
}

fn time_limit(text: &str) -> Result<Option<Duration>, String> {
    let wrong = || {
        let text = quote(text.as_bytes());
        format!("nomi test: invalid --timeout {text}: want a duration such as 30s, 2m or 500ms, or 0 for no limit")
    };
    let limit = nanoseconds(text).ok_or_else(wrong)?;
    Ok(Some(Duration::from_nanos(limit)).filter(|x| !x.is_zero()))
}

/// The duration `text`, as `1m30s`, `1.5h` or `0`.
fn nanoseconds(text: &str) -> Option<u64> {
    const UNITS: [(&str, u64); 8] = [
        ("ns", 1),
        ("us", 1_000),
        ("µs", 1_000),
        ("μs", 1_000),
        ("ms", 1_000_000),
        ("s", 1_000_000_000),
        ("m", 60_000_000_000),
        ("h", 3_600_000_000_000),
    ];
    let is_negative = text.starts_with('-');
    let mut rest = text.strip_prefix(['-', '+']).unwrap_or(text);
    if rest == "0" {
        return Some(0);
    }
    if rest.is_empty() {
        return None;
    }
    let mut out = 0_u64;
    while !rest.is_empty() {
        let is_number = |c: char| c.is_ascii_digit() || c == '.';
        let end = rest.find(|c| !is_number(c))?;
        let (number, more) = rest.split_at(end);
        let end = more.find(is_number).unwrap_or(more.len());
        let (unit, more) = more.split_at(end);
        let unit = UNITS.iter().find(|x| x.0 == unit)?.1;
        let (whole, part) = number.split_once('.').unwrap_or((number, ""));
        if whole.is_empty() && part.is_empty() || part.contains('.') {
            return None;
        }
        if !whole.is_empty() {
            let whole: u64 = whole.parse().ok()?;
            out = out.checked_add(whole.checked_mul(unit)?)?;
        }
        if !part.is_empty() {
            let part: f64 = format!("0.{part}").parse().ok()?;
            out = out.checked_add((part * unit as f64) as u64)?;
        }
        rest = more;
    }
    let fits = out <= i64::MAX as u64 && (!is_negative || out == 0);
    fits.then_some(out)
}

impl Selection {
    fn is_all(&self) -> bool {
        self.line.is_none() && self.name.is_none()
    }

    /// The tests of `all` that are selected.
    fn of(&self, all: Vec<(String, Place)>) -> Vec<(String, Place)> {
        let mut out = match self.line {
            Some(line) => on_line(all, line),
            None => all,
        };
        if let Some(name) = &self.name {
            out.retain(|x| name.contained_in(&x.0));
        }
        out
    }
}

/// The tests that the text of `file` has, or None when it does not read. What
/// loads the file says why.
fn declared(file: &Path) -> Option<Vec<(String, Place)>> {
    let text = std::fs::read(file).ok()?;
    Some(listed(&files::parse(&text).ok()?))
}

/// The error for a line of `file` that has no test, so that an editor's line
/// that has moved is not a run that passes.
fn none_on_line(file: &Path, line: i64) -> Option<String> {
    let all = declared(file)?;
    let nearest = nearest(&all, line);
    if !on_line(all.clone(), line).is_empty() {
        return None;
    }
    let file = shown(file);
    let help = match nearest {
        Some(nearest) => format!("the nearest test starts on line {nearest}"),
        None => format!("{file} declares no tests"),
    };
    Some(format!("no test at {file}:{line}\nhelp: {help}"))
}

pub fn test(args: &[String]) -> Ended {
    let options = options(args)?;
    if std::env::var_os("NOMI_ENV").is_none() {
        std::env::set_var("NOMI_ENV", "test");
    }
    if !options.is_watched {
        return once(&options, &Stopper::default());
    }
    let path = Path::new(&options.path);
    let unread = |why| format!("nomi test: {}", files::refusal("stat", path, &why));
    path.metadata().map_err(unread)?;
    watch(
        || files::below(path),
        || {
            let tests = files::tests(path).unwrap_or_default();
            tests.iter().flat_map(|x| files::of_a_program(x)).collect()
        },
        |stopper, _| once(&options, stopper),
    )
}

/// Runs the tests that the command's words ask for, until `stopper` stops them.
fn once(options: &Options, stopper: &Stopper) -> Ended {
    let Options {
        path,
        of,
        is_json,
        how,
        ..
    } = options;
    let is_json = *is_json;
    let mut files =
        files::tests(Path::new(path)).map_err(|why| format!("nomi test: {}", why.lines()))?;
    let mut report = Report {
        is_json,
        counts: Counts::default(),
    };
    if files.is_empty() {
        match is_json {
            true => report.summary(),
            false => write_standard(
                Standard::Output,
                format!("no test files found in {}\n", slashed(Path::new(path))).as_bytes(),
            ),
        }
        return Ok(0);
    }
    let whole = files::whole(Path::new(path));
    let mut none = None;
    match (&files[..], of.line) {
        (_, None) => {}
        ([file], Some(line)) => none = none_on_line(file, line),
        (_, Some(line)) => {
            let (path, count) = (slashed(Path::new(path)), files.len());
            return Err(format!(
                "nomi test: --line {line} is a line of one file, and {path} has {count} files with tests\nhelp: name the file: nomi test <file> --line {line}"
            ));
        }
    }
    if let (None, Some(name)) = (&none, &of.name) {
        let name = quote(name.pattern().as_bytes());
        let first = shown(&files[0]);
        files.retain(|x| declared(x).is_none_or(|all| !of.of(all).is_empty()));
        if files.is_empty() {
            none = Some(match of.line {
                Some(line) => format!("no test at {first}:{line} matches --run {name}"),
                None => format!("no test matches --run {name}"),
            });
        }
    }
    if let Some(why) = none {
        if !is_json {
            return Err(format!("nomi test: {why}"));
        }
        // What reads the records sees a file that failed, and no pass.
        report.failed(files.first().unwrap_or(&whole), &Unmade::Other(why));
        report.summary();
        return Ok(1);
    }
    let make = |file: &PathBuf| Ready::of(file, of, how);
    let took = ahead(&files, make, |file, ready| {
        if stopper.is_stopped() {
            return false;
        }
        warn(&ready.warnings);
        match ready.made.and_then(|x| x.run(file, how, stopper)) {
            Ok(ran) => {
                // What was written outside every test is no record's.
                let out = match is_json {
                    true => Standard::Error,
                    false => Standard::Output,
                };
                write_standard(out, &ran.output.stdout);
                write_standard(Standard::Error, &ran.output.stderr);
                report.cases(file, &ran.places, &ran.tests);
            }
            Err(why) => report.failed(file, &why),
        }
        true
    });
    took.map_err(|why| format!("nomi test: {why}"))?;
    let is_nothing = report.counts == Counts::default();
    if let Some(Line { file, line }) = how.reaching.as_ref().filter(|_| is_nothing) {
        // A selection of nothing is no pass.
        let why = format!("no test reaches {}:{line}", shown(file));
        if !is_json {
            return Err(format!("nomi test: {why}"));
        }
        report.failed(file, &Unmade::Other(why));
    }
    report.summary();
    Ok(report.counts.is_failure().into())
}

/// The tests of a file that a run is of.
#[derive(Default)]
struct FileRun {
    places: Vec<(String, Place)>,
    tests: Vec<Tested>,
    /// What was printed outside every test.
    output: Output,
}

/// A file that is ready for its tests to run.
struct Ready {
    /// What the checker warns of in it, which is said when its turn comes.
    warnings: Vec<Said>,
    made: Result<ToRun, Unmade>,
}

/// The tests of a file that `of` selects, and the program that they run in.
struct ToRun {
    places: Vec<(String, Place)>,
    /// Absent when no test is selected.
    made: Option<Made>,
}

struct Made {
    /// Absent when none of its tests is to run.
    program: Option<Program>,
    /// The directory that its tests start in.
    cwd: Option<String>,
    /// The tests to run, or None for all of them.
    only: Option<Vec<String>>,
    plan: Plan,
    passes: Option<Passes>,
    /// Every test that it has.
    names: Vec<String>,
}

impl Ready {
    fn of(file: &Path, of: &Selection, how: &How) -> Ready {
        let mut warnings = Vec::new();
        let made = ToRun::of(file, of, how, &mut warnings);
        Ready { warnings, made }
    }
}

impl ToRun {
    fn of(
        file: &Path,
        of: &Selection,
        how: &How,
        warnings: &mut Vec<Said>,
    ) -> Result<ToRun, Unmade> {
        let std = files::module_at(file);
        let (loaded, cwd) = match &std {
            Some(module) => (read_std(module), None),
            None => (read(file)?, Some(slashed(&test_directory(file)))),
        };
        let sources = &loaded.sources;
        let tree = sources.entry.map(|x| &sources[x].tree[..]);
        let places = of.of(listed(tree.unwrap_or_default()));
        let manifest = loaded.manifest.as_deref();
        let locales = manifest.and_then(|x| Some((x.carried_locales()?, x.source_locale.clone())));
        let (known, mut passes) = match std {
            // What is of std is in this command, which is what a record is of.
            Some(_) => (None, None),
            None => {
                let known = Known::of(&loaded);
                let was = known.as_ref().and_then(|x| x.is(Found::Tests));
                let locales = format!("{locales:?}");
                let passes = Passes::of(file, how.which, how.limit, &locales);
                (known.map(|x| (x, was)), passes)
            }
        };
        let (known, was) = known.unzip();
        let may_run_none = how.reaching.is_none() && how.which != Which::All;
        let was = was.flatten().filter(|_| may_run_none);
        if let (Some(program), Some(passes)) = (was, &passes) {
            match Plan::of_none(&places, passes, &program) {
                Ok(plan) => {
                    let count = places.len();
                    passes.log(&format!(
                        "answered from the record: {count} cases unchanged"
                    ));
                    let made = Made {
                        program: None,
                        cwd: None,
                        only: None,
                        plan,
                        passes: None,
                        names: Vec::new(),
                    };
                    let made = Some(made);
                    return Ok(ToRun { places, made });
                }
                Err(why) => passes.log(&format!("loaded: {why}")),
            }
        }
        let checked = checked(loaded)?;
        *warnings = checked.warnings(Diagnostic::is_of_a_run);
        if places.is_empty() {
            return Ok(ToRun { places, made: None });
        }
        let is_taken = |name: &str| places.iter().any(|x| x.0 == name);
        let (image, missing) = checked.image(&|x| shown(x), For::Tests(&is_taken))?;
        let known = known.filter(|_| warnings.is_empty());
        let sum = known.and_then(|x| x.keep(Found::Tests));
        if let (Some(passes), Some(program)) = (&mut passes, sum) {
            passes.are_of(&program);
        }
        let mut plan = Plan::new(&image, &is_taken, passes.as_ref(), how.reaching.as_ref());
        plan.block(missing, &shown(file));
        let entry = image.image.entry.map(|x| &image.image[x]);
        let names = entry.iter().flat_map(|x| x.tests.iter());
        let names = names.map(|x| String::from_utf8_lossy(&image.image[x.name]).into_owned());
        let names = names.collect();
        let only = plan.only(&places, of);
        let program = match &only {
            Some(only) if only.is_empty() => None,
            _ => Some(program(image)?),
        };
        let made = Made {
            program,
            cwd,
            only,
            plan,
            passes,
            names,
        };
        Ok(ToRun {
            places,
            made: Some(made),
        })
    }

    /// Runs the tests, which are of `file`, as `how` says.
    fn run(self, file: &Path, how: &How, stopper: &Stopper) -> Result<FileRun, Unmade> {
        let places = self.places;
        let Some(of) = self.made else {
            return Ok(FileRun::default());
        };
        let plan = of.plan;
        let mut ran = Cases::default();
        if let Some(program) = of.program {
            let unit = unit(shown(file), of.cwd, program, stopper);
            let all = run_unit(&unit, of.only, how.limit, u64::MAX, Clock::Real);
            ran = all.map_err(|x| stopped(x.outcome))?;
        }
        let cases = std::mem::take(&mut ran.cases).into_iter();
        let tests: Vec<Tested> = cases.map(|x| plan.tested(x)).collect();
        if let Some(mut passes) = of.passes {
            for test in &tests {
                let is_pass = test.case.failure.is_none() && test.case.blocked.is_none();
                let pass = plan.marks.get(&test.case.name).and_then(|x| x.pass.clone());
                let pass = pass.filter(|_| is_pass).map(|mut pass| {
                    pass.rows = test.case.rows;
                    pass
                });
                passes.keep(&test.case.name, pass);
            }
            for name in plan.blocked.keys() {
                passes.keep(name, None);
            }
            // Each is a pass of the program as it is now.
            for (name, mark) in plan.marks.iter().filter(|x| x.1.is_unchanged()) {
                passes.keep(name, mark.pass.clone());
            }
            passes.store(of.names.iter().map(String::as_str));
        }
        let tests = with_unrun(tests, &places, &plan);
        Ok(FileRun {
            places,
            tests,
            output: ran.output,
        })
    }
}

/// The program that `image` is.
fn program(image: Compiled) -> Result<Program, Unmade> {
    let region = image.region().map_err(Unmade::Other)?;
    Program::of(image.image, &region).map_err(|halt| stopped(halt.into()))
}

/// The tests of `program`, which start in the directory `cwd`.
fn unit(label: String, cwd: Option<String>, program: Program, stopper: &Stopper) -> Unit {
    Unit {
        program: Arc::new(program),
        main: false,
        label,
        files: FileSystem::disk(cwd),
        display: None,
        stopper: stopper.clone(),
    }
}

/// Why an engine that could not go on ran no tests.
fn stopped(outcome: Outcome) -> Unmade {
    let why = outcome.end().1;
    Unmade::Gap(why.unwrap_or_else(|| "the engine ended before the tests did".into()))
}

/// What is known of a test before the run.
#[derive(Default)]
struct Mark {
    /// It does not reach what was asked for, and is not reported.
    is_skipped: bool,
    has_effects: bool,
    decided: Option<Decided>,
    /// What to keep when it passes, or the pass that is kept.
    pass: Option<Pass>,
}

impl Mark {
    fn is_unchanged(&self) -> bool {
        self.decided == Some(Decided::Unchanged)
    }
}

/// Which tests of an image to run, by their names. It has nothing of a test
/// that is run whatever its code is.
#[derive(Default)]
struct Plan {
    marks: HashMap<String, Mark>,
    /// The tests that reach what the image is made without.
    blocked: HashMap<String, Blocked>,
}

impl Plan {
    fn new(
        image: &Compiled,
        is_taken: &dyn Fn(&str) -> bool,
        passes: Option<&Passes>,
        reaching: Option<&Line>,
    ) -> Plan {
        let mut out = Plan::default();
        if passes.is_none() && reaching.is_none() {
            return out;
        }
        let whole = |x: &str| files::whole(Path::new(x));
        let mut walks = Walks::new(&image.image, &whole);
        let to = reaching.map(|x| walks.functions_at(&x.file, x.line));
        let tests = walks.listed().filter(|x| is_taken(x.0));
        let tests: Vec<_> = tests.map(|x| (x.0.to_string(), x.1)).collect();
        for (name, case) in tests {
            let reach = walks.reach(case);
            let mut mark = Mark {
                is_skipped: to.as_ref().is_some_and(|x| !reach.reaches(x)),
                ..Mark::default()
            };
            // One that calls what has no body is blocked.
            if !mark.is_skipped && reach.is_whole() {
                let is_pure = reach.is_pure();
                mark.has_effects = !is_pure;
                if let Some(passes) = passes {
                    let (pass, decided) = passes.decide(&name, case, &walks.code(&reach), is_pure);
                    (mark.pass, mark.decided) = (Some(pass), Some(decided));
                }
            }
            out.marks.insert(name, mark);
        }
        out
    }

    /// The plan of the program with the sum `program` when it need not be made,
    /// since none of `places` is to run, or why one of them may be.
    fn of_none(places: &[(String, Place)], passes: &Passes, program: &str) -> Result<Plan, String> {
        let mark = |(name, _): &(String, Place)| {
            let pass = passes.unchanged(name, program)?;
            let mark = Mark {
                is_skipped: false,
                has_effects: pass.has_effects,
                decided: Some(Decided::Unchanged),
                pass: Some(pass.clone()),
            };
            Ok((name.clone(), mark))
        };
        let marks = places.iter().map(mark).collect::<Result<_, String>>()?;
        Ok(Plan {
            marks,
            ..Plan::default()
        })
    }

    /// Has the tests of the file called `path` that reach one of `missing` not
    /// run. The line of one is that of the first there, when one is.
    fn block(&mut self, missing: Vec<Missing>, path: &str) {
        for Missing { test, error } in missing {
            let mark = test.as_ref().and_then(|x| self.marks.get(x));
            let Some(test) = test.filter(|_| !mark.is_some_and(|x| x.is_skipped)) else {
                continue;
            };
            let of = self.blocked.entry(test).or_insert_with(|| Blocked {
                why: String::new(),
                line: None,
            });
            let line = (*error.path == *path).then_some(error.pos.line);
            of.line = of.line.or(line);
            if !of.why.is_empty() {
                of.why.push('\n');
            }
            of.why += &lines(&[error]);
        }
    }

    fn runs(&self, name: &str) -> bool {
        let mark = self.marks.get(name);
        !self.blocked.contains_key(name) && !mark.is_some_and(|x| x.is_skipped || x.is_unchanged())
    }

    /// The tests to run of `places`, which `of` selected, or None for each that
    /// the image has.
    fn only(&self, places: &[(String, Place)], of: &Selection) -> Option<Vec<String>> {
        let names = places.iter().map(|x| &x.0);
        let runs: Vec<String> = names.filter(|x| self.runs(x)).cloned().collect();
        (!of.is_all() || runs.len() < places.len()).then_some(runs)
    }

    /// `case`, which ran, with what is known of its test.
    fn tested(&self, case: Case) -> Tested {
        let mark = self.marks.get(&case.name);
        Tested {
            decided: mark.and_then(|x| x.decided),
            has_effects: mark.is_some_and(|x| x.has_effects),
            case,
        }
    }

    /// The test called `name` as it was when it passed, when it is unchanged.
    fn unchanged(&self, name: &str) -> Option<Tested> {
        let mark = self.marks.get(name)?;
        let pass = mark.pass.as_ref().filter(|_| mark.is_unchanged())?;
        Some(self.tested(Case {
            name: name.to_string(),
            rows: pass.rows,
            ..Case::default()
        }))
    }
}

/// The tests of a module of std, ready to run.
pub struct OfStd(Unit);

impl OfStd {
    /// Those of the module at the path `module`, `std/net`.
    pub fn new(module: &str) -> Result<OfStd, String> {
        let make = || {
            let checked = checked(read_std(module))?;
            let (image, _) = checked.image(&|x| shown(x), For::Tests(&|_| true))?;
            let program = program(image)?;
            Ok(unit(module.to_string(), None, program, &Stopper::default()))
        };
        make()
            .map(OfStd)
            .map_err(|why: Unmade| why.text(is_colored(Standard::Error)))
    }

    /// Runs the test `name`, and says whether it passed.
    pub fn passes(&self, name: &str) -> bool {
        let only = Some(vec![name.to_string()]);
        let ran = run_unit(&self.0, only, Some(LIMIT), u64::MAX, Clock::Real);
        let is_pass = |x: &Case| x.failure.is_none() && x.blocked.is_none();
        ran.is_ok_and(|x| matches!(&x.cases[..], [case] if is_pass(case)))
    }
}

/// The report of the tests of `files`, whose names are the only ones that it
/// has, and what it counts. Each test runs, and no record is kept of a pass.
pub fn report(files: &[PathBuf]) -> Result<(String, Counts), String> {
    let mut out = Vec::new();
    let mut reporter = Reporter::new(&mut out, false);
    for file in files {
        let ran = run_whole(file).map_err(|why| why.text(is_colored(Standard::Error)))?;
        reporter.cases("", &ran);
    }
    reporter.summary();
    let counts = reporter.counts;
    Ok((String::from_utf8_lossy(&out).into_owned(), counts))
}

fn run_whole(file: &Path) -> Result<Vec<Case>, Unmade> {
    let checked = checked(read(file)?)?;
    let tree = checked.loaded.sources.entry;
    let tree = tree.map(|x| &checked.loaded.sources[x].tree[..]);
    let places = listed(tree.unwrap_or_default());
    if places.is_empty() {
        return Ok(Vec::new());
    }
    let (image, missing) = checked.image(&|x| shown(x), For::Tests(&|_| true))?;
    let cwd = Some(slashed(&test_directory(file)));
    let unit = unit(shown(file), cwd, program(image)?, &Stopper::default());
    let mut plan = Plan::default();
    plan.block(missing, &shown(file));
    let only = plan.only(&places, &Selection::default());
    let ran = run_unit(&unit, only, None, u64::MAX, Clock::Real);
    let ran = ran.map_err(|x| stopped(x.outcome))?;
    let ran = ran.cases.into_iter().map(Tested::from).collect();
    let all = with_unrun(ran, &places, &plan);
    Ok(all.into_iter().map(|x| x.case).collect())
}

/// `ran` and each other test of `places`, in the order that the file has them:
/// one that is unchanged, and one that is blocked.
fn with_unrun(ran: Vec<Tested>, places: &[(String, Place)], plan: &Plan) -> Vec<Tested> {
    let mut ran = ran.into_iter().peekable();
    let mut out = Vec::new();
    for (name, _) in places {
        while let Some(test) = ran.next_if(|x| x.case.name == *name) {
            out.push(test);
        }
        out.extend(plan.unchanged(name));
        if let Some(blocked) = plan.blocked.get(name) {
            let case = Case {
                name: name.clone(),
                blocked: Some(blocked.clone()),
                ..Case::default()
            };
            out.push(case.into());
        }
    }
    out.extend(ran);
    out
}

/// The report, as text or as a JSON object for each line.
struct Report {
    is_json: bool,
    counts: Counts,
}

impl Report {
    /// What `write` reports, and what it counts, which is added to the rest.
    fn text(&mut self, write: impl FnOnce(&mut Reporter)) -> (Vec<u8>, Counts) {
        let mut out = Vec::new();
        let mut reporter = records::reporter(&mut out);
        write(&mut reporter);
        let counts = reporter.counts;
        self.counts += counts;
        (out, counts)
    }

    fn cases(&mut self, file: &Path, places: &[(String, Place)], tests: &[Tested]) {
        let label = shown(file);
        if !self.is_json {
            let all = |x: &mut Reporter| {
                let each = tests.iter();
                each.for_each(|test| x.case(&label, &test.case, test.count()));
            };
            let (text, _) = self.text(all);
            return write_standard(Standard::Output, &text);
        }
        for test in tests {
            let place = places.iter().find(|x| x.0 == test.case.name).map(|x| &x.1);
            self.record(records::of_tested(file, &label, place, test));
        }
    }

    /// A file whose tests did not run.
    fn failed(&mut self, file: &Path, why: &Unmade) {
        let label = shown(file);
        let shown = why.text(is_colored(Standard::Output));
        let failure = match why {
            Unmade::Errors(_) => LoadFailure::Lines(&shown),
            _ => LoadFailure::Text(&shown),
        };
        if self.is_json {
            return self.record(records::of_file(file, &label, &why.lines(), failure));
        }
        let (text, _) = self.text(|x| x.fail(&label, failure));
        write_standard(Standard::Output, &text);
    }

    fn record(&mut self, (record, counts): (String, Counts)) {
        self.counts += counts;
        write_standard(Standard::Output, record.as_bytes());
    }

    fn summary(&self) {
        let counts = self.counts;
        if self.is_json {
            return write_standard(Standard::Output, records::of_run(counts).as_bytes());
        }
        let mut out = Vec::new();
        let mut reporter = records::reporter(&mut out);
        reporter.counts = counts;
        reporter.summary();
        write_standard(Standard::Output, &out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_a_file_and_a_line() {
        for (text, want) in [
            ("a.nomi:3", Some(("a.nomi", 3))),
            ("C:/a/b.nomi:3", Some(("C:/a/b.nomi", 3))),
            (r"c:\b.nomi:12", Some((r"c:\b.nomi", 12))),
            ("C:/a/b.nomi", None),
            ("a:b:3", None),
            ("a.nomi", None),
            ("a.nomi:0", None),
            (":3", None),
            ("", None),
        ] {
            assert_eq!(place(text), want, "{text}");
        }
    }

    #[test]
    fn a_time_limit_is_numbers_with_units() {
        for (text, want) in [
            ("0", Some(0)),
            ("-0s", Some(0)),
            ("500ms", Some(500_000_000)),
            ("1m30s", Some(90_000_000_000)),
            ("1.5h", Some(5_400_000_000_000)),
            ("+.5s", Some(500_000_000)),
            ("2µs", Some(2_000)),
            ("", None),
            ("-", None),
            ("-1s", None),
            ("10", None),
            ("1.s2", None),
            (".s", None),
            ("1 s", None),
            ("3000000h", None),
        ] {
            assert_eq!(nanoseconds(text), want, "{text}");
        }
    }
}
