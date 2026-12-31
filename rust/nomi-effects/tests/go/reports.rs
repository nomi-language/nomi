//! What each command says of a project: Go's, in `reports.json`, and this one's
//! over the same files. `differ.txt` names each row that differs, under why. All
//! of those are of projects of the repository, which only an export has.
//!
//! `cases/reports.txt` has what `reports.json` has, of the projects in
//! `cases/projects.txt` alone. A line is an object of JSON with its texts in
//! quotes (`in_json` of nomi-text's `tests/json`): a `project`, or one element
//! of a list that the project before it has, under the list's name.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use nomi_check::source::Sources;
use nomi_compile::effects::report as printed;
use nomi_compile::lines;
use nomi_compile::std::locale_data;
use nomi_effects::report::Mode;
use nomi_effects::{dependency, report, Reach};
use nomi_project::Settings;
use nomi_vm::Json;

use crate::programs::Read;
use crate::{directory, json, read as read_text};

const DIFFER: &str = include_str!("differ.txt");

/// What the two said of one thing.
struct Row {
    kind: &'static str,
    name: String,
    go: String,
    rust: String,
    /// Its line in the committed cases, from 0, and what each field of it that
    /// differs is to be for the two to agree.
    line: usize,
    fields: Vec<(String, String)>,
}

const EXPORT: &str = "NOMI_EFFECTS_EXPORT";

/// The field that says where an element is in the committed cases.
const LINE: &str = "line";

/// What the programs of a project reach, or why it does not check.
type Reached = Result<Reach, String>;

/// Runs `with` a host that saves a text in `manifest`.
fn with_host<T>(manifest: &RefCell<String>, with: impl FnOnce(&report::Host) -> T) -> T {
    let settings = Settings::of_command(locale_data);
    with(&report::Host {
        settings: &settings,
        line: &|x| lines(&[printed(x)]),
        save: &|_, text| {
            *manifest.borrow_mut() = text.to_string();
            Ok(())
        },
    })
}

/// `text` with no type arguments in the name of a function. Go's builder names
/// an instance `Rows<Order>.fold`, and `nomi-build` names each `Rows.fold`.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let (mut depth, mut last) = (0, ' ');
    for c in text.chars() {
        let opens = c == '<' && (depth > 0 || last.is_alphanumeric());
        depth += usize::from(opens);
        if depth == 0 {
            out.push(c);
        }
        depth -= usize::from(c == '>' && depth > 0);
        last = c;
    }
    out
}

/// The ways to one call that Go takes any of, one in one run and another in the
/// next.
struct Ways {
    site: String,
    all: Vec<String>,
}

fn ways(of: &Json) -> Vec<Ways> {
    let all = of.get("ways").and_then(Json::items).unwrap_or_default();
    let one = |x: &Json| Ways {
        site: string(x, "site").to_string(),
        all: strings(x.get("ways")).iter().map(|x| plain(x)).collect(),
    };
    all.iter().map(one).collect()
}

/// Whether `text` names `site`, the last of a path or the whole of it.
fn names(text: &str, site: &str) -> bool {
    text.match_indices(site).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + site.len()..].chars().next();
        let is_of_name = |x: char| x.is_alphanumeric() || x == '_';
        !before.is_some_and(is_of_name) && !after.is_some_and(is_of_name)
    })
}

/// The way that `line` names, and what is before it: the end of the line, or a
/// text of JSON.
fn way_of(line: &str) -> Option<(&str, String)> {
    let at = line.find("reached from ")?;
    let (before, way) = line.split_at(at);
    let Some(quoted) = before.strip_suffix('"') else {
        return Some((before, way.trim_end().to_string()));
    };
    let text = line[quoted.len()..].trim_end().trim_end_matches(',');
    let text = Json::parse(text).ok()?;
    Some((before, text.str()?.to_string()))
}

/// `text` with the first of the ways to a call for any of them.
///
/// The notes of a refusal say where the project's code leads to the function
/// that holds the call. They are of the instance that the way is of, so they
/// change with it. Go's are not in the export, and those of such a call are left
/// out.
fn settled(text: &str, ways: &[Ways]) -> String {
    // What is between one way and the next names the call.
    let (mut out, mut near, mut varies) = (String::new(), String::new(), false);
    for line in text.split_inclusive('\n') {
        let is_note = line.contains(": note: ");
        varies &= is_note || line.contains(": help: ");
        if is_note && varies {
            continue;
        }
        let found = way_of(line).and_then(|(before, way)| {
            near += before;
            let named = std::mem::take(&mut near);
            let mut all = ways.iter().filter(|x| names(&named, &x.site));
            Some((before, all.find(|x| x.all.contains(&way))?))
        });
        match found {
            Some((before, one)) => {
                out += &format!("{before}{}\n", one.all[0]);
                varies = true;
            }
            None => {
                out += line;
                near += line;
            }
        }
    }
    out
}

/// A project of the export.
struct Project<'j> {
    json: &'j Json,
    name: &'j str,
    tree: PathBuf,
    ways: Vec<Ways>,
    rows: Vec<Row>,
}

fn strings(of: Option<&Json>) -> Vec<String> {
    let items = of.and_then(Json::items).unwrap_or_default();
    let items = items.iter().filter_map(Json::str);
    items.map(str::to_string).collect()
}

fn string<'j>(of: &'j Json, name: &str) -> &'j str {
    of.get(name).and_then(Json::str).unwrap_or_default()
}

fn line_of(of: &Json) -> usize {
    of.get(LINE).and_then(Json::int).unwrap_or(0) as usize
}

fn quoted(text: &str) -> String {
    json::quote(text.as_bytes())
}

impl<'j> Project<'j> {
    fn new(json: &'j Json, export: &Path) -> Project<'j> {
        Project {
            json,
            name: string(json, "name"),
            tree: export.join(string(json, "tree")),
            ways: ways(json),
            rows: Vec::new(),
        }
    }

    /// `text` with nothing in it that can differ between two runs. `ways` is of
    /// the walks that it tells of.
    fn settled(&self, text: &str, ways: &[Ways]) -> String {
        let text = plain(&text.replace(&*self.tree.to_string_lossy(), "$TREE"));
        let text = settled(&text, ways);
        // Why a body does not lower is each builder's to say.
        let mut out = String::new();
        for line in text.split_inclusive('\n') {
            let why = "held as their bounds, does not lower: ";
            match line.split_once(why) {
                Some((before, _)) => out += &format!("{before}{why}...\n"),
                None => out += line,
            }
        }
        out
    }

    /// A row of the whole project's walks.
    /// `parts` are the fields of `of` that it compares, each as Go has it and
    /// as this crate does.
    fn row(&mut self, kind: &'static str, name: String, of: &Json, parts: &[(&str, &str, &str)]) {
        let parts = parts.iter().map(|(field, go, rust)| {
            let [go, rust] = [go, rust].map(|x| self.settled(x, &self.ways));
            (field.to_string(), go, rust)
        });
        self.row_of(kind, name, of, parts.collect());
    }

    fn row_of(
        &mut self,
        kind: &'static str,
        name: String,
        of: &Json,
        parts: Vec<(String, String, String)>,
    ) {
        let name = format!("{} {name}", self.name);
        let joined = |of: fn(&(String, String, String)) -> &str| {
            parts.iter().map(of).collect::<Vec<_>>().join("\n==\n")
        };
        self.rows.push(Row {
            kind,
            name: name.trim_end().to_string(),
            go: joined(|x| &x.1),
            rust: joined(|x| &x.2),
            line: line_of(of),
            fields: parts
                .into_iter()
                .filter(|x| x.1 != x.2)
                .map(|x| (x.0, quoted(&x.2)))
                .collect(),
        });
    }

    fn compare(&mut self, std: &Sources) -> Reached {
        let path = self.tree.join(string(self.json, "path"));
        let mut read: Vec<Result<Read, String>> = Vec::new();
        let programs = self.json.get("programs").and_then(Json::items);
        let programs = programs.unwrap_or_default();
        for of in programs {
            let file = string(of, "file");
            let one = crate::programs::read(std, &self.tree.join(file));
            self.refusals(file, of, &one);
            read.push(one);
        }
        // Go has no list of programs for one file.
        if programs.is_empty() && path.is_file() {
            read.push(crate::programs::read(std, &path));
        }
        // The first that does not check, as its export has it.
        let failed = read.iter().zip(programs);
        let mut failed = failed.filter(|x| x.0.is_err());
        let failed = failed.next().map(|x| {
            let at = self.tree.join(string(x.1, "file"));
            let why = string(x.1, "failed");
            format!("{} does not check: {why}", at.display())
        });
        let failed = failed.or_else(|| read.iter().find_map(|x| x.as_ref().err().cloned()));
        let mut reach = Reach::default();
        for one in read.iter().flatten() {
            one.held(|held| held.add_to(&mut reach, &one.whole));
        }
        let reach = match failed {
            Some(why) => Err(why),
            None if read.is_empty() => Err("no Nomi files".to_string()),
            None => Ok(reach),
        };
        // A workspace's report is each member's, which has its own.
        if !path.join("nomi-workspace.toml").is_file() {
            self.reports(&reach, path.is_file());
        }
        self.added(&reach);
        reach
    }

    /// What `nomi effects` prints.
    fn reports(&mut self, reach: &Reached, is_file: bool) {
        let all = self.json.get("reports").and_then(Json::items);
        for go in all.unwrap_or_default() {
            let args = strings(go.get("args"));
            let manifest = RefCell::new(String::new());
            let args_of = report::Args::parse(&args).unwrap();
            let kind = match args_of.mode {
                Mode::Report => "lists",
                Mode::Write => "write",
                Mode::Check => "--check",
                Mode::Why(_) => "why",
                Mode::Tree { .. } => "tree",
            };
            let ours = match reach {
                Ok(reach) => with_host(&manifest, |host| reach.report(&args_of, is_file, host)),
                Err(why) if programs_of_go(self.json) == 0 => Err(why.clone()),
                Err(_) => Err("nomi check: failed".to_string()),
            };
            let (ours, error) = match ours {
                Ok(x) if x.is_failed => (x.text, "failed".to_string()),
                Ok(x) => (x.text, String::new()),
                Err(why) => (String::new(), why),
            };
            // How the command says that it failed is its caller's.
            let failed = |x: &str| match x {
                "nomi check: failed" | "check failed" => "failed".to_string(),
                x => x.to_string(),
            };
            let parts = [
                ("out", string(go, "out"), &*ours),
                ("err", &failed(string(go, "err")), &failed(&error)),
                ("manifest", string(go, "manifest"), &manifest.borrow()),
            ];
            self.row(kind, args.join(" "), go, &parts);
        }
    }

    /// What `nomi add` prints of each entry.
    fn added(&mut self, reach: &Reached) {
        let all = self.json.get("added").and_then(Json::items);
        for go in all.unwrap_or_default() {
            let key = &strings(go.get("args"))[0];
            let manifest = RefCell::new(String::new());
            let after = reach.as_ref().map_err(String::as_str);
            let ours = with_host(&manifest, |host| dependency::added(key, after, host));
            let parts = [
                ("out", string(go, "out"), &*ours),
                ("manifest", string(go, "manifest"), &manifest.borrow()),
            ];
            self.row("add", key.clone(), go, &parts);
        }
    }

    /// What `nomi update` prints of the project before and then this one.
    fn updated(&mut self, before: &Reached, after: &Reached) {
        let go = self.json.get("updated").unwrap();
        let entries = strings(go.get("args"));
        let after = after.as_ref().map_err(String::as_str);
        let ours = dependency::updated(&entries, before.as_ref().ok(), after);
        self.row(
            "update",
            String::new(),
            go,
            &[("out", string(go, "out"), &ours)],
        );
    }

    /// What nomi.toml's lists refuse in the program of one file.
    fn refusals(&mut self, file: &str, go: &Json, ours: &Result<Read, String>) {
        let failed = string(go, "failed");
        let is_same = failed.is_empty() == ours.is_ok();
        if !is_same || ours.is_err() {
            let why = ours.as_ref().err().map_or("", |x| x);
            let ours = if is_same { failed } else { why };
            self.row("checks", file.into(), go, &[("failed", failed, ours)]);
            return;
        }
        let Ok(ours) = ours else { return };
        let ways = ways(go);
        for (kind, ours) in ours.refusals() {
            // The short form, which a test's Go prints.
            let theirs = go.get(kind).map_or("", |x| string(x, "text"));
            let [theirs, ours] = [theirs, &lines(&ours)].map(|x| self.settled(x, &ways));
            let field = format!("{kind}/text");
            self.row_of(kind, file.into(), go, vec![(field, theirs, ours)]);
        }
        let every = strings(go.get("check").and_then(|x| x.get("all")));
        let both = [&*every.join("\n"), &lines(&ours.every())];
        let [theirs, ours] = both.map(|x| self.settled(x, &ways));
        let field = "check/all".to_string();
        self.row_of("all", file.into(), go, vec![(field, theirs, ours)]);
        // It is a list of lines.
        let row = self.rows.last_mut().unwrap();
        let all = row.rust.lines().map(quoted).collect::<Vec<_>>();
        if let Some(field) = row.fields.first_mut() {
            field.1 = format!("[{}]", all.join(","));
        }
    }
}

/// How many programs of a project Go names, which is none for one file.
fn programs_of_go(project: &Json) -> usize {
    let all = project.get("programs").and_then(Json::items);
    all.unwrap_or_default().len()
}

/// The rows that `differ.txt` names, each a kind and a name.
fn listed() -> BTreeSet<&'static str> {
    let lines = DIFFER.lines().map(str::trim);
    lines
        .filter(|x| !x.is_empty() && !x.starts_with('#'))
        .collect()
}

/// The committed cases in the form of `reports.json`.
fn committed(file: &str) -> Json {
    let push = |of: &mut Vec<(String, Json)>, name: &str, one: Json| {
        if let Some((_, Json::Array(all))) = of.iter_mut().find(|x| x.0 == name) {
            return all.push(one);
        }
        of.push((name.to_string(), Json::Array(vec![one])));
    };
    let (mut projects, mut whole) = (Vec::new(), Vec::new());
    for (at, line) in file.lines().enumerate() {
        let read = Json::parse(&json::in_json(line));
        let Ok(Json::Object(mut line)) = read else {
            panic!("line {}: {read:?}", at + 1);
        };
        if line[0].0 == "project" {
            line[0].0 = "name".to_string();
            projects.push(line);
            continue;
        }
        let (name, mut one) = line.remove(0);
        let Json::Object(fields) = &mut one else {
            panic!("line {}: no {name}", at + 1);
        };
        fields.push((LINE.to_string(), Json::Number(at as f64)));
        match (&*name, projects.last_mut()) {
            ("usage", _) => push(&mut whole, "usage", one),
            ("updated", Some(project)) => project.push((name, one)),
            (_, project) => push(project.expect("a project"), &name, one),
        }
    }
    let projects = projects.into_iter().map(Json::Object).collect();
    whole.push(("projects".to_string(), Json::Array(projects)));
    Json::Object(whole)
}

/// Writes the files of `cases/projects.txt`, each project in a tree of its own
/// as `madeUp` of the Go test has them.
fn write_projects(to: &Path) {
    let text = format!("\n{}", read_text(json::committed("projects.txt")));
    for (at, project) in text.split("\n=== ").skip(1).enumerate() {
        let tree = to.join(format!("trees/made-{:03}", at + 1));
        for file in project.split("\n--- ").skip(1) {
            let (path, text) = file.split_once('\n').unwrap_or((file, ""));
            let path = tree.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = text.strip_suffix('\n').unwrap_or(text);
            std::fs::write(path, format!("{text}\n")).unwrap();
        }
    }
}

#[test]
fn reports_are_go_s() {
    if let Some(export) = directory(EXPORT) {
        let text = read_text(export.join("reports.json"));
        let json = Json::parse(&text).unwrap();
        return compare(&export.canonicalize().unwrap(), &json, "");
    }
    let own = std::env::temp_dir().canonicalize().unwrap();
    let own = own.join(format!("nomi-effects-{}", std::process::id()));
    write_projects(&own);
    let file = read_text(json::committed("reports.txt"));
    let compared = std::panic::catch_unwind(|| compare(&own, &committed(&file), &file));
    std::fs::remove_dir_all(&own).unwrap();
    if let Err(why) = compared {
        std::panic::resume_unwind(why);
    }
}

/// Holds the projects under `export` to what `json` says of them. `file` is the
/// text of the committed cases, or empty.
fn compare(export: &Path, json: &Json, file: &str) {
    let only = std::env::var("NOMI_EFFECTS_ONLY").unwrap_or_default();
    let all = json.get("projects").and_then(Json::items).unwrap();
    let all = all.iter().filter(|x| string(x, "name").contains(&only));
    let all: Vec<_> = all.collect();
    let std = nomi_compile::std::sources().unwrap_or_else(|_| panic!("std does not parse"));
    let (next, rows) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let reached: Vec<Mutex<Option<Reached>>> = all.iter().map(|_| Mutex::default()).collect();
    let workers = std::thread::available_parallelism().map_or(4, |x| x.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let work = || loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(one) = all.get(at) else { return };
                let mut one = Project::new(one, export);
                *reached[at].lock().unwrap() = Some(one.compare(&std));
                rows.lock().unwrap().append(&mut one.rows);
            };
            // A program can nest deeper than a thread's own stack holds.
            let of = std::thread::Builder::new().stack_size(256 << 20);
            of.spawn_scoped(scope, work).unwrap();
        }
    });
    let mut rows = rows.into_inner().unwrap();
    for (at, one) in all.iter().enumerate() {
        let is_updated = one.get("updated").is_some_and(|x| *x != Json::Null);
        // The project before is the one before in the export.
        if at > 0 && is_updated && only.is_empty() {
            let mut one = Project::new(one, export);
            let [before, after] = [at - 1, at].map(|x| reached[x].lock().unwrap());
            one.updated(before.as_ref().unwrap(), after.as_ref().unwrap());
            rows.append(&mut one.rows);
        }
    }
    let usage = json.get("usage").and_then(Json::items).unwrap();
    for go in usage {
        let args = strings(go.get("args"));
        let ours = report::Args::parse(&args).err().unwrap_or_default();
        rows.push(Row {
            kind: "usage",
            name: args.join(" "),
            go: string(go, "err").to_string(),
            line: line_of(go),
            fields: vec![("err".to_string(), quoted(&ours))],
            rust: ours,
        });
    }
    rows.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    let mut counts: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
    let is_export = file.is_empty();
    let listed = if is_export { listed() } else { BTreeSet::new() };
    let (mut found, mut written) = (BTreeSet::new(), BTreeMap::new());
    let mut wrong = String::new();
    for x in &rows {
        let count = counts.entry(x.kind).or_default();
        let is_same = x.go == x.rust;
        count[usize::from(!is_same)] += 1;
        // Those that both say nothing of.
        count[2] += usize::from(is_same && x.go.is_empty());
        if !is_same {
            let name = format!("{} {}", x.kind, x.name);
            if !listed.contains(&*name) {
                wrong += &format!("== {name}\n-- go\n{}\n-- rust\n{}\n", x.go, x.rust);
                let line = file.lines().nth(x.line).unwrap_or_default().to_string();
                let line: &mut String = written.entry(x.line).or_insert(line);
                for (field, value) in x.fields.iter().filter(|_| !is_export) {
                    // The line's one field is the element.
                    let list = line.split('"').nth(1).unwrap_or_default();
                    *line = json::with(line, &format!("{list}/{field}"), value);
                }
            }
            found.insert(name);
        }
    }
    for (kind, [same, differ, empty]) in counts {
        println!("{kind}: {same} agree ({empty} with nothing to say), {differ} differ");
    }
    if only.is_empty() {
        for x in listed.iter().filter(|x| !found.contains(**x)) {
            wrong += &format!("== {x}\nis in differ.txt and does not differ\n");
        }
    }
    if !is_export && json::write(EXPORT, "reports.txt", file, &written) {
        return;
    }
    if let Some(to) = std::env::var_os("NOMI_EFFECTS_DIFFER") {
        std::fs::write(to, &wrong).unwrap();
    }
    assert!(!rows.is_empty());
    let shown: String = wrong.lines().take(80).map(|x| format!("{x}\n")).collect();
    assert!(wrong.is_empty(), "{shown}");
}
