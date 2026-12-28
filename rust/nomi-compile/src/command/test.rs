//! `nomi test`: runs the tests of a file, or of each file below a directory,
//! and reports them (cmd/nomi/vm_cmd.go, rt/testreport_json.go).

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use nomi_check::diagnostic::Diagnostic;
use nomi_host::FileSystem;
use nomi_regex::Regex;
use nomi_report::{case_label, Case, Counts, LoadFailure, Reporter};
use nomi_text::quote::quote;
use nomi_vm::{run_unit, write_standard, Cases, Clock, Json, Program, Standard, Unit};

use super::files::{self, shown};
use super::program::{checked, read, read_std, warn, Unmade};
use super::{is_flag, refused, unknown_flag, Ended, Words};
use crate::cases::{listed, Place};

pub const USAGE: &str = "usage: nomi test [path] [--line N] [--run <regexp>] [--reaching <file>:<line>] [--format text|json] [--timeout <duration>] [--all | --changed] [--watch]";

/// How long each test may run unless the command says.
const LIMIT: Duration = Duration::from_secs(10);

/// The tests that a run is of.
#[derive(Default)]
struct Selection {
    line: Option<i64>,
    name: Option<Regex>,
}

struct Options {
    path: String,
    of: Selection,
    is_json: bool,
    limit: Option<Duration>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut path = None;
    let mut of = Selection::default();
    let (mut is_json, mut limit) = (false, Some(LIMIT));
    let (mut all, mut left_out) = (false, None);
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
            "--all" => {
                all = true;
                continue;
            }
            "--watch" | "--all-calls" => {
                left_out.get_or_insert(word);
                continue;
            }
            // Which tests are unchanged is known by what the code of each
            // reaches, and nothing here keeps that from run to run.
            "--changed" => {
                left_out.get_or_insert("--changed; it runs every test, and keeps no record of the ones that are unchanged");
                continue;
            }
            _ => {}
        }
        if let Some(pattern) = words.value(word, "--run") {
            let pattern = pattern.ok_or_else(usage)?;
            let wrong = |why| {
                let pattern = quote(pattern.as_bytes());
                format!("nomi test: invalid --run {pattern}: {why}")
            };
            of.name = Some(Regex::compile(pattern).map_err(wrong)?);
        } else if let Some(at) = words.value(word, "--reaching") {
            at.ok_or_else(usage)?;
            left_out.get_or_insert(
                "--reaching; it does not work out which functions the code of a test reaches",
            );
        } else if let Some(time) = words.value(word, "--timeout") {
            limit = time_limit(time.ok_or_else(usage)?)?;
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
    match left_out {
        Some(what) if all && what.starts_with("--changed") => Err(format!(
            "nomi test: --all and --changed cannot be used together\n{USAGE}"
        )),
        Some(what) => Err(refused("nomi test", what)),
        None => Ok(Options {
            path: path.unwrap_or_else(|| ".".into()),
            of,
            is_json,
            limit,
        }),
    }
}

fn time_limit(text: &str) -> Result<Option<Duration>, String> {
    let wrong = || {
        let text = quote(text.as_bytes());
        format!("nomi test: invalid --timeout {text}: want a duration such as 30s, 2m or 500ms, or 0 for no limit")
    };
    let limit = nanoseconds(text).ok_or_else(wrong)?;
    Ok(Some(Duration::from_nanos(limit)).filter(|x| !x.is_zero()))
}

/// The duration `text` as Go writes one: `1m30s`, `1.5h`, or `0`.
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

    /// The tests of `all` that are selected (internal/frontend/tests.go).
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

/// The tests that are on `line`, or on the next one, or else those of the
/// group that starts there.
fn on_line(all: Vec<(String, Place)>, line: i64) -> Vec<(String, Place)> {
    for line in [line, line.saturating_add(1)] {
        let is_on =
            |x: &&(String, Place)| i64::from(x.1.line) <= line && line <= i64::from(x.1.through);
        let of_group = |x: &&(String, Place)| x.1.groups.iter().any(|x| i64::from(*x) == line);
        for found in [
            all.iter().filter(is_on).cloned().collect::<Vec<_>>(),
            all.iter().filter(of_group).cloned().collect(),
        ] {
            if !found.is_empty() {
                return found;
            }
        }
    }
    Vec::new()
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
    let places = all.iter();
    let lines = places.flat_map(|x| std::iter::once(x.1.line).chain(x.1.groups.iter().copied()));
    let nearest = lines.min_by_key(|&x| (i64::from(x).abs_diff(line), x));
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
    let args: Vec<String> = args.iter().filter(|x| *x != "--offline").cloned().collect();
    let Options {
        path,
        mut of,
        is_json,
        limit,
    } = options(&args)?;
    if std::env::var_os("NOMI_ENV").is_none() {
        std::env::set_var("NOMI_ENV", "test");
    }
    let mut files =
        files::tests(Path::new(&path)).map_err(|why| format!("nomi test: {}", why.lines()))?;
    let mut report = Report {
        is_json,
        counts: Counts::default(),
    };
    if files.is_empty() {
        match is_json {
            true => report.summary(),
            false => write_standard(
                Standard::Output,
                format!("no test files found in {path}\n").as_bytes(),
            ),
        }
        return Ok(0);
    }
    let whole = files::whole(Path::new(&path));
    let mut none = None;
    match (&files[..], of.line) {
        ([file], Some(line)) => none = none_on_line(file, line),
        // A line is of one file.
        _ => of.line = None,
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
    for file in &files {
        match run_file(file, &of, limit) {
            Ok((places, ran)) => {
                // What was written outside every test is no record's.
                let out = match is_json {
                    true => Standard::Error,
                    false => Standard::Output,
                };
                write_standard(out, &ran.output.stdout);
                write_standard(Standard::Error, &ran.output.stderr);
                report.cases(file, &places, &ran.cases);
            }
            Err(why) => report.failed(file, &why),
        }
    }
    report.summary();
    Ok(report.counts.is_failure().into())
}

/// Runs the tests of `file` that `of` selects, and answers where each is and
/// how it ended.
fn run_file(
    file: &Path,
    of: &Selection,
    limit: Option<Duration>,
) -> Result<(Vec<(String, Place)>, Cases), Unmade> {
    let std = files::std_module(file);
    let (loaded, cwd) = match &std {
        Some(module) => (read_std(module)?, None),
        None => (read(file)?, Some(directory_of(file).display().to_string())),
    };
    let checked = checked(loaded)?;
    warn(&checked.warnings(Diagnostic::is_of_a_run));
    let sources = &checked.loaded.sources;
    let tree = sources.entry.map(|x| &sources[x].tree[..]);
    let places = of.of(listed(tree.unwrap_or_default()));
    if places.is_empty() {
        return Ok((places, Cases::default()));
    }
    let only = (!of.is_all()).then(|| places.iter().map(|x| x.0.clone()).collect());
    let image = checked
        .image(&|x| shown(x))?
        .bytes()
        .map_err(Unmade::Other)?;
    let stopped = |outcome: nomi_vm::Outcome| {
        let why = outcome.end().1;
        Unmade::Gap(why.unwrap_or_else(|| "the engine ended before the tests did".into()))
    };
    let program = Program::load(&image).map_err(|halt| stopped(halt.into()))?;
    let unit = Unit {
        program: Arc::new(program),
        main: false,
        label: shown(file),
        files: FileSystem::disk(cwd),
        display: None,
    };
    let ran = run_unit(&unit, only, limit, u64::MAX, Clock::Real);
    ran.map(|ran| (places, ran)).map_err(|x| stopped(x.outcome))
}

/// The directory that a relative path is under in the tests of `file`: its
/// package's root, or its own directory.
fn directory_of(file: &Path) -> PathBuf {
    let is_root = |x: &&Path| x.join(nomi_project::manifest::FILE).is_file();
    let own = file.parent().unwrap_or(Path::new(""));
    own.ancestors().find(is_root).unwrap_or(own).to_path_buf()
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
        let mut reporter = Reporter::new(&mut out, false);
        write(&mut reporter);
        let counts = reporter.counts;
        self.counts += counts;
        (out, counts)
    }

    fn cases(&mut self, file: &Path, places: &[(String, Place)], cases: &[Case]) {
        let label = shown(file);
        for case in cases {
            let one = std::slice::from_ref(case);
            let (text, counts) = self.text(|x| x.cases(&label, one));
            if !self.is_json {
                write_standard(Standard::Output, &text);
                continue;
            }
            let failure = case.failure.as_ref();
            let (status, message) = match (&case.blocked, failure) {
                (Some(why), _) => ("blocked", why.clone()),
                (None, Some(failure)) => ("failed", failure.text()),
                (None, None) => ("passed", String::new()),
            };
            let place = places.iter().find(|x| x.0 == case.name).map(|x| &x.1);
            record(vec![
                ("type", "test".into()),
                ("file", file.display().to_string().into()),
                ("line", number(place.map_or(0, |x| x.line as usize))),
                ("end_line", number(place.map_or(0, |x| x.last as usize))),
                ("name", case_label(&label, &case.name).into()),
                ("status", status.into()),
                (
                    "cases",
                    number(counts.passed + counts.failed + counts.blocked),
                ),
                ("failed_cases", number(counts.failed)),
                ("message", without_color(message.as_bytes()).into()),
                (
                    "error_line",
                    failure
                        .and_then(|x| x.line())
                        .map_or(Json::Null, |x| number(x as usize)),
                ),
                ("output", some_text(without_color(&case.output))),
                ("report", String::from_utf8_lossy(&text).into_owned().into()),
            ]);
        }
    }

    /// A file whose tests did not run.
    fn failed(&mut self, file: &Path, why: &Unmade) {
        let label = shown(file);
        let shown = why.text();
        let failure = match why {
            Unmade::Errors(_) => LoadFailure::Lines(&shown),
            _ => LoadFailure::Text(&shown),
        };
        let (text, _) = self.text(|x| x.fail(&label, failure));
        if !self.is_json {
            return write_standard(Standard::Output, &text);
        }
        record(vec![
            ("type", "file".into()),
            ("file", file.display().to_string().into()),
            ("name", label.into()),
            ("status", "failed".into()),
            ("message", without_color(why.lines().as_bytes()).into()),
            ("report", String::from_utf8_lossy(&text).into_owned().into()),
        ]);
    }

    fn summary(&self) {
        let counts = self.counts;
        if self.is_json {
            return record(vec![
                ("type", "summary".into()),
                ("passed", counts.passed.into()),
                ("failed", counts.failed.into()),
                ("blocked", counts.blocked.into()),
            ]);
        }
        let mut out = Vec::new();
        let mut reporter = Reporter::new(&mut out, false);
        reporter.counts = counts;
        reporter.summary();
        write_standard(Standard::Output, &out);
    }
}

/// A count that a record leaves out when there is none.
fn number(n: usize) -> Json {
    match n {
        0 => Json::Null,
        n => n.into(),
    }
}

fn some_text(text: String) -> Json {
    match text.is_empty() {
        true => Json::Null,
        false => text.into(),
    }
}

/// Writes a record of the members that are not null, on a line of its own.
pub(super) fn record(members: Vec<(&str, Json)>) {
    let members = members.into_iter().filter(|x| x.1 != Json::Null);
    let record = Json::Object(members.map(|(name, x)| (name.to_string(), x)).collect());
    write_standard(Standard::Output, format!("{record}\n").as_bytes());
}

/// `text` without what colors it.
fn without_color(text: &[u8]) -> String {
    static COLOR: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::compile("\u{1b}\\[[0-9;]*m").ok());
    let text = String::from_utf8_lossy(text);
    match &*COLOR {
        Some(color) => color.replace_in(&text, ""),
        None => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_limit_is_written_as_go_writes_a_duration() {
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
