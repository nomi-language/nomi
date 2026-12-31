//! What `nomi test --format json` prints (rt/testreport_json.go): a JSON
//! object on a line of its own for each test, for each file whose tests did
//! not run, and for the whole run.

use std::path::Path;
use std::sync::LazyLock;

use nomi_host::{is_colored, Standard};
use nomi_regex::Regex;
use nomi_report::{case_label, Case, CaseCount, Counts, LoadFailure, Reporter};
use nomi_syntax::highlight;
use nomi_vm::Json;

use crate::cases::Place;
use crate::command::passes::Decided;

/// A test of a run that may keep passes, and select tests by what they reach.
#[derive(Clone, Default)]
pub struct Tested {
    /// How it ended, or for one that did not run, how it did when it passed.
    pub case: Case,
    /// None in a run that keeps no passes.
    pub decided: Option<Decided>,
    /// The run asked what the test's code can do, and it can have an effect.
    pub has_effects: bool,
}

impl From<Case> for Tested {
    fn from(case: Case) -> Tested {
        let has_effects = false;
        Tested {
            case,
            decided: None,
            has_effects,
        }
    }
}

impl Tested {
    pub fn count(&self) -> CaseCount {
        match self.decided {
            Some(Decided::Unchanged) => CaseCount::unchanged(self.case.rows),
            _ => CaseCount::of(&self.case),
        }
    }
}

/// The record of a test of `file`, which a report calls `label`, and what the
/// test counts.
pub fn of_case(file: &Path, label: &str, place: Option<&Place>, case: &Case) -> (String, Counts) {
    of_tested(file, label, place, &case.clone().into())
}

/// [`of_case`], with what the run says of the test beside how it ended.
pub fn of_tested(file: &Path, label: &str, place: Option<&Place>, of: &Tested) -> (String, Counts) {
    let case = &of.case;
    let (report, counts) = reported(|x| x.case(label, case, of.count()));
    let failure = case.failure.as_ref();
    let (status, message) = match (&case.blocked, failure) {
        (Some(blocked), _) => ("blocked", blocked.why.clone()),
        (None, Some(failure)) => ("failed", failure.text()),
        (None, None) => ("passed", String::new()),
    };
    let error_line = match &case.blocked {
        Some(blocked) => blocked.line,
        None => failure.and_then(|x| x.line()).map(|x| x as u32),
    };
    let line = record(vec![
        ("type", "test".into()),
        ("file", file.display().to_string().into()),
        ("line", number(place.map_or(0, |x| x.line as usize))),
        ("end_line", number(place.map_or(0, |x| x.last as usize))),
        ("name", case_label(label, &case.name).into()),
        ("status", status.into()),
        (
            "cases",
            number(counts.passed + counts.failed + counts.blocked),
        ),
        ("failed_cases", number(counts.failed)),
        ("message", without_color(message.as_bytes()).into()),
        (
            "error_line",
            error_line.map_or(Json::Null, |x| number(x as usize)),
        ),
        ("output", some_text(without_color(&case.output))),
        ("report", report.into()),
        ("decided", of.decided.map(Decided::text).into()),
        ("effects", of.has_effects.then_some(true).into()),
    ]);
    (line, counts)
}

/// The record of a file whose tests did not run. `message` is why without the
/// layout that `failure` has.
pub fn of_file(file: &Path, label: &str, message: &str, failure: LoadFailure) -> (String, Counts) {
    let (report, counts) = reported(|x| x.fail(label, failure));
    let line = record(vec![
        ("type", "file".into()),
        ("file", file.display().to_string().into()),
        ("name", label.into()),
        ("status", "failed".into()),
        ("message", without_color(message.as_bytes()).into()),
        ("report", report.into()),
    ]);
    (line, counts)
}

/// The last record of a run.
pub fn of_run(counts: Counts) -> String {
    record(vec![
        ("type", "summary".into()),
        ("passed", counts.passed.into()),
        ("failed", counts.failed.into()),
        ("blocked", counts.blocked.into()),
        ("unchanged", number(counts.unchanged)),
    ])
}

/// What writes a report to `out` as the text report on standard output is.
pub fn reporter(out: &mut Vec<u8>) -> Reporter<'_> {
    Reporter::new(out, is_colored(Standard::Output)).highlighting(highlight::source)
}

/// What `write` reports, and what it counts.
fn reported(write: impl FnOnce(&mut Reporter)) -> (String, Counts) {
    let mut out = Vec::new();
    let mut reporter = reporter(&mut out);
    write(&mut reporter);
    let counts = reporter.counts;
    (String::from_utf8_lossy(&out).into_owned(), counts)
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

/// The members that are not null, on a line.
pub(crate) fn record(members: Vec<(&str, Json)>) -> String {
    let members = members.into_iter().filter(|x| x.1 != Json::Null);
    let record = Json::Object(members.map(|(name, x)| (name.to_string(), x)).collect());
    format!("{record}\n")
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
