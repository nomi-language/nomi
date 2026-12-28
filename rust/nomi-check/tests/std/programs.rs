//! Holds what the checker reports over every program of the export.
//!
//! A program that both sides accept has its warnings and hints compared in
//! the same way, as errors of the kind that their code names.
//!
//! A kind of error is one rule of Go's: its code, or its text with the
//! names, the types and the numbers left out. `unported.txt` lists the kinds
//! the crate never reports, and those are left out of the comparison. For
//! every other kind a program's errors are Go's, in Go's order, but for the
//! ones `programs.txt` lists: `-` before an error Go alone reports, `+`
//! before one the crate alone does, and `order` for a program whose errors
//! are Go's in another order.
//!
//! `details.txt` counts what differs in the errors that agree: where one
//! ends, its code, its arguments, its hints, the fix it offers, the other
//! places it names and what `nomi check` prints of it, by the kind of error.
//!
//! `program_elaboration.txt` counts the records that differ from Go's in the
//! programs both sides accept: by population, by table, by whether Go has it
//! alone, the crate has it alone or both have it and differ, and by the form
//! of the node it is about.
//!
//! `given.txt` lists what differs in what the crate notes of a `phrase`, a
//! `noun`, an `embed` and a `host fn` (`given.rs`).
//!
//! The lists are held exactly. `NOMI_CHECK_WRITE=1` writes them again, and
//! `NOMI_CHECK_SHOW_PROGRAMS=<file>` writes every difference there, those of
//! the unported kinds and both orders of a program in another too. `NOMI_CHECK_SHOW_DETAILS=<file>` writes both sides
//! of every detail that differs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::Instant;

use nomi_check::arena::FileId;
use nomi_check::diagnostic::{Diagnostic, Severity};
use nomi_check::program::Program;
use nomi_check::render::rendered;
use nomi_check::source::{Locale, Locales, Package, Sources};

use crate::elaboration::{all_keys, compared, Compared, Keys};
use crate::given;
use crate::json::Json;
use crate::lines;
use crate::rows::Writer;
use crate::{Row, Table};

/// The string or the number `name` holds in a row of JSON.
fn field(row: &str, name: &str) -> String {
    let Some(start) = row.find(&format!("\"{name}\":")) else {
        return String::new();
    };
    let value = row[start + name.len() + 3..].trim_start();
    let Some(value) = value.strip_prefix('"') else {
        return value.chars().take_while(char::is_ascii_digit).collect();
    };
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => out.push(match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some('u') => {
                    let code: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&code, 16).ok();
                    code.and_then(char::from_u32).unwrap_or('\u{fffd}')
                }
                Some(c) => c,
                None => break,
            }),
            c => out.push(c),
        }
    }
    out
}

/// The rule an error is of. A quoted part and a word that is no plain one
/// are what the rule was broken by.
fn kind(code: &str, message: &str) -> String {
    if !code.is_empty() {
        return code.to_string();
    }
    let mut text = String::new();
    let mut chars = message.chars().peekable();
    let mut before = ' ';
    while let Some(c) = chars.next() {
        let quote = matches!(c, '`' | '"') || c == '\'' && !before.is_alphanumeric();
        before = c;
        if !quote {
            text.push(c);
            continue;
        }
        for c in chars.by_ref() {
            before = c;
            if c == '`' && text.is_empty() || c == before && matches!(c, '`' | '"' | '\'') {
                break;
            }
        }
        text.push('_');
    }
    let mut words: Vec<String> = Vec::new();
    for (i, word) in text.split_whitespace().enumerate() {
        let end = word.trim_end_matches([',', ':', ';', '.']);
        let is_name = |c: char| c.is_ascii_uppercase() || "<>/(){}_.[]→".contains(c);
        let plain = i == 0 && !end.contains(['<', '(', '/', '.']) && end != "_"
            || end == "`"
            || !end.contains(is_name);
        let number = end.chars().any(|c| c.is_ascii_digit());
        let word = match plain && !number {
            true => word.to_string(),
            false => format!("*{}", &word[end.len()..]),
        };
        let again = words
            .last()
            .is_some_and(|x| x.starts_with('*') && word.starts_with('*'));
        if again {
            words.pop();
        }
        words.push(word);
    }
    words.join(" ")
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Error {
    /// The place and the message.
    text: String,
    kind: String,
    details: Details,
}

/// What an error says beside its message, by the name of the row's field.
type Details = BTreeMap<&'static str, String>;

/// What a row of Go's says beside the message.
fn details_of(row: &Json) -> Details {
    let texts = |name: &str| {
        let items = row.items(name).iter();
        items.map(Json::own_text).collect::<Vec<_>>().join("\n")
    };
    let mut out = Details::new();
    let end = |x: &Json| format!("{}:{}", x.text("end_line"), x.text("end_col"));
    out.insert("end", end(row));
    out.insert("code", row.text("code").to_string());
    out.insert("severity", row.text("severity").to_string());
    out.insert("args", texts("args"));
    out.insert("shown", row.text("shown").to_string());
    out.insert("hints", texts("hints"));
    let related = row.items("related").iter().map(|x| {
        let (line, col) = (x.text("line"), x.text("col"));
        let place = format!("{}:{line}:{col}-{}", x.text("file"), end(x));
        format!("{place} {}", x.text("message"))
    });
    out.insert("related", related.collect::<Vec<_>>().join("\n"));
    if let Some(fix) = row.get("fix") {
        let mut text = fix.text("title").to_string();
        for x in fix.items("edits") {
            let (line, col) = (x.text("line"), x.text("col"));
            text.push_str(&format!("\n{line}:{col}-{} {}", end(x), x.text("text")));
        }
        if fix.text("rename") == "true" {
            text.push_str("\nrename");
        }
        out.insert("fix", text);
    }
    out.retain(|_, x| !x.is_empty());
    out
}

/// What the crate says beside the message.
fn details_in(
    sources: &Sources,
    program: &Program,
    files: &BTreeMap<FileId, String>,
    x: &Diagnostic,
) -> Details {
    let mut out = Details::new();
    let related = x.related.iter().map(|x| {
        let (start, end) = (x.pos, x.end);
        let file = files.get(&x.file).map_or("std", String::as_str);
        let place = format!(
            "{file}:{}:{}-{}:{}",
            start.line, start.col, end.line, end.col
        );
        format!("{place} {}", x.what.message(program))
    });
    out.insert("related", related.collect::<Vec<_>>().join("\n"));
    out.insert("end", format!("{}:{}", x.end.line, x.end.col));
    out.insert("code", x.problem.code().to_string());
    let severity = match x.problem.severity() {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Hint => "hint",
    };
    out.insert("severity", severity.to_string());
    out.insert("args", x.problem.args(program).join("\n"));
    let path = |x| files.get(&x).cloned().unwrap_or_else(|| "std".into());
    out.insert("shown", rendered(sources, program, x, &path));
    out.insert("hints", x.hints(program).join("\n"));
    if let Some(fix) = &x.fix {
        let mut text = fix.title.clone();
        for x in &fix.edits {
            let (start, end) = (x.start, x.end);
            let place = format!("{}:{}-{}:{}", start.line, start.col, end.line, end.col);
            text.push_str(&format!("\n{place} {}", x.text));
        }
        if fix.rename {
            text.push_str("\nrename");
        }
        out.insert("fix", text);
    }
    out.retain(|_, x| !x.is_empty());
    out
}

/// Whether an error is one a checker finds. The export also holds what the
/// command says of the host functions that it has no table for, which is of no
/// file, and of the package's manifest.
fn of_the_checker(file: &str, message: &str) -> bool {
    let host = file.is_empty() && message.starts_with("nomi: no host table answers");
    let manifest = file.ends_with("nomi.toml") || message.contains("not declared in nomi.toml");
    !host && !manifest
}

/// What the text of a package's manifest says of it, which is at `dir`.
fn package(manifest: &str, dir: &Path) -> Package {
    let value = |key: &str| {
        let mut lines = manifest.lines().filter_map(|x| x.split_once('='));
        let found = lines.find(|x| x.0.trim() == key);
        found.map_or("", |x| x.1.trim())
    };
    let source = match value("source_locale").trim_matches('"') {
        "" => "en",
        tag => tag,
    };
    let data = crate::locale_data();
    let tags = |key: &str, partial: bool| -> Vec<Locale> {
        let tags = value(key).split('"').skip(1).step_by(2);
        let tags = tags.filter(|x| *x != source);
        tags.map(|tag| Locale {
            tag: tag.into(),
            partial,
            above: nomi_locale::locale_fallbacks(data, tag)
                .into_iter()
                .filter(|x| x != tag)
                .map(String::into)
                .collect(),
            gendered: !nomi_locale::grammar(data, tag).genders.is_empty(),
        })
        .collect()
    };
    let mut listed = tags("locales", false);
    listed.extend(tags("partial_locales", true));
    Package {
        name: value("name").trim_matches('"').into(),
        locales: Locales {
            source: source.into(),
            language: nomi_phrase::language_name(source).into(),
            listed,
            ..Locales::default()
        },
        ..given::on_disk(dir)
    }
}

/// Adds each catalog of the package at `dir`.
fn catalogs(
    sources: &mut Sources,
    files: &BTreeMap<FileId, String>,
    locales: &Locales,
    dir: &Path,
) {
    for &file in files.keys() {
        for locale in &locales.listed {
            let path = format!("{}/{}.toml", locale.tag, sources[file].module);
            let Ok(text) = fs::read_to_string(dir.join(&*locales.dir).join(path)) else {
                continue;
            };
            sources.add_catalog(file, &locale.tag, &text);
        }
    }
}

/// What a program came to.
enum Checked {
    /// Its files import each other in a way only the loader can follow, or
    /// Go's parser refuses it.
    Skipped,
    Errors(Box<Both>),
}

/// Go's errors and the crate's, and how the records of what is accepted
/// compare.
struct Both {
    want: Vec<Error>,
    got: Vec<Error>,
    records: Compared,
    given: (usize, Vec<String>),
}

/// The root of `package`, whose module `module` is at `path`. The name of
/// one that is not the program's own starts its modules' names.
fn root_of(path: &Path, package: &str, module: &str) -> PathBuf {
    let up = module.split('/').count() - usize::from(!package.is_empty());
    path.ancestors().nth(up).unwrap_or(path).into()
}

/// Adds the only file in `dir`, when there is one.
fn alone(sources: &mut Sources, dir: &Path) -> Option<FileId> {
    let mut entries = fs::read_dir(dir).ok()?;
    let (path, None) = (entries.next()?.ok()?.path(), entries.next()) else {
        return None;
    };
    let text = fs::read_to_string(&path).ok()?;
    let id = sources.add_broken("", path.file_stem()?.to_str()?, &text);
    sources.entry = Some(id);
    Some(id)
}

/// The files of the program at `dir`, by Go's names for them, beside std's.
/// Nothing for one of several files that Go names none of.
pub fn load(std: &Sources, dir: &Path) -> Option<(Sources, BTreeMap<FileId, String>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest = fs::read_to_string(dir.join("manifest.json")).unwrap_or_default();
    let mut sources = std.clone();
    let mut files = BTreeMap::new();
    let listed = manifest.split_once("\"files\": [").map_or("", |x| x.1);
    let listed = listed.split(']').next().unwrap_or_default();
    let mut roots = BTreeMap::new();
    for file in listed.split('{').skip(1) {
        let name = field(file, "name");
        let own = dir.join("src").join(&name);
        let path = if own.exists() { own } else { root.join(&name) };
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (package, module) = (field(file, "package"), field(file, "origin"));
        roots
            .entry(package.clone())
            .or_insert_with(|| root_of(&path, &package, &module));
        let id = sources.add_broken(&package, &module, &text);
        sources.entry.get_or_insert(id);
        files.insert(id, name);
    }
    if files.is_empty() {
        // Go names no files when a file does not parse or has a derive that
        // nothing can write.
        let src = dir.join("src");
        let id = alone(&mut sources, &src)?;
        roots.insert(String::new(), src);
        files.insert(id, sources[id].module.to_string() + ".nomi");
    }
    let mut table = Vec::new();
    for (name, dir) in &roots {
        let manifest = fs::read_to_string(dir.join("nomi.toml")).unwrap_or_default();
        let package = package(&manifest, dir);
        if name.is_empty() {
            catalogs(&mut sources, &files, &package.locales, dir);
        }
        let own = [(name, &*package.name, name)];
        let others = roots.keys().map(|to| (name, &**to, to));
        for (package, name, to) in own.into_iter().chain(others) {
            table.push(Row {
                package: package.clone(),
                name: name.to_string(),
                to: to.clone(),
                is_file: package == to || roots[to].join(format!("{name}.nomi")).is_file(),
            });
        }
        sources.describe(name, package);
        if roots.get("").is_some_and(|x| dir.starts_with(x)) {
            sources.hold(name);
        }
    }
    sources.read_imports(Arc::new(Table(table)));
    Some((sources, files))
}

fn check((std, std_keys): (&Sources, &Keys), dir: &Path) -> Checked {
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
    let Some((sources, files)) = load(std, dir) else {
        return Checked::Skipped;
    };
    if files.keys().any(|&x| !sources[x].errors.is_empty()) {
        return Checked::Skipped;
    }
    let mut want = Vec::new();
    // Records are exported for a program with no error of any kind.
    let mut accepted = true;
    // Warnings are exported for a program that runs.
    let mut runs = true;
    for row in read("diagnostics.jsonl").lines() {
        let is_error = field(row, "severity") == "error";
        runs &= !is_error;
        if is_error && field(row, "phase") != "check" {
            continue;
        }
        accepted &= !is_error;
        let part = |name: &str| field(row, name);
        let message = part("message");
        if !of_the_checker(&part("file"), &message) {
            continue;
        }
        want.push(Error {
            text: format!(
                "{}:{}:{}: {message}",
                part("file"),
                part("line"),
                part("col")
            ),
            kind: kind(&part("code"), &message),
            details: details_of(&Json::read(row)),
        });
    }
    // Std's bodies are checked once, by a test of their own. So what one of
    // them reaches of the program's is not seen here.
    let program = nomi_check::check_bodies_of(&sources, |x| files.contains_key(&x));
    let mut got = Vec::new();
    let runs = runs && program.diagnostics.is_empty();
    let warnings = program.warnings.iter().filter(|_| runs);
    for x in program.diagnostics.iter().chain(warnings) {
        let file = match &x.catalog {
            Some(locale) => sources.catalog_path(x.file, locale),
            None => files.get(&x.file).map_or("std".into(), String::clone),
        };
        let message = x.problem.message(&program);
        let text = format!("{file}:{}:{}: {message}", x.pos.line, x.pos.col);
        // Go found the file through a package.
        if message.starts_with("no module `") && !want.iter().any(|x| x.text == text) {
            return Checked::Skipped;
        }
        got.push(Error {
            text,
            kind: kind(x.problem.code(), &message),
            details: details_in(&sources, &program, &files, x),
        });
    }
    let mut records = Compared::default();
    let mut given = (0, Vec::new());
    if accepted && program.diagnostics.is_empty() {
        given = given::compared(&program, &files, &read("given.jsonl"));
        let rows = dir.join("elaboration.jsonl");
        records = compared(&sources, &program, (&files, std_keys), &rows);
    }
    Checked::Errors(Box::new(Both {
        want,
        got,
        records,
        given,
    }))
}

/// What every program came to.
#[derive(Default)]
struct Found {
    skipped: usize,
    programs: BTreeMap<String, (Vec<Error>, Vec<Error>)>,
    records: BTreeMap<&'static str, Compared>,
    /// How many rows of `given.jsonl` there are, and what differs in them.
    given: (usize, Vec<String>),
}

impl Found {
    /// The kinds of Go's errors that the crate reports none of.
    fn unported(&self) -> BTreeSet<&str> {
        let mut want: BTreeSet<&str> = BTreeSet::new();
        let mut got: BTreeSet<&str> = BTreeSet::new();
        for (theirs, ours) in self.programs.values() {
            want.extend(theirs.iter().map(|x| x.kind.as_str()));
            got.extend(ours.iter().map(|x| x.kind.as_str()));
        }
        want.difference(&got).copied().collect()
    }

    /// Each program's errors that are not the same on both sides.
    fn differences(&self, unported: &BTreeSet<&str>) -> Vec<String> {
        let mut out = Vec::new();
        for (name, (want, got)) in &self.programs {
            let want = want.iter().filter(|x| !unported.contains(x.kind.as_str()));
            let want: Vec<&Error> = want.collect();
            let mut left: Vec<&Error> = got.iter().collect();
            let mut same = true;
            for x in &want {
                match left.iter().position(|y| y.text == x.text) {
                    Some(at) => {
                        left.remove(at);
                    }
                    None => {
                        same = false;
                        out.push(format!("{name} - {}", x.text));
                    }
                }
            }
            for x in &left {
                out.push(format!("{name} + {}", x.text));
            }
            let mut pairs = want.iter().zip(got);
            if same && left.is_empty() && pairs.any(|(a, b)| a.text != b.text) {
                out.push(format!("{name} order"));
            }
        }
        out.iter().map(|x| x.replace('\n', "\\n")).collect()
    }
}

/// What differs in the errors that agree: each with its program, its kind,
/// the detail and both sides.
struct Differs<'f> {
    name: &'f str,
    error: &'f Error,
    field: &'static str,
    want: &'f str,
    have: &'f str,
}

impl Differs<'_> {
    fn how(&self) -> &'static str {
        match (self.want, self.have) {
            (_, "") => "missing",
            ("", _) => "alone",
            _ => "differs",
        }
    }
}

impl Found {
    fn details(&self) -> Vec<Differs<'_>> {
        let mut out = Vec::new();
        for (name, (want, got)) in &self.programs {
            let mut left: Vec<&Error> = got.iter().collect();
            for error in want {
                let Some(at) = left.iter().position(|x| x.text == error.text) else {
                    continue;
                };
                let mine = left.remove(at);
                let fields: BTreeSet<_> = error.details.keys().chain(mine.details.keys()).collect();
                for &field in fields {
                    let side = |x: &'_ Error| x.details.contains_key(field);
                    let want = if side(error) {
                        &*error.details[field]
                    } else {
                        ""
                    };
                    let have = if side(mine) {
                        &*mine.details[field]
                    } else {
                        ""
                    };
                    // What is printed of an error differs with its parts.
                    let printed = |x: &Error| {
                        let hints = x.details.get("hints").cloned();
                        (hints, x.details.get("related").cloned())
                    };
                    if field == "shown" && printed(error) != printed(mine) {
                        continue;
                    }
                    if want != have {
                        out.push(Differs {
                            name,
                            error,
                            field,
                            want,
                            have,
                        });
                    }
                }
            }
        }
        out
    }
}

const POPULATIONS: [&str; 5] = ["embedded", "files", "go", "spec", "tour"];

/// Every program of the export but std's modules, by its directory.
pub fn all(cases: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for population in POPULATIONS {
        let entries = fs::read_dir(cases.join(population)).expect("a directory of programs");
        for entry in entries {
            let name = entry.expect("an entry").file_name();
            names.push(format!("{population}/{}", name.to_string_lossy()));
        }
    }
    names
}

/// Runs `check` on each of `names`, several at a time.
pub fn each(names: &[String], check: impl Fn(&str) + Sync) {
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    check(name);
                }
            });
        }
    });
}

/// The errors of every program are Go's, and so are the records of each that
/// both sides accept.
#[test]
fn programs_agree_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let names = all(&cases);
    let (std, program) = crate::check();
    let std_keys = all_keys(&Writer::new(&std, &program));
    let started = Instant::now();
    let found = Mutex::new(Found::default());
    each(&names, |name| {
        let checked = check((&std, &std_keys), &cases.join(name));
        let mut found = found.lock().expect("no check has failed");
        match checked {
            Checked::Skipped => found.skipped += 1,
            Checked::Errors(both) => {
                let given = both.given.1.iter().map(|x| format!("{name} {x}"));
                found.given.1.extend(given);
                found.given.0 += both.given.0;
                found.programs.insert(name.into(), (both.want, both.got));
                let population = POPULATIONS.iter().find(|x| name.starts_with(**x));
                let of = found.records.entry(population.unwrap_or(&""));
                of.or_default().join(both.records, name);
            }
        }
    });
    let mut found = found.into_inner().expect("every check is done");
    let unported = found.unported();
    let differences = found.differences(&unported);
    report(&found, &unported, &differences, started);
    held("tests/std/unported.txt", unported.iter().copied());
    held(
        "tests/std/programs.txt",
        differences.iter().map(String::as_str),
    );
    let (rows, mut given) = std::mem::take(&mut found.given);
    given.sort();
    println!("{rows} rows of given.jsonl, {} differences", given.len());
    held("tests/std/given.txt", given.iter().map(String::as_str));
    let details = found.details();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for x in &details {
        let line = format!("{} {} [{}]", x.field, x.how(), x.error.kind);
        *counts.entry(line.replace('\n', "\\n")).or_default() += 1;
    }
    let counts: Vec<String> = counts.iter().map(|x| format!("{} {}", x.0, x.1)).collect();
    if let Some(path) = std::env::var_os("NOMI_CHECK_SHOW_DETAILS") {
        let shown = details.iter().map(|x| {
            let (error, want, have) = (&x.error.text, x.want, x.have);
            let field = x.field;
            format!(
                "{field} {} {}\n  {error}\n  Go   {want}\n  Rust {have}\n",
                x.how(),
                x.name
            )
        });
        fs::write(path, shown.collect::<String>()).expect("the details are written");
    }
    held("tests/std/details.txt", counts.iter().map(String::as_str));
    let mut all = Compared::default();
    let mut lines = Vec::new();
    for (population, records) in found.records {
        lines.extend(records.kinds().map(|x| format!("{population} {x}")));
        all.join(records, "");
    }
    all.report();
    held(
        "tests/std/program_elaboration.txt",
        lines.iter().map(String::as_str),
    );
}

fn report(found: &Found, unported: &BTreeSet<&str>, differences: &[String], started: Instant) {
    let all = found.programs.values().map(|x| x.0.len()).sum::<usize>();
    let mut out: BTreeMap<&str, usize> = BTreeMap::new();
    for x in found.programs.values().flat_map(|x| &x.0) {
        if unported.contains(x.kind.as_str()) {
            *out.entry(&x.kind).or_default() += 1;
        }
    }
    let left_out = out.values().sum::<usize>();
    let count = |sign: &str| {
        let signs = differences.iter().map(|x| x.split(' ').nth(1));
        signs.filter(|x| *x == Some(sign)).count()
    };
    println!(
        "{} programs checked in {:?}, {} skipped",
        found.programs.len(),
        started.elapsed(),
        found.skipped
    );
    println!(
        "{all} errors in Go, {left_out} of the {} unported kinds, {} missed, {} of the crate's \
         own, {} programs in another order",
        unported.len(),
        count("-"),
        count("+"),
        count("order")
    );
    let Some(path) = std::env::var_os("NOMI_CHECK_SHOW_PROGRAMS") else {
        return;
    };
    let mut text = differences.join("\n");
    text.push('\n');
    for (name, (want, got)) in &found.programs {
        if differences.contains(&format!("{name} order")) {
            for (side, errors) in [("Go", want), ("Rust", got)] {
                let said: Vec<&str> = errors.iter().map(|x| &*x.text).collect();
                text.push_str(&format!("{name} {side}\n    {}\n", said.join("\n    ")));
            }
        }
        for x in want {
            if unported.contains(x.kind.as_str()) {
                let message = x.text.replace('\n', "\\n");
                text.push_str(&format!("{name} ? [{}] {message}\n", x.kind));
            }
        }
    }
    fs::write(path, text).expect("the differences are written");
}

/// Requires the lines of a checked-in list to be `now`.
pub fn held<'n>(path: &str, now: impl Iterator<Item = &'n str>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    let now: Vec<&str> = now.collect();
    if std::env::var_os("NOMI_CHECK_WRITE").is_some() {
        let text: String = now.iter().map(|x| format!("{x}\n")).collect();
        fs::write(&path, text).expect("the list is written");
    }
    let listed = fs::read_to_string(&path).unwrap_or_default();
    let (listed, now) = (lines(&listed), now.into_iter().collect::<BTreeSet<_>>());
    let gone: Vec<&&str> = listed.difference(&now).take(20).collect();
    let new: Vec<&&str> = now.difference(&listed).take(20).collect();
    assert!(
        gone.is_empty() && new.is_empty(),
        "{}: listed and not found so: {gone:#?}\nfound and not listed: {new:#?}",
        path.display()
    );
}
