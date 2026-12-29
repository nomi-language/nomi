//! What each command says of a project: Go's, in `reports.json`, and this one's
//! over the same files. `differ.txt` names each row that differs, under why.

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
use crate::{directory, read as read_text};

const DIFFER: &str = include_str!("differ.txt");

/// What the two said of one thing.
struct Row {
    kind: &'static str,
    name: String,
    go: String,
    rust: String,
}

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

/// A project of the export.
struct Project<'j> {
    json: &'j Json,
    name: &'j str,
    tree: PathBuf,
    /// The ways to reach a call that Go takes one of at random, each list as
    /// one text.
    chains: Vec<(String, String)>,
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

impl<'j> Project<'j> {
    fn new(json: &'j Json, export: &Path) -> Project<'j> {
        let mut chains = Vec::new();
        for (_, all) in json.get("chains").and_then(Json::members).unwrap_or(&[]) {
            let all = strings(Some(all));
            let all: Vec<_> = all.iter().map(|x| plain(x)).collect();
            let first = all[0].clone();
            chains.extend(all.into_iter().map(|x| (x, first.clone())));
        }
        chains.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
        Project {
            json,
            name: string(json, "name"),
            tree: export.join(string(json, "tree")),
            chains,
            rows: Vec::new(),
        }
    }

    /// `text` with nothing in it that can differ between two runs.
    fn settled(&self, text: &str) -> String {
        let mut text = plain(&text.replace(&*self.tree.to_string_lossy(), "$TREE"));
        for (at, (from, _)) in self.chains.iter().enumerate() {
            text = text.replace(from, &format!("<chain {at}>"));
        }
        for (at, (_, to)) in self.chains.iter().enumerate() {
            text = text.replace(&format!("<chain {at}>"), to);
        }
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

    fn row(&mut self, kind: &'static str, name: String, go: &str, rust: &str) {
        let (go, rust) = (self.settled(go), self.settled(rust));
        let name = format!("{} {name}", self.name);
        let name = name.trim_end().to_string();
        self.rows.push(Row {
            kind,
            name,
            go,
            rust,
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
            let go = [
                string(go, "out"),
                &failed(string(go, "err")),
                string(go, "manifest"),
            ];
            let ours = [&*ours, &failed(&error), &manifest.borrow()].join("\n==\n");
            self.row(kind, args.join(" "), &go.join("\n==\n"), &ours);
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
            let go = [string(go, "out"), string(go, "manifest")].join("\n==\n");
            let ours = [&*ours, &manifest.borrow()].join("\n==\n");
            self.row("add", key.clone(), &go, &ours);
        }
    }

    /// What `nomi update` prints of the project before and then this one.
    fn updated(&mut self, before: &Reached, after: &Reached) {
        let go = self.json.get("updated").unwrap();
        let entries = strings(go.get("args"));
        let after = after.as_ref().map_err(String::as_str);
        let ours = dependency::updated(&entries, before.as_ref().ok(), after);
        self.row("update", String::new(), string(go, "out"), &ours);
    }

    /// What nomi.toml's lists refuse in the program of one file.
    fn refusals(&mut self, file: &str, go: &Json, ours: &Result<Read, String>) {
        let failed = string(go, "failed");
        let is_same = failed.is_empty() == ours.is_ok();
        if !is_same || ours.is_err() {
            let why = ours.as_ref().err().map_or("", |x| x);
            let ours = if is_same { failed } else { why };
            self.row("checks", file.into(), failed, ours);
            return;
        }
        let Ok(ours) = ours else { return };
        for (kind, ours) in ours.refusals() {
            let go = go.get(kind).filter(|x| **x != Json::Null);
            // The short form, which a test's Go prints.
            let go = go.map_or(String::new(), |x| string(x, "text").to_string());
            self.row(kind, file.into(), &go, &lines(&ours));
        }
        let all = go.get("check").filter(|x| **x != Json::Null);
        let all = all.map(|x| strings(x.get("all"))).unwrap_or_default();
        self.row("all", file.into(), &all.join("\n"), &lines(&ours.every()));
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

#[test]
fn reports_are_go_s() {
    let Some(export) = directory("NOMI_EFFECTS_EXPORT") else {
        return;
    };
    let export = export.canonicalize().unwrap();
    let text = read_text(export.join("reports.json"));
    let json = Json::parse(&text).unwrap();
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
                let mut one = Project::new(one, &export);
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
            let mut one = Project::new(one, &export);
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
            rust: ours,
        });
    }
    rows.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    let mut counts: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
    let (mut found, listed) = (BTreeSet::new(), listed());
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
    if let Some(to) = std::env::var_os("NOMI_EFFECTS_DIFFER") {
        std::fs::write(to, &wrong).unwrap();
    }
    assert!(!rows.is_empty());
    let shown: String = wrong.lines().take(80).map(|x| format!("{x}\n")).collect();
    assert!(wrong.is_empty(), "{shown}");
}
