//! The thread that checks programs and publishes what is wrong.
//!
//! An edit checks the whole program again. Nothing of the check before is
//! kept but the text each file last parsed with, so no answer depends on the
//! order of the edits.
//!
//! The thread does one thing at a time: it takes the tasks that wait, or
//! checks one program, or publishes one file. A task that comes during a
//! check is taken before anything is published, so an editor is not told
//! where an error was before its last edit. The open documents are first, the
//! one that changed last before the others.
//!
//! # The program a file is checked in
//!
//! It is the first that reaches the file, of those that start in the entries
//! of its package: `main.nomi`, then the entry points and the tools. A file
//! that none reaches is its own entry.
//!
//! # A file that does not parse
//!
//! `nomi-check` reads only files that parse. For one that does not, the
//! parser's errors are published and nothing of the checker's. Its program is
//! checked with the last text of it that did parse, so what is wrong with
//! the other files stays right. When there was none, its program is not
//! checked. The other files are then their own entries, and those that reach
//! the broken one show the parser's errors alone.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nomi_compile::load::{self, Reading, Unread};
use nomi_project::{files, Manifest, Settings};
use serde_json::{json, Value};

use crate::diagnostics;
use crate::document::{parse, Document};
use crate::index::covers;
use crate::library::{module_of, Library};
use crate::position::Lines;
use crate::recover::{caught, Panic};
use crate::rpc;
use crate::uri;

/// How long an edit waits for the next one, so a run of typing is checked
/// once, at its end.
const DELAY: Duration = Duration::from_millis(50);

pub enum Task {
    /// A document that was opened.
    Open(Arc<Document>),
    /// The new text of one.
    Edit(Arc<Document>),
    /// A document that was closed, whose file may not be on the disk.
    Close(Arc<Document>),
    /// Files on the disk that nothing was said of yet.
    Closed(Vec<PathBuf>),
    /// Files that something else changed on the disk.
    Disk(Vec<Change>),
}

pub struct Change {
    pub path: PathBuf,
    /// Whether the file was there before and still is.
    pub is_same_file: bool,
}

/// What a check found.
enum Checked {
    /// The errors of each file that the program reaches, and None for one
    /// whose text does not parse.
    Whole(BTreeMap<PathBuf, Option<Vec<Value>>>),
    /// A file has never parsed.
    Blocked,
    /// The project is not one that loads.
    Unread(String),
    Panicked(Panic),
}

impl Checked {
    /// Whether the program is known to have the file at `path`.
    fn reaches(&self, path: &Path) -> bool {
        matches!(self, Checked::Whole(files) if files.contains_key(path))
    }
}

pub struct Checker {
    library: Arc<Library>,
    settings: Settings,
    /// The folder the editor opened.
    folder: Option<PathBuf>,
    out: Sender<Value>,
    open: BTreeMap<PathBuf, Arc<Document>>,
    /// The text that each file last parsed with.
    good: HashMap<PathBuf, Box<str>>,
    /// The programs that nothing changed since their check, by their entry.
    programs: BTreeMap<PathBuf, Checked>,
    /// The open files to publish, in order.
    first: VecDeque<PathBuf>,
    /// The closed ones, which wait for those.
    later: BTreeSet<PathBuf>,
    /// The closed files that an editor shows errors for.
    faulty: BTreeSet<PathBuf>,
    /// When the last edit has waited long enough.
    due: Instant,
}

impl Checker {
    pub fn new(
        library: Arc<Library>,
        settings: Settings,
        folder: Option<PathBuf>,
        out: Sender<Value>,
    ) -> Checker {
        Checker {
            library,
            settings,
            folder,
            out,
            open: BTreeMap::new(),
            good: HashMap::new(),
            programs: BTreeMap::new(),
            first: VecDeque::new(),
            later: BTreeSet::new(),
            faulty: BTreeSet::new(),
            due: Instant::now(),
        }
    }

    /// Does what `tasks` say, until the server stops.
    pub fn run(mut self, tasks: &Receiver<Task>) {
        loop {
            let task = match self.first.front().or(self.later.first()) {
                None => tasks.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(_) => match self.due.checked_duration_since(Instant::now()) {
                    Some(wait) => tasks.recv_timeout(wait),
                    None => tasks.try_recv().map_err(|x| match x {
                        TryRecvError::Empty => RecvTimeoutError::Timeout,
                        TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                    }),
                },
            };
            match task {
                Ok(task) => self.take(task),
                Err(RecvTimeoutError::Timeout) => self.step(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn take(&mut self, task: Task) {
        match task {
            Task::Open(document) => self.edit(document),
            Task::Edit(document) => {
                self.due = Instant::now() + DELAY;
                self.edit(document);
            }
            Task::Close(document) => {
                self.open.remove(&document.path);
                self.first.retain(|x| *x != document.path);
                self.forget(|x| x.reaches(&document.path));
                // An open document's errors are always published.
                self.faulty.insert(document.path.clone());
                self.later.insert(document.path.clone());
            }
            Task::Closed(files) => {
                let open = &self.open;
                self.later
                    .extend(files.into_iter().filter(|x| !open.contains_key(x)));
            }
            Task::Disk(changes) => {
                for Change { path, is_same_file } in changes {
                    match is_same_file {
                        // An open document's text is the editor's.
                        true if self.open.contains_key(&path) => continue,
                        true => self.forget(|x| x.reaches(&path)),
                        // Any import may lead to the file, or have led to it.
                        false => self.forget(|_| true),
                    }
                    self.stale(path);
                }
            }
        }
    }

    fn edit(&mut self, document: Arc<Document>) {
        let path = document.path.clone();
        self.later.remove(&path);
        self.faulty.remove(&path);
        self.open.insert(path.clone(), document);
        self.forget(|x| x.reaches(&path));
        self.first.retain(|x| *x != path);
        self.first.push_front(path);
    }

    /// Drops the programs that `is_old` says yes to, and those that no check
    /// has gone through, and has their files published again.
    fn forget(&mut self, is_old: impl Fn(&Checked) -> bool) {
        let is_old = |x: &Checked| !matches!(x, Checked::Whole(_)) || is_old(x);
        let old = self.programs.iter().filter(|x| is_old(x.1));
        let old: Vec<PathBuf> = old.map(|x| x.0.clone()).collect();
        for entry in old {
            match self.programs.remove(&entry) {
                Some(Checked::Whole(files)) => files.into_keys().for_each(|x| self.stale(x)),
                _ => self.stale(entry),
            }
        }
    }

    /// Has the file at `path` published again.
    fn stale(&mut self, path: PathBuf) {
        if self.open.contains_key(&path) {
            if !self.first.contains(&path) {
                self.first.push_back(path);
            }
        } else if self.folder.as_ref().is_some_and(|x| covers(x, &path)) {
            self.later.insert(path);
        }
    }

    /// Publishes the next file, or checks a program that it needs.
    fn step(&mut self) {
        let next = self.first.front().or(self.later.first());
        let Some(path) = next.cloned() else {
            return;
        };
        let document = self.open.get(&path).cloned();
        let Some(found) = self.found(&path, document.as_deref()) else {
            return;
        };
        self.first.retain(|x| *x != path);
        self.later.remove(&path);
        let uri = match &document {
            Some(document) => document.uri.clone(),
            None => {
                // An editor shows nothing for a file it was told nothing of.
                let was_faulty = self.faulty.remove(&path);
                if found.is_empty() && !was_faulty {
                    return;
                }
                if !found.is_empty() {
                    self.faulty.insert(path.clone());
                }
                uri::of(&path)
            }
        };
        let params = json!({"uri": uri, "diagnostics": found});
        let message = rpc::notification("textDocument/publishDiagnostics", params);
        // Nothing reads it once the server has stopped.
        _ = self.out.send(message);
    }

    /// What is wrong with the file at `path`, or None when a program was
    /// checked first.
    fn found(&mut self, path: &Path, document: Option<&Document>) -> Option<Vec<Value>> {
        if let Some(document) = document {
            let errors = &document.parsed().errors;
            if let Some(module) = module_of(path) {
                let is_own = self.library.text(&module) == Some(&document.text);
                return Some(match is_own {
                    true => Vec::new(),
                    false => vec![diagnostics::std_differs()],
                });
            }
            if !errors.is_empty() {
                return Some(diagnostics::of_parser(&document.text, errors));
            }
        } else if !path.is_file() {
            return Some(Vec::new());
        }
        let entry = self.program_of(path)?;
        Some(match &self.programs[&entry] {
            Checked::Whole(files) => match files.get(path).and_then(Option::as_ref) {
                Some(found) => found.clone(),
                None => unparsed(path),
            },
            Checked::Unread(why) if document.is_some() => vec![diagnostics::of_project(why)],
            Checked::Panicked(why) => vec![diagnostics::of_panic(why)],
            Checked::Blocked | Checked::Unread(_) => match document {
                Some(_) => Vec::new(),
                None => unparsed(path),
            },
        })
    }

    /// The entry of the program that the file at `path` is checked in, or None
    /// when one was checked first.
    fn program_of(&mut self, path: &Path) -> Option<PathBuf> {
        let root = files::root_of(path, self.folder.as_deref());
        let manifest = Manifest::load(&root, &self.settings).ok().flatten();
        let listed = manifest.map_or(Vec::new(), |x| x.entries(&root));
        let listed = listed.iter().map(|x| x.strip_suffix(".nomi").unwrap_or(x));
        let entries = std::iter::once("main").chain(listed);
        let entries = entries.map(|x| root.join(format!("{x}.nomi")));
        let entries = entries.filter(|x| self.open.contains_key(x) || x.is_file());
        let entries: Vec<PathBuf> = entries.collect();
        for entry in entries {
            if self.checked(&entry)?.reaches(path) {
                return Some(entry);
            }
        }
        self.checked(path)?;
        Some(path.to_path_buf())
    }

    /// The check of the program that starts in `entry`, or None when it was
    /// not made before.
    fn checked(&mut self, entry: &Path) -> Option<&Checked> {
        if !self.programs.contains_key(entry) {
            let checked = caught(|| self.check(entry));
            let checked = checked.unwrap_or_else(Checked::Panicked);
            // It may reach a file that another program did until now.
            if let Checked::Whole(files) = &checked {
                files.keys().for_each(|x| self.stale(x.clone()));
            }
            self.programs.insert(entry.to_path_buf(), checked);
            return None;
        }
        self.programs.get(entry)
    }

    fn check(&mut self, entry: &Path) -> Checked {
        let open = self.open.values();
        let broken = open.filter(|x| !x.parsed().errors.is_empty());
        let mut standing_in: HashMap<PathBuf, Box<str>> = broken
            .filter_map(|x| Some((x.path.clone(), self.good.get(&x.path)?.clone())))
            .collect();
        let loaded = loop {
            let text = |path: &Path| match (standing_in.get(path), self.open.get(path)) {
                (Some(good), _) => Ok(good.to_string()),
                (None, Some(document)) => Ok(document.text.clone()),
                (None, None) => fs::read_to_string(path),
            };
            let reading = Reading {
                settings: self.settings.clone(),
                bound: self.folder.as_deref(),
                text: &text,
            };
            match load::starting_in(&self.library.sources, entry, &reading) {
                Ok(loaded) => break loaded,
                Err(Unread::Disk(why)) => return Checked::Unread(why),
                Err(Unread::Refused(path, _)) => match self.good.get(&path) {
                    Some(good) if !standing_in.contains_key(&path) => {
                        standing_in.insert(path, good.clone());
                    }
                    _ => return Checked::Blocked,
                },
            }
        };
        let sources = &loaded.sources;
        // Std's bodies are not checked: they are this binary's own.
        let is_own = |file| loaded.paths.contains_key(&file);
        let program = nomi_check::check_bodies_of(sources, is_own);
        let mut found = BTreeMap::new();
        for (&file, path) in &loaded.paths {
            if standing_in.contains_key(path) {
                found.insert(path.clone(), None);
                continue;
            }
            let text = &sources[file].text;
            self.good.insert(path.clone(), text.clone());
            let mut errors = program
                .diagnostics
                .iter()
                .filter(|x| x.file == file)
                .peekable();
            let of_file = match errors.peek() {
                Some(_) => {
                    let lines = Lines::new(text);
                    errors
                        .map(|x| diagnostics::of_checker(x, &program, &lines))
                        .collect()
                }
                None => Vec::new(),
            };
            found.insert(path.clone(), Some(of_file));
        }
        Checked::Whole(found)
    }
}

/// The parser's errors in the file at `path` on the disk.
fn unparsed(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_default();
    diagnostics::of_parser(&text, &parse(&text).errors)
}
