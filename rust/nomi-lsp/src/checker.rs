//! The thread that checks programs and publishes what is wrong.
//!
//! An edit checks the whole program again. Of the check before it takes the
//! trees of the files whose text is the same and nothing else, so no answer
//! depends on the order of the edits.
//!
//! The thread does one thing at a time: it takes the tasks that wait, or
//! checks one program, or publishes one file. A task that changes a text ends
//! the check that runs ([`Unread`]) and is taken before anything is published,
//! so an editor is not told where an error was before its last edit. A request
//! that waits for a program ([`Task::Ask`]) is first, and it waits for no
//! typing to end. Then come the open documents, the one that changed last
//! before the others.
//!
//! # The file that was edited
//!
//! It is checked before its program is, with the bodies of no other file, and
//! what that finds is published at once (`Checker::early`). A few kinds of
//! problem depend on other bodies too, and [`diagnostics::needs_others`] lists
//! them. The check of the whole program comes behind it and says the rest.
//!
//! A request that needs no body of another file ([`Reads::Own`]) reads the
//! first of the two while there is no second, since an editor asks for the
//! colors of a file at each edit. Every other request reads the second.
//!
//! # The program a file is checked in
//!
//! It is the first that reaches the file, of those that start in the entries
//! of its package: `main.nomi`, then the entry points and the tools. A file
//! that none reaches is its own entry.
//!
//! # What the lowered program says
//!
//! Once the open files are published, and an edit is some time ago, each is
//! lowered as the program that starts in it, on a thread of its own
//! (`lowering`), so no request and no check waits for that. The next change of
//! any text ends it. What it finds is published with what the checks say, until
//! the next lowering of the file: in between it is of the text before.
//!
//! # Manifests and catalogs
//!
//! They are documents too ([`Kind`]), and what is said of one is put together
//! from what each program says there (`found_in_input`): the error that keeps
//! a project from loading, those of the texts of a catalog, and those of the
//! lists of effects, which the lowerings find. An open manifest also has what
//! is wrong with its own text, and the names in its lists that nothing needs.
//! For those the thread that lowers works out what the project's programs
//! reach.
//!
//! An edit of a manifest checks every program again, since it can change what
//! any import leads to, and one of a catalog the programs that read it. Neither
//! is a file that is checked first on its own.
//!
//! # A file that does not parse
//!
//! It is checked for what the parser reads of it. The parser's errors come
//! first, and nothing is said of a declaration that the parser passed over a
//! part of.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nomi_check::arena::FileId;
use nomi_check::render::Report;
use nomi_check::source::{Sources, Stop};
use nomi_compile::load::Reading;
use nomi_project::{files, Manifest, Settings};
use serde_json::{json, Value};

use crate::diagnostics::{self, Findings, Shown};
use crate::document::Document;
use crate::index::{self, covers};
use crate::inputs::{self, Kind, Placed};
use crate::library::{module_of, Library};
use crate::lowering::{Errors, File, Job, Lowered, Lowerer, Taken};
use crate::manifests;
use crate::recover::{caught, Panic};
use crate::rpc;
use crate::uri;
use crate::view::{Unchecked, View, Views};

/// How long an edit waits for the next one, so a run of typing is checked
/// once, at its end.
const DELAY: Duration = Duration::from_millis(50);

/// How long an edit waits before its program is lowered, which nobody waits
/// for.
const SETTLED: Duration = Duration::from_millis(400);

/// How many programs are kept for the requests, of those that open files are
/// checked in.
pub const KEPT: usize = 4;

/// How many are kept of those with all the files of a package. A search reads
/// one of every package that writes the name, and checks those that are not
/// kept. This many take 540 MB when they are small.
const PACKAGES: usize = 100;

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
    /// A request that waits for the program a file is checked in, as it is
    /// with everything that was said before.
    Ask(Ask),
    /// The end of the lowering that ran.
    Lowered(Lowered),
    /// What the programs of the project with this manifest reach is known.
    Reached(PathBuf),
    /// Gets something once nothing is left to check, to publish or to lower.
    Rest(Sender<()>),
    /// The server stops. The thread that lowers holds a sender too, and waits
    /// for this one, so the end of the channel would never come.
    End,
}

impl Task {
    /// Whether a check that began before it may be of an old text.
    fn changes(&self) -> bool {
        matches!(
            self,
            Task::Open(_) | Task::Edit(_) | Task::Close(_) | Task::Disk(_) | Task::End
        )
    }
}

/// How many tasks that change a text were sent and not taken yet. While there
/// are any, a check ends as soon as it can. The second is how many there ever
/// were: a lowering, which another thread does, ends at the next one.
#[derive(Clone, Default)]
pub struct Unread(Arc<AtomicUsize>, Arc<AtomicUsize>);

impl Unread {
    /// Counts `task`, which is sent next.
    pub fn sent(&self, task: &Task) {
        if task.changes() {
            self.0.fetch_add(1, Ordering::Relaxed);
            self.1.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn taken(&self, task: &Task) {
        if task.changes() {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn are_there(&self) -> bool {
        self.0.load(Ordering::Relaxed) > 0
    }

    fn stop(&self) -> Stop {
        let unread = self.clone();
        Arc::new(move || unread.are_there())
    }

    /// Says yes from the next change on.
    fn at_next(&self) -> Stop {
        let (all, now) = (self.1.clone(), self.1.load(Ordering::Relaxed));
        Arc::new(move || all.load(Ordering::Relaxed) != now)
    }
}

pub struct Ask {
    /// The file that the request is about, or a folder when it looks for the
    /// name of something that is in none.
    pub path: PathBuf,
    pub reads: Reads,
    /// Gets nothing when the project does not load.
    pub answer: Sender<Vec<Part>>,
}

/// How much of a program a request reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reads {
    /// The bodies of the file, and what every file declares.
    Own,
    /// All of the file's program.
    Program,
    /// The programs of all of the project where this name may be.
    Project(String),
}

/// A program, and the files of the project that it is asked about.
pub struct Part {
    pub view: Arc<View>,
    pub files: Vec<FileId>,
}

/// The files that share a root: a package, or a program without a manifest.
struct Group {
    root: PathBuf,
    files: Vec<PathBuf>,
}

pub struct Change {
    pub path: PathBuf,
    /// Whether the file was there before and still is.
    pub is_same_file: bool,
}

/// What a check found.
enum Checked {
    /// What is wrong with each file that the program reaches.
    Whole(BTreeMap<PathBuf, Vec<Value>>),
    /// The project is not one that loads, and the error in the manifest that
    /// says why.
    Unread(String, Option<Box<Report>>),
    Panicked(Panic),
}

impl Checked {
    /// Whether the program is known to have the file at `path`.
    fn reaches(&self, path: &Path) -> bool {
        matches!(self, Checked::Whole(files) if files.contains_key(path))
    }

    /// The manifests and the catalogs that it says something of, or read.
    fn inputs(&self) -> Vec<PathBuf> {
        match self {
            Checked::Whole(files) => { files.keys() }
                .filter(|x| !Kind::of(x).is_source())
                .cloned()
                .collect(),
            Checked::Unread(_, why) => why.iter().map(|x| PathBuf::from(&x.path)).collect(),
            Checked::Panicked(_) => Vec::new(),
        }
    }
}

/// What a check of the edited file alone found.
struct Early {
    path: PathBuf,
    /// Without the bodies of the other files.
    view: Arc<View>,
    found: Vec<Value>,
}

/// What the last check of a whole program said of an open file.
struct Said {
    /// Where the program starts.
    entry: PathBuf,
    found: Vec<Value>,
}

pub struct Checker {
    library: Arc<Library>,
    settings: Settings,
    /// The folder the editor opened.
    folder: Option<PathBuf>,
    /// Whether the editor shows the other places that an error names.
    takes_related: bool,
    out: Sender<Value>,
    open: BTreeMap<PathBuf, Arc<Document>>,
    unread: Unread,
    /// The file that was edited last, until it is checked.
    edited: Option<PathBuf>,
    /// What was published before the program was checked, until something
    /// changes a text.
    early: Option<Early>,
    said: BTreeMap<PathBuf, Said>,
    /// The programs that nothing changed since their check, by their entry.
    programs: BTreeMap<PathBuf, Checked>,
    /// The last programs whole, for the requests.
    views: Arc<Views>,
    /// The groups of files below a root, until another file is there.
    groups: BTreeMap<PathBuf, Arc<Vec<Group>>>,
    /// The program of all the files of a group, until one of them changes.
    wholes: Views,
    /// The requests that wait, in order.
    asks: VecDeque<Ask>,
    /// The open files to publish, in order.
    first: VecDeque<PathBuf>,
    /// The closed ones, which wait for those.
    later: BTreeSet<PathBuf>,
    /// The closed files that an editor shows errors for.
    faulty: BTreeSet<PathBuf>,
    /// When the last edit has waited long enough.
    due: Instant,
    lowerer: Lowerer,
    /// The open files to lower, in order, and the open manifests whose
    /// programs' reach is wanted.
    unlowered: VecDeque<PathBuf>,
    /// When the last edit has waited long enough for that, and its file.
    settled: Instant,
    typed: Option<PathBuf>,
    /// Who waits for a rest.
    resting: Vec<Sender<()>>,
}

impl Checker {
    pub fn new(
        library: Arc<Library>,
        settings: Settings,
        folder: Option<PathBuf>,
        takes_related: bool,
        views: Arc<Views>,
        lowerer: Lowerer,
        out: Sender<Value>,
    ) -> Checker {
        Checker {
            library,
            settings,
            folder,
            takes_related,
            out,
            open: BTreeMap::new(),
            unread: Unread::default(),
            edited: None,
            early: None,
            said: BTreeMap::new(),
            programs: BTreeMap::new(),
            views,
            groups: BTreeMap::new(),
            wholes: Views::new(PACKAGES),
            asks: VecDeque::new(),
            first: VecDeque::new(),
            later: BTreeSet::new(),
            faulty: BTreeSet::new(),
            due: Instant::now(),
            lowerer,
            unlowered: VecDeque::new(),
            settled: Instant::now(),
            typed: None,
            resting: Vec::new(),
        }
    }

    /// The changes it has not taken yet, for who sends them to count.
    pub fn unread(&self) -> Unread {
        self.unread.clone()
    }

    /// Does what `tasks` say, until the server stops.
    pub fn run(mut self, tasks: &Receiver<Task>) {
        loop {
            let is_checked = self.first.is_empty() && self.later.is_empty();
            let can_lower = self.can_lower();
            let is_idle = is_checked && !can_lower;
            if is_idle && !self.lowerer.is_busy() && self.asks.is_empty() {
                self.resting.drain(..).for_each(|x| _ = x.send(()));
            }
            let until = match is_checked {
                true => self.settled,
                false => self.due,
            };
            let wait = until.checked_duration_since(Instant::now());
            let task = match (self.asks.is_empty(), wait) {
                (true, _) if is_idle => tasks.recv().map_err(|_| RecvTimeoutError::Disconnected),
                (true, Some(wait)) => tasks.recv_timeout(wait),
                _ => tasks.try_recv().map_err(|x| match x {
                    TryRecvError::Empty => RecvTimeoutError::Timeout,
                    TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                }),
            };
            match task {
                Ok(Task::End) => return,
                Ok(task) => self.take(task),
                Err(RecvTimeoutError::Timeout) => self.step(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn take(&mut self, task: Task) {
        self.unread.taken(&task);
        if task.changes() {
            self.early = None;
        }
        match &task {
            Task::Ask(_)
            | Task::Closed(_)
            | Task::Lowered(_)
            | Task::Reached(_)
            | Task::Rest(_) => {}
            // A text changes only the programs with its file.
            Task::Open(x) | Task::Edit(x)
                if !Kind::of(&x.path).is_manifest() && self.has_grouped(&x.path) =>
            {
                self.wholes.forget(&x.path);
            }
            _ => {
                self.groups.clear();
                self.wholes.clear();
            }
        }
        match task {
            Task::Ask(ask) => self.asks.push_back(ask),
            Task::Open(document) => self.edit(document),
            Task::Edit(document) => {
                self.due = Instant::now() + DELAY;
                self.settled = Instant::now() + SETTLED;
                if Kind::of(&document.path).is_source() {
                    self.typed = Some(document.path.clone());
                    self.edited = Some(document.path.clone());
                }
                self.edit(document);
            }
            Task::Close(document) => {
                self.open.remove(&document.path);
                self.first.retain(|x| *x != document.path);
                self.said.remove(&document.path);
                self.unlowered.retain(|x| *x != document.path);
                let errors = self.lowerer.errors(&document.path);
                self.lowerer.forget(&document.path);
                self.moved(&document.path);
                let inputs = errors.into_keys().filter(|x| *x != document.path);
                inputs.for_each(|x| self.stale(x));
                // An open document's errors are always published.
                self.faulty.insert(document.path.clone());
                self.later.insert(document.path.clone());
            }
            Task::Lowered(of) => self.lowered(of),
            Task::Reached(manifest) => {
                self.lowerer.reached();
                self.stale(manifest);
            }
            Task::Rest(answer) => self.resting.push(answer),
            Task::End => {}
            Task::Closed(files) => {
                let open = &self.open;
                self.later
                    .extend(files.into_iter().filter(|x| !open.contains_key(x)));
            }
            Task::Disk(changes) => {
                self.lowerer.reaches.clear();
                let open = self.open.keys();
                let manifests = open.filter(|x| Kind::of(x).is_manifest());
                let manifests: Vec<PathBuf> = manifests.cloned().collect();
                manifests.into_iter().for_each(|x| self.stale(x));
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

    /// Whether the file at `path` is in every list of groups that it belongs in.
    fn has_grouped(&self, path: &Path) -> bool {
        self.groups.iter().all(|(root, groups)| {
            let has = |x: &Group| x.files.iter().any(|x| x == path);
            !covers(root, path) || groups.iter().any(has)
        })
    }

    fn edit(&mut self, document: Arc<Document>) {
        let path = document.path.clone();
        self.later.remove(&path);
        self.faulty.remove(&path);
        self.open.insert(path.clone(), document);
        self.moved(&path);
        self.first.retain(|x| *x != path);
        match Kind::of(&path).is_source() {
            true => self.first.push_front(path),
            // What the programs say there comes with it.
            false => self.first.push_back(path),
        }
    }

    /// Drops the programs that the text of the open file at `path`, which
    /// changed, is of.
    fn moved(&mut self, path: &Path) {
        let kind = Kind::of(path);
        if kind.is_manifest() {
            self.settings.edited = inputs::edited(self.open.values());
            self.forget(|_| true);
            return;
        }
        // A catalog that no program has may be one that a file has now.
        let is_known = kind.is_source() || self.programs.values().any(|x| x.reaches(path));
        self.forget(|x| !is_known || x.reaches(path));
    }

    /// Drops the programs that `is_old` says yes to, and those that no check
    /// has gone through, and has their files published again.
    fn forget(&mut self, is_old: impl Fn(&Checked) -> bool) {
        let is_old = |x: &Checked| !matches!(x, Checked::Whole(_)) || is_old(x);
        let old = self.programs.iter().filter(|x| is_old(x.1));
        let old: Vec<PathBuf> = old.map(|x| x.0.clone()).collect();
        for entry in old {
            let old = self.programs.remove(&entry);
            let inputs = old.as_ref().map_or(Vec::new(), Checked::inputs);
            match old {
                Some(Checked::Whole(files)) => files.into_keys().for_each(|x| self.stale(x)),
                _ => self.stale(entry),
            }
            inputs.into_iter().for_each(|x| self.stale(x));
        }
    }

    /// Has the file at `path` published again.
    fn stale(&mut self, path: PathBuf) {
        if self.open.contains_key(&path) {
            if !self.first.contains(&path) {
                self.first.push_back(path);
            }
        } else if let Some(folder) = &self.folder {
            let is_input = !Kind::of(&path).is_source();
            if covers(folder, &path) || is_input && path.starts_with(folder) {
                self.later.insert(path);
            }
        }
    }

    /// Answers the next request, or publishes the next file, or checks a
    /// program that one needs.
    fn step(&mut self) {
        if let Some(ask) = self.asks.front() {
            let (path, reads) = (ask.path.clone(), ask.reads.clone());
            if reads == Reads::Own {
                if self.edited.as_ref() == Some(&path) {
                    self.hurry();
                }
                let early = self.early.as_ref().filter(|x| x.path == path);
                let own = early.and_then(|x| Some((x.view.clone(), x.view.file(&path)?)));
                if let Some((view, file)) = own {
                    let files = vec![file];
                    self.answer(vec![Part { view, files }]);
                    return;
                }
            }
            let is_folder = path.is_dir();
            let mut own = None;
            if !is_folder {
                let Some(entry) = self.program_of(&path) else {
                    return;
                };
                let view = self.view(&entry);
                own = view.and_then(|view| {
                    let files = vec![view.file(&path)?];
                    Some(Part { view, files })
                });
                if own.is_none() && self.unread.are_there() {
                    return;
                }
            }
            let parts = match (own, reads) {
                (Some(own), Reads::Project(name)) => {
                    let root = files::root_of(&path, self.folder.as_deref());
                    self.project(&root, Some(&own.view), &name)
                }
                (None, Reads::Project(name)) if is_folder => self.project(&path, None, &name),
                (own, _) => Some(own.into_iter().collect()),
            };
            // It is asked again when a check was stopped.
            if let Some(parts) = parts {
                self.answer(parts);
            }
            return;
        }
        if self.edited.is_some() {
            self.hurry();
            return;
        }
        if self.can_lower() && Instant::now() >= self.settled {
            self.lower();
            return;
        }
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
                if found.shown.is_empty() && !was_faulty {
                    return;
                }
                if !found.shown.is_empty() {
                    self.faulty.insert(path.clone());
                }
                uri::of(&path)
            }
        };
        if !Kind::of(&path).is_source() {
            self.lowerer.fix(&path, found.fixes);
            if document.is_some_and(|x| manifests::has_lists(&x, &self.settings))
                && path
                    .parent()
                    .is_some_and(|x| self.lowerer.reaches.known(x).is_none())
                && !self.unlowered.contains(&path)
            {
                self.unlowered.push_back(path.clone());
            }
            self.publish(uri, &path, &found.shown);
            return;
        }
        let mut fixes = self.lowerer.own(&path).fixes;
        fixes.extend(found.fixes);
        self.lowerer.fix(&path, fixes);
        let found = found.shown;
        let entry = self.said.get(&path).map(|x| &x.entry);
        let checked = entry.and_then(|x| self.programs.get(x));
        if document.is_some() && matches!(checked, Some(Checked::Whole(_))) {
            self.unlowered.retain(|x| *x != path);
            // What was edited comes before what was not.
            match self.typed.as_ref() == Some(&path) {
                true => self.unlowered.push_front(path.clone()),
                false => self.unlowered.push_back(path.clone()),
            }
        }
        let early = self.early.take_if(|x| x.path == path);
        if early.is_none_or(|x| x.found != found) {
            self.publish(uri, &path, &found);
        }
    }

    /// Whether an open file is to be lowered next. What is published comes
    /// first, and one is lowered at a time.
    fn can_lower(&self) -> bool {
        self.first.is_empty() && !self.unlowered.is_empty() && !self.lowerer.is_busy()
    }

    /// Has the next of the open files lowered.
    fn lower(&mut self) {
        let Some(path) = self.unlowered.pop_front() else {
            return;
        };
        if Kind::of(&path).is_manifest() {
            self.lowerer.start(Job::Reach(path));
            return;
        }
        let stop = self.unread.at_next();
        let entry = self.said.get(&path).map(|x| x.entry.clone());
        let Some(view) = entry.and_then(|x| self.view(&x)) else {
            // Its program was not kept, and the check of it was stopped.
            self.first.push_back(path);
            return;
        };
        if let Some(file) = view.file(&path) {
            self.lowerer.start(Job::File(Box::new(File {
                path,
                settings: self.settings.clone(),
                view,
                file,
                stop,
            })));
        }
    }

    /// Takes what a lowering found.
    fn lowered(&mut self, of: Lowered) {
        let path = of.path.clone();
        let uri = self.open.get(&path).map(|x| x.uri.clone());
        let had = self.lowerer.errors(&path);
        match self.lowerer.take(of, uri.is_some()) {
            Taken::Stopped => {
                let is_said = self.said.contains_key(&path);
                if is_said && !self.first.contains(&path) && !self.unlowered.contains(&path) {
                    self.unlowered.push_back(path);
                }
                return;
            }
            Taken::Moved => {
                let method = "workspace/semanticTokens/refresh";
                _ = self.out.send(rpc::request("nomi-3", method, Value::Null));
            }
            Taken::Same => {}
        }
        let has = self.lowerer.errors(&path);
        let moved = had.keys().chain(has.keys());
        // The first lowering of a file that finds nothing changes nothing.
        let of = |all: &Errors, x: &Path| all.get(x).cloned().unwrap_or_default();
        let moved: BTreeSet<_> = moved.filter(|x| of(&had, x) != of(&has, x)).collect();
        for of in moved {
            if *of != path {
                self.stale(of.clone());
                continue;
            }
            self.lowerer.fix(&path, self.lowerer.own(&path).fixes);
            if let (Some(uri), Some(said)) = (&uri, self.said.get(&path)) {
                self.publish(uri.clone(), &path, &said.found);
            }
        }
    }

    /// Answers the request that is first.
    fn answer(&mut self, parts: Vec<Part>) {
        if let Some(ask) = self.asks.pop_front() {
            // A request that waits no more reads nothing.
            _ = ask.answer.send(parts);
        }
    }

    /// Checks the edited file alone and publishes what that finds.
    fn hurry(&mut self) {
        let early = self.edited.take().and_then(|x| self.early(x));
        if let Some(early) = early {
            let uri = self.open[&early.path].uri.clone();
            self.publish(uri, &early.path, &early.found);
            self.early = Some(early);
        }
    }

    /// Publishes `found`, what a check says of the file at `path`, with what
    /// its last lowering says.
    fn publish(&self, uri: String, path: &Path, found: &[Value]) {
        let found = [found, &self.lowerer.own(path).shown].concat();
        let params = json!({"uri": uri, "diagnostics": found});
        let message = rpc::notification("textDocument/publishDiagnostics", params);
        // Nothing reads it once the server has stopped.
        _ = self.out.send(message);
    }

    /// What is wrong with the edited file at `path`, by a check of its own
    /// bodies in the program that it was in before the edit. None when there
    /// is nothing to win or the file is in no such program any more.
    fn early(&self, path: PathBuf) -> Option<Early> {
        let said = self.said.get(&path)?;
        let before = self.views.get(&said.entry)?;
        if self.programs.contains_key(&said.entry) || before.paths.len() == 1 {
            return None;
        }
        let entries = std::slice::from_ref(&said.entry);
        let view = caught(|| self.read(entries, Some(&path), Some(&before)));
        let view = Arc::new(view.ok()?.ok()?);
        let file = view.file(&path)?;
        let found = self.shown(&view, Some(&said.found)).of(file, None);
        Some(Early { path, view, found })
    }

    /// Writes what is wrong in `view`. `said` is given for one that has not
    /// every body.
    fn shown<'v>(&self, view: &'v View, said: Option<&'v [Value]>) -> Shown<'v> {
        Shown {
            view,
            takes_related: self.takes_related,
            said,
        }
    }

    /// What is wrong with the file at `path`, or None when a program was
    /// checked first.
    fn found(&mut self, path: &Path, document: Option<&Document>) -> Option<Findings> {
        match Kind::of(path).is_source() {
            true => self.found_in_source(path, document),
            false => self.found_in_input(path, document),
        }
    }

    /// What is wrong with the manifest or the catalog at `path`.
    fn found_in_input(&mut self, path: &Path, document: Option<&Document>) -> Option<Findings> {
        let mut out = Findings::default();
        let Ok(text) = self.text(path) else {
            return Some(out);
        };
        if !Kind::of(path).is_manifest() {
            let placed = Placed::of(path, &self.settings);
            let placed = placed.filter(|x| self.text(&x.source).is_ok());
            if let Some(placed) = placed {
                self.program_of(&placed.source)?;
            }
        }
        // One thing is said once: as a program that is open has it, or as the
        // manifest's own error, or else as a closed file's program does.
        let is_open = |x: &(&PathBuf, &Checked)| self.open.contains_key(x.0);
        let (open, closed): (Vec<_>, Vec<_>) = self.programs.iter().partition(is_open);
        let say = |out: &mut Findings, all: Vec<(&PathBuf, &Checked)>| {
            for (_, checked) in all {
                match checked {
                    Checked::Whole(files) => {
                        let found = files.get(path).into_iter().flatten();
                        out.shown.extend(found.cloned());
                    }
                    Checked::Unread(_, Some(x)) if Path::new(&x.path) == path => {
                        out.add(diagnostics::of_unread(&text, x, self.takes_related));
                    }
                    _ => {}
                }
            }
        };
        say(&mut out, open);
        out.add(self.lowerer.in_manifest(path));
        if let Some(document) = document.filter(|x| Kind::of(&x.path).is_manifest()) {
            out.shown
                .extend(manifests::problem(document, &self.settings));
            let reach = path
                .parent()
                .and_then(|x| self.lowerer.reaches.known(x))
                .flatten();
            if let Some(reach) = reach.filter(|_| Kind::of(path) == Kind::Package) {
                out.add(manifests::unused(document, &reach, &self.settings));
            }
        }
        say(&mut out, closed);
        out.sort();
        Some(out)
    }

    fn found_in_source(&mut self, path: &Path, document: Option<&Document>) -> Option<Findings> {
        if let Some(document) = document {
            if let Some(module) = module_of(path) {
                let is_own = self.library.text(&module) == Some(&document.text);
                return Some(Findings::of(match is_own {
                    true => Vec::new(),
                    false => vec![diagnostics::std_differs()],
                }));
            }
        } else if !path.is_file() {
            return Some(Findings::default());
        }
        let entry = self.program_of(path)?;
        let parsed = |x: &Document| diagnostics::of_parser(&x.text, &x.parsed().errors);
        Some(Findings::of(match (self.programs.get(&entry), document) {
            (Some(Checked::Panicked(why)), _) => vec![diagnostics::of_panic(why)],
            (Some(Checked::Unread(why, at)), Some(x)) => {
                let mut found = Findings::of(parsed(x));
                let (at, takes_related) = (at.as_deref(), self.takes_related);
                found.add(diagnostics::of_project(&x.text, why, at, takes_related));
                return Some(found);
            }
            (Some(Checked::Whole(files)), _) => {
                let found = files.get(path).cloned().unwrap_or_default();
                if document.is_some() {
                    // It is kept for the next edit.
                    self.views.get(&entry);
                    let said = Said {
                        entry,
                        found: found.clone(),
                    };
                    self.said.insert(path.to_path_buf(), said);
                }
                found
            }
            // A project that does not load is said of what is open.
            (Some(Checked::Unread(..)) | None, _) => Vec::new(),
        }))
    }

    /// The entry of the program that the file at `path` is checked in, or None
    /// when one was checked first or its check was stopped.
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
            let is_new = !self.programs.contains_key(&entry);
            let checked = self.checked(&entry)?;
            if is_new {
                // A file it reaches was in another program until now.
                let files = match checked {
                    Checked::Whole(files) => files.keys().cloned().collect(),
                    other => other.inputs(),
                };
                files.into_iter().for_each(|x| self.stale(x));
                return None;
            }
            if checked.reaches(path) {
                return Some(entry);
            }
        }
        if path.extension().is_some_and(|x| x == "nomi") && !self.programs.contains_key(path) {
            let inputs = self.checked(path)?.inputs();
            inputs.into_iter().for_each(|x| self.stale(x));
            return None;
        }
        Some(path.to_path_buf())
    }

    /// The check of the program that starts in `entry`, or None when it was
    /// stopped.
    fn checked(&mut self, entry: &Path) -> Option<&Checked> {
        if !self.programs.contains_key(entry) {
            let checked = caught(|| self.check(entry));
            let checked = checked.unwrap_or_else(|x| Some(Checked::Panicked(x)))?;
            self.programs.insert(entry.to_path_buf(), checked);
        }
        self.programs.get(entry)
    }

    fn text(&self, path: &Path) -> std::io::Result<String> {
        match self.open.get(path) {
            Some(document) => Ok(document.text.clone()),
            None => fs::read_to_string(path),
        }
    }

    /// The program that starts in all of `entries`, which have one root, with
    /// the bodies of the file at `only` alone when there is one. The files that
    /// `kept` has too are not parsed again.
    fn read(
        &self,
        entries: &[PathBuf],
        only: Option<&Path>,
        kept: Option<&View>,
    ) -> Result<View, Unchecked> {
        let reading = Reading {
            settings: self.settings.clone(),
            bound: self.folder.as_deref(),
            text: &|path| match self.unread.are_there() {
                // The first file that is not read ends the reading.
                true => Err(ErrorKind::Interrupted.into()),
                false => self.text(path),
            },
            takes_broken: true,
            kept: kept.map(|x| &x.sources),
        };
        View::check(&self.library, entries, &reading, only, &self.unread.stop())
    }

    /// The programs that have every file below `root` which may write `name`,
    /// or None when a check was stopped. `own` is that of a file with this
    /// root, and is the one for its package when it reaches all of its files.
    fn project(&mut self, root: &Path, own: Option<&Arc<View>>, name: &str) -> Option<Vec<Part>> {
        let groups = match self.groups.get(root) {
            Some(groups) => groups.clone(),
            None => {
                let groups = Arc::new(self.grouped(root));
                self.groups.insert(root.to_path_buf(), groups.clone());
                groups
            }
        };
        // The ones that are kept come first, before others take their place.
        let mut order: Vec<(usize, &Group)> = groups.iter().enumerate().collect();
        order.sort_by_key(|x| !self.wholes.has(&x.1.root));
        let mut out = Vec::new();
        for (n, group) in order {
            let has = |x: &PathBuf| self.text(x).is_ok_and(|x| has_name(&x, name));
            let own = own.filter(|_| group.root == root);
            if own.is_none() && !group.files.iter().any(has) {
                continue;
            }
            let reaches_all = |x: &&Arc<View>| group.files.iter().all(|y| x.file(y).is_some());
            let view = if let Some(own) = own.filter(reaches_all) {
                Some(own.clone())
            } else if let Some(view) = self.wholes.get(&group.root) {
                Some(view)
            } else {
                // A package that does not load uses nothing of another.
                let read = caught(|| self.read(&group.files, None, own.map(|x| &**x)));
                let read = match read {
                    Ok(Err(Unchecked::Stopped)) => return None,
                    read => read.ok().and_then(Result::ok).map(Arc::new),
                };
                if let Some(view) = &read {
                    self.wholes.put(&group.root, view.clone());
                }
                read
            };
            if let Some(view) = view {
                let files = group.files.iter().filter_map(|x| view.file(x)).collect();
                out.push((n, Part { view, files }));
            }
        }
        out.sort_by_key(|x| x.0);
        Some(out.into_iter().map(|x| x.1).collect())
    }

    /// The files below `root`, by the root of each.
    fn grouped(&self, root: &Path) -> Vec<Group> {
        let mut files: BTreeSet<PathBuf> = index::files(root).into_iter().collect();
        files.extend(self.open.keys().filter(|x| covers(root, x)).cloned());
        let mut groups: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for file in files {
            let root = files::root_of(&file, self.folder.as_deref());
            groups.entry(root).or_default().push(file);
        }
        let groups = groups.into_iter();
        groups.map(|(root, files)| Group { root, files }).collect()
    }

    /// None when it was stopped.
    fn check(&self, entry: &Path) -> Option<Checked> {
        // Another program of the package has most of the files too.
        let before = self.views.get(entry).or_else(|| self.views.last());
        let view = match self.read(&[entry.to_path_buf()], None, before.as_deref()) {
            Ok(view) => Arc::new(view),
            Err(Unchecked::Unread(why, x)) => return Some(Checked::Unread(why, x)),
            Err(Unchecked::Stopped) => return None,
        };
        let shown = self.shown(&view, None);
        let mut found = BTreeMap::new();
        for (&file, path) in &view.paths {
            found.insert(path.clone(), shown.of(file, None));
            let root = root_of(&view.sources, file, path);
            let of_file = catalogs(&view.sources, file, path);
            let mut beside: BTreeSet<String> = of_file
                .map(|(locale, _)| view.sources.catalog_path(file, locale))
                .collect();
            // Those that nothing reads are of none of the files.
            let all = view.program.diagnostics.iter().filter(|x| x.file == file);
            beside.extend(all.filter_map(|x| x.catalog.as_deref().map(String::from)));
            for catalog in beside {
                let said = shown.of(file, Some(&catalog));
                found.insert(root.join(&catalog), said);
            }
        }
        self.views.put(entry, view);
        Some(Checked::Whole(found))
    }

    /// The program that starts in `entry`, whose check nothing changed since.
    fn view(&mut self, entry: &Path) -> Option<Arc<View>> {
        if !matches!(self.programs.get(entry)?, Checked::Whole(_)) {
            return None;
        }
        self.views.get(entry).or_else(|| {
            // Others were asked for since, and it is not kept.
            self.programs.remove(entry);
            self.checked(entry)?;
            self.views.get(entry)
        })
    }
}

/// Whether `text` has `name` as a whole word.
fn has_name(text: &str, name: &str) -> bool {
    let in_word = |x: Option<char>| x.is_some_and(|x| x.is_alphanumeric() || x == '_');
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        !in_word(before) && !in_word(after)
    })
}

/// The catalogs of `file`, which is at `path`, each with its locale.
pub fn catalogs<'s>(
    sources: &'s Sources,
    file: FileId,
    path: &Path,
) -> impl Iterator<Item = (&'s str, PathBuf)> {
    let package = sources.package(file);
    let locales = package.map(|x| &x.locales);
    let listed = locales.into_iter().flat_map(|x| &x.listed);
    let listed = listed.filter(move |x| sources.catalog_text(file, &x.tag).is_some());
    let root = root_of(sources, file, path);
    listed.map(move |x| (&*x.tag, root.join(sources.catalog_path(file, &x.tag))))
}

/// The directory of the package of `file`, which is at `path`.
pub fn root_of(sources: &Sources, file: FileId, path: &Path) -> PathBuf {
    let module = sources[file].module.strip_prefix(&*sources[file].package);
    let module = module.unwrap_or(&sources[file].module);
    let depth = module.trim_start_matches('/').split('/').count();
    path.ancestors().nth(depth).unwrap_or(path).to_path_buf()
}
