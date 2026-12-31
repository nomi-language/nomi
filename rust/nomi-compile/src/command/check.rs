//! `nomi check`: says what is wrong with a program, or with each one below a
//! directory, and runs none (cmd/nomi/main.go, cmd/nomi/check_json.go,
//! vmhost/check_json.go).
//!
//! A program that the checker has no error in is lowered too, and each
//! function that the image would be without is an error at its declaration.
//! Such an error is one of nomi-rs, so when there is no other the status is 3.
//!
//! The programs are checked on several threads ([`super::ahead`]) and told of
//! in order. Nothing of them runs, so none can change what another is read
//! from. One that passed before with nothing to say of it, and that is the same
//! ([`super::kept`]), is not checked again.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use nomi_check::diagnostic::{Diagnostic, Edit, Severity};
use nomi_check::render::Report;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;
use nomi_vm::{write_standard, Json};

use super::ahead::ahead;
use super::files::{self, shown, Checks};
use super::kept::{Found, Known};
use super::program::{checked, read, read_std, warn, For, Missing, Unmade};
use super::{is_flag, say, takes_all_calls, unknown_flag, Ended, Standard, Words, ALL_CALLS};
use crate::records;
use crate::{cases, text, DIAGNOSTICS};

pub const USAGE: &str = "usage: nomi check [--format full|short|json] [--hints] [path]

With no path, it checks the current directory: the package there, or
every member at a workspace's root.";

struct Options {
    path: String,
    is_json: bool,
    hints: bool,
}

fn options(args: &[String]) -> Result<Options, String> {
    let (mut path, mut is_json, mut hints) = (None, false, false);
    let mut words = Words::of(args);
    while let Some(word) = words.next() {
        if let Some(form) = words.value(word, "--format") {
            let form = form.ok_or_else(|| {
                format!("nomi check: --format needs full, short or json\n{USAGE}")
            })?;
            if !["full", "short", "json"].contains(&form) {
                let form = quote(form.as_bytes());
                return Err(format!(
                    "nomi check: unknown format {form}; use full, short or json\n{USAGE}"
                ));
            }
            if form == "json" {
                is_json = true;
                // Each has a record.
                takes_all_calls(ALL_CALLS);
            }
            std::env::set_var(DIAGNOSTICS, form);
        } else if word == "--hints" {
            hints = true;
        } else if takes_all_calls(word) {
        } else if is_flag(word) {
            return Err(unknown_flag("nomi check", word, USAGE));
        } else if path.is_some() {
            let word = quote(word.as_bytes());
            return Err(format!("nomi check: unexpected argument {word}\n{USAGE}"));
        } else {
            path = Some(word.to_string());
        }
    }
    Ok(Options {
        path: path.unwrap_or_else(|| ".".into()),
        is_json,
        hints,
    })
}

pub fn check(args: &[String]) -> Ended {
    let Options {
        path,
        is_json,
        hints,
    } = options(args)?;
    let found = files::checks(Path::new(&path));
    if is_json {
        return in_records(&path, found, hints);
    }
    let of = found.map_err(|why| format!("nomi check: {}", why.lines()))?;
    if of.programs.is_empty() {
        say(Standard::Output, "no Nomi files found");
        return Ok(0);
    }
    let mut failed = Failed::default();
    each(&of, hints, |file, warnings, ended| {
        warnings.iter().for_each(|all| warn(all));
        match ended {
            Ok(()) => say(Standard::Output, &format!("ok {}", shown(file))),
            Err(why) if of.is_file && !matches!(why.said, Unmade::Errors(_)) => {
                failed.add(file, &why);
                say(Standard::Error, &format!("nomi check: {}", why.said.text()));
            }
            Err(why) => failed.say(file, &why, of.is_file),
        }
    })?;
    for (helper, by) in failed.none_of(&of) {
        let by = by.file_name().unwrap_or_default().to_string_lossy();
        let line = format!("ok {} (through {by})", shown(helper));
        say(Standard::Output, &line);
    }
    Ok(failed.status())
}

/// Why a program does not pass.
pub(super) struct Refusal {
    pub said: Unmade,
    /// Nothing is wrong with the program: nomi-rs does not lower all of it.
    is_gap: bool,
}

impl From<Unmade> for Refusal {
    fn from(said: Unmade) -> Refusal {
        let is_gap = matches!(said, Unmade::Gap(_));
        Refusal { said, is_gap }
    }
}

/// What a program warns of: what a run says too, and then, of one that passes,
/// the rest.
type Warnings = Vec<Vec<Report>>;

/// Checks each program of `of`, and gives `take` what came of it, in order.
fn each(
    of: &Checks,
    hints: bool,
    mut take: impl FnMut(&Path, Warnings, Result<(), Refusal>),
) -> Result<(), String> {
    let make = |file: &PathBuf| {
        let mut warnings = Warnings::new();
        let ended = one(file, hints, &mut warnings);
        (warnings, ended)
    };
    let took = ahead(&of.programs, make, |file, (warnings, ended)| {
        take(file, warnings, ended);
        true
    });
    took.map_err(|why| format!("nomi check: {why}"))
}

/// Checks the program that starts in `file`, or the module of std that it is.
fn one(file: &Path, hints: bool, warnings: &mut Warnings) -> Result<(), Refusal> {
    let std = files::module_at(file);
    let loaded = match &std {
        Some(module) => read_std(module)?,
        None => read(file)?,
    };
    let known = match &std {
        // What is of std is in this command.
        Some(_) => None,
        None => Known::of(&loaded),
    };
    // It may have hints.
    if !hints && known.as_ref().is_some_and(|x| x.is(Found::Check).is_some()) {
        return Ok(());
    }
    let checked = checked(loaded)?;
    let sources = &checked.loaded.sources;
    let mut advice = Vec::new();
    match std {
        // The functions of std are lowered for the program that calls them.
        Some(_)
            if !sources
                .entry
                .is_some_and(|x| cases::declares(&sources[x].tree)) =>
        {
            return Ok(());
        }
        Some(_) => {}
        None => {
            warnings.push(checked.warnings(Diagnostic::is_of_a_run));
            let is_said = |x: &Diagnostic| hints || x.problem.severity() != Severity::Hint;
            advice = checked.warnings(|x| !x.is_of_a_run() && is_said(x));
        }
    }
    let (_, missing) = checked.image(&|x| shown(x), For::Check)?;
    refuse(missing)?;
    warnings.push(advice);
    if let Some(known) = known.filter(|_| warnings.iter().all(Vec::is_empty)) {
        known.keep(Found::Check);
    }
    Ok(())
}

/// Refuses a program that nomi-rs does not lower the whole of.
pub(super) fn refuse(missing: Vec<Missing>) -> Result<(), Refusal> {
    if missing.is_empty() {
        return Ok(());
    }
    let gaps = missing.into_iter().map(|x| x.error).collect();
    Err(Refusal {
        said: Unmade::Errors(gaps),
        is_gap: true,
    })
}

/// The programs that did not pass.
#[derive(Default)]
pub(super) struct Failed {
    files: HashSet<PathBuf>,
    /// One is wrong, and not only more than nomi-rs lowers.
    is_wrong: bool,
    /// The errors that were printed.
    said: HashSet<String>,
}

impl Failed {
    /// Prints why the program in `file` did not pass, and adds it. `is_alone`
    /// when a command names the file, whose errors then say where they are.
    pub fn say(&mut self, file: &Path, why: &Refusal, is_alone: bool) {
        self.add(file, why);
        let text = match &why.said {
            Unmade::Errors(_) if is_alone => why.said.text(),
            _ => failure(file, &why.said, &mut self.said),
        };
        say(Standard::Error, &text);
    }

    fn add(&mut self, file: &Path, why: &Refusal) {
        self.files.insert(file.to_path_buf());
        self.is_wrong |= !why.is_gap;
    }

    /// Each file of `of` that is checked through programs which all pass, and
    /// the first of those.
    fn none_of<'a>(&'a self, of: &'a Checks) -> impl Iterator<Item = (&'a Path, &'a Path)> {
        let through = of.through.iter();
        let passed = through.filter(|(_, by)| !by.iter().any(|x| self.files.contains(x)));
        passed.filter_map(|(helper, by)| Some((Path::new(helper), by.first()?.as_path())))
    }

    pub fn status(&self) -> u8 {
        match (self.files.is_empty(), self.is_wrong) {
            (true, _) => 0,
            (_, true) => 1,
            (_, false) => 3,
        }
    }
}

/// What the check of a directory prints of the program in `file`: the errors
/// under the name of the file that each is in, but for those that are in
/// `said`, which it adds to.
fn failure(file: &Path, why: &Unmade, said: &mut HashSet<String>) -> String {
    let all = match why {
        Unmade::Errors(all) => all,
        _ => return format!("FAIL {}: {}", shown(file), why.text()),
    };
    let mut by_file: Vec<(&str, Vec<Report>)> = Vec::new();
    for x in all {
        if !said.insert(x.short(&|x| x.to_string())) {
            continue;
        }
        match by_file.iter_mut().find(|y| y.0 == x.path) {
            Some((_, of)) => of.push(x.clone()),
            None => by_file.push((&x.path, vec![x.clone()])),
        }
    }
    if by_file.is_empty() {
        let file = shown(file);
        return format!("FAIL {file}: its errors are printed above");
    }
    let of_file = |(path, all): &(&str, Vec<Report>)| {
        let path = shown(Path::new(path));
        format!("FAIL {path}\n{}", text(all))
    };
    let all: Vec<String> = by_file.iter().map(of_file).collect();
    all.join("\n")
}

/// The check as JSON Lines: a record for each error and warning, one for each
/// file, and the counts.
fn in_records(path: &str, found: Result<Checks, Unmade>, hints: bool) -> Ended {
    let mut records = Records::default();
    let of = match found {
        Ok(of) => of,
        Err(why) => {
            let whole = files::whole(Path::new(path));
            records.file(&whole, Some(&why));
            records.summary();
            return Ok(1);
        }
    };
    let mut failed = Failed::default();
    each(&of, hints, |file, warnings, ended| {
        let warnings = warnings.iter().flatten();
        warnings.for_each(|x| records.diagnostic(x));
        let why = ended.err();
        why.iter().for_each(|x| failed.add(file, x));
        records.file(file, why.as_ref().map(|x| &x.said));
    })?;
    for (helper, by) in failed.none_of(&of) {
        records.files += 1;
        record(vec![
            ("type", "file".into()),
            ("file", helper.display().to_string().into()),
            ("status", "ok".into()),
            ("through", by.display().to_string().into()),
        ]);
    }
    records.summary();
    Ok(failed.status())
}

#[derive(Default)]
struct Records {
    /// Where the lines of each file start, or nothing for one that is not on
    /// the disk.
    lines: HashMap<String, Option<Vec<usize>>>,
    said: BTreeSet<String>,
    files: usize,
    failed: usize,
    errors: usize,
}

/// Writes a record of the members that are not null, on a line of its own.
fn record(members: Members) {
    write_standard(Standard::Output, records::record(members).as_bytes());
}

type Members = Vec<(&'static str, Json)>;

impl Records {
    /// The program in `file`, and why it does not pass.
    fn file(&mut self, file: &Path, why: Option<&Unmade>) {
        self.files += 1;
        let file: Json = file.display().to_string().into();
        match why {
            None => {}
            Some(Unmade::Errors(all)) => all.iter().for_each(|x| self.diagnostic(x)),
            Some(why) => {
                self.errors += 1;
                record(vec![
                    ("type", "diagnostic".into()),
                    ("file", file.clone()),
                    ("severity", "error".into()),
                    ("message", why.text().into()),
                ]);
            }
        }
        self.failed += usize::from(why.is_some());
        let status = if why.is_some() { "failed" } else { "ok" };
        record(vec![
            ("type", "file".into()),
            ("file", file),
            ("status", status.into()),
        ]);
    }

    /// Writes `x`, once in a run.
    fn diagnostic(&mut self, x: &Report) {
        let texts = |all: &[String]| match all {
            [] => Json::Null,
            all => all.iter().cloned().collect(),
        };
        let mut out: Members = vec![
            ("type", "diagnostic".into()),
            ("file", x.path.clone().into()),
        ];
        out.extend(self.span(&x.path, x.pos, x.end));
        let severity = match x.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Hint => "hint",
        };
        let code = Some(x.code).filter(|x| !x.is_empty());
        out.push(("severity", severity.into()));
        out.push(("code", code.into()));
        out.push(("args", texts(&x.args)));
        out.push(("message", x.message.clone().into()));
        out.push(("hints", texts(&x.hints)));
        let related = x.related.iter().map(|x| {
            let mut out: Members = vec![("file", x.path.clone().into())];
            out.extend(self.span(&x.path, x.pos, x.end));
            out.push(("message", x.message.clone().into()));
            object(out)
        });
        let related: Vec<Json> = related.collect();
        if !related.is_empty() {
            out.push(("related", Json::Array(related)));
        }
        if let Some(fix) = x.fix.as_ref().filter(|x| !x.edits.is_empty()) {
            let path = fix.path.as_ref().unwrap_or(&x.path);
            let edits = fix.edits.iter().map(|edit| self.edit(path, edit));
            let edits = Json::Array(edits.collect());
            let title = fix.title.clone().into();
            let file = fix.path.clone().into();
            let fix = vec![("title", title), ("file", file), ("edits", edits)];
            out.push(("fix", object(fix)));
        }
        if self.said.insert(object(out.clone()).to_string()) {
            self.errors += usize::from(x.severity == Severity::Error);
            record(out);
        }
    }

    fn edit(&mut self, path: &str, x: &Edit) -> Json {
        let mut out = self.span(path, x.start, x.end);
        if !out.iter().any(|x| x.0 == "end_line") {
            // What is only added has its end at its start.
            let of = |name| out.iter().find(|x| x.0 == name).map(|x| x.1.clone());
            let (line, col, byte) = (of("line"), of("col"), of("start_byte"));
            out = [
                ("line", line.clone()),
                ("col", col.clone()),
                ("end_line", line),
                ("end_col", col),
                ("start_byte", byte.clone()),
                ("end_byte", byte),
            ]
            .into_iter()
            .filter_map(|(name, x)| Some((name, x?)))
            .collect();
        }
        out.push(("text", x.text.clone().into()));
        object(out)
    }

    /// The members that say where something is. A point has no end, and what
    /// is in no file on the disk has no bytes.
    fn span(&mut self, path: &str, start: Pos, end: Pos) -> Members {
        let end = Some(end).filter(|x| x.line > 0 && *x != start);
        let starts = self.line_starts(path);
        let byte = |at: Pos| {
            let line = (at.line as usize).checked_sub(1)?;
            let start = starts.as_ref()?.get(line)?;
            Some(start + (at.col as usize).checked_sub(1)?)
        };
        let number = |n: u32| match n {
            0 => Json::Null,
            n => Json::from(n as usize),
        };
        let from = Pos::new(start.line, start.col.max(1));
        vec![
            ("line", number(start.line)),
            ("col", number(start.col)),
            ("end_line", number(end.map_or(0, |x| x.line))),
            ("end_col", number(end.map_or(0, |x| x.col))),
            ("start_byte", byte(from).into()),
            ("end_byte", end.and_then(byte).into()),
        ]
        .into_iter()
        .filter(|x| x.1 != Json::Null)
        .collect()
    }

    fn line_starts(&mut self, path: &str) -> &Option<Vec<usize>> {
        let read = || {
            let held = Path::new(path).is_absolute().then(|| std::fs::read(path));
            let held = held?.ok()?;
            let ends = held.iter().enumerate().filter(|x| *x.1 == b'\n');
            Some(std::iter::once(0).chain(ends.map(|x| x.0 + 1)).collect())
        };
        self.lines.entry(path.to_string()).or_insert_with(read)
    }

    fn summary(&self) {
        record(vec![
            ("type", "summary".into()),
            ("files", self.files.into()),
            ("failed", self.failed.into()),
            ("diagnostics", self.errors.into()),
        ]);
    }
}

/// An object of the members that are not null.
fn object(members: Members) -> Json {
    let members = members.into_iter().filter(|x| x.1 != Json::Null);
    Json::Object(members.map(|(name, x)| (name.to_string(), x)).collect())
}
