//! What the lowered program says of a file: the effects at each place
//! ([`Lowerings`]), and the errors that only lowering finds.
//!
//! Each open file is lowered as the program that starts in it
//! (`nomi_compile::effects::lowered`), from the check of the program that it
//! is in, so no file is checked again for it. The [`checker`](crate::checker)
//! says when, and [`run`] does it on a thread of its own, one file at a time.
//!
//! A hover and the colors of a file read what is there and wait for nothing.
//! What a lowering said of a file counts while the file has the text that it
//! read, so between an edit and the next lowering they say no effects.
//!
//! An error can be in the manifest of the project too, in its lists of effects.
//! It is kept with those of the file, by where it is ([`Lowerer::in_manifest`]),
//! and goes with them. The thread also works out what a project's programs
//! reach ([`Reaches`](crate::manifests::Reaches)), which the lists of an open
//! manifest are held to.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nomi_check::arena::FileId;
use nomi_check::source::{Source, Stop};
use nomi_compile::effects;
use nomi_effects::Mark;
use nomi_project::Settings;
use serde_json::Value;

use crate::checker::Task;
use crate::diagnostics::{self, Carried, Findings};
use crate::inputs::Kind;
use crate::manifests::Reaches;
use crate::reading::At;
use crate::recover::caught;
use crate::view::View;

/// What the thread does next.
pub enum Job {
    File(Box<File>),
    /// Works out what the programs of the project with this manifest reach.
    Reach(PathBuf),
}

/// An open file to lower.
pub struct File {
    pub path: PathBuf,
    pub settings: Settings,
    /// The program that it is checked in.
    pub view: Arc<View>,
    pub file: FileId,
    pub stop: Stop,
}

/// What came of a [`File`].
pub struct Lowered {
    pub path: PathBuf,
    /// Nothing when it was stopped.
    found: Option<Found>,
}

#[derive(Default)]
struct Found {
    findings: Errors,
    said: Said,
}

/// What a lowering finds, by the file that it is shown in.
pub type Errors = BTreeMap<PathBuf, Findings>;

/// What a lowering said of the effects, by the file.
#[derive(Default)]
struct Said(HashMap<PathBuf, (Arc<Source>, Vec<Mark>)>);

impl Said {
    /// Whether an editor that has what this says has what `new` does. While a
    /// text was another, a request got nothing.
    fn is_as(&self, new: &Said) -> bool {
        let is_in = |(path, (source, marks)): (&PathBuf, &(Arc<Source>, Vec<Mark>))| {
            let had = self.0.get(path);
            had.is_some_and(|x| x.0.text == source.text && x.1 == *marks)
        };
        self.0.len() == new.0.len() && new.0.iter().all(is_in)
    }
}

/// What the last lowering of each open file said, for the requests.
#[derive(Default)]
pub struct Lowerings {
    said: Mutex<HashMap<PathBuf, Said>>,
    /// The fixes that are not in what a check holds, by the file that they are
    /// shown in.
    fixes: Mutex<HashMap<PathBuf, Vec<Carried>>>,
}

impl Lowerings {
    fn held(&self) -> MutexGuard<'_, HashMap<PathBuf, Said>> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `fixes` as those of what is shown in the file at `path`.
    pub fn fix(&self, path: &Path, fixes: Vec<Carried>) {
        let mut held = self.fixes.lock().unwrap_or_else(PoisonError::into_inner);
        held.insert(path.to_path_buf(), fixes);
    }

    pub fn fixes(&self, path: &Path) -> Vec<Carried> {
        let held = self.fixes.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(path).cloned().unwrap_or_default()
    }

    /// What is known of the effects in the file of `at`: what its own lowering
    /// said, and then what those of the other open files did.
    pub fn marks(&self, at: &At) -> Vec<Mark> {
        let Some(path) = at.view.path(at.file) else {
            return Vec::new();
        };
        let held = self.held();
        let mut all: Vec<_> = held.iter().collect();
        all.sort_by_key(|x| (*x.0 != path, x.0));
        let text = at.view.text(at.file);
        let its = all.into_iter().filter_map(|x| x.1 .0.get(&path));
        let its = its.filter(|x| *x.0.text == *text);
        its.flat_map(|x| x.1.iter().cloned()).collect()
    }
}

/// How what a lowering said differs from what the one before did.
pub enum Taken {
    /// It ended before it said anything.
    Stopped,
    Same,
    /// The editor is to ask for the colors of names again.
    Moved,
}

/// The checker's side of the thread that lowers.
pub struct Lowerer {
    jobs: Sender<Job>,
    lowerings: Arc<Lowerings>,
    /// What the programs of each project reach, which the thread works out.
    pub reaches: Arc<Reaches>,
    /// Whether the editor can be told to ask for the colors again.
    refreshes: bool,
    is_busy: bool,
    /// The errors that the last lowering of each open file found.
    errors: BTreeMap<PathBuf, Errors>,
}

impl Lowerer {
    pub fn new(
        jobs: Sender<Job>,
        lowerings: Arc<Lowerings>,
        reaches: Arc<Reaches>,
        refreshes: bool,
    ) -> Lowerer {
        Lowerer {
            jobs,
            lowerings,
            reaches,
            refreshes,
            is_busy: false,
            errors: BTreeMap::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.is_busy
    }

    pub fn start(&mut self, job: Job) {
        self.is_busy = self.jobs.send(job).is_ok();
    }

    /// What the lowering of the file at `path` found, in whichever file.
    pub fn errors(&self, path: &Path) -> Errors {
        self.errors.get(path).cloned().unwrap_or_default()
    }

    /// What it found in the file itself.
    pub fn own(&self, path: &Path) -> Findings {
        let of = self.errors.get(path).and_then(|x| x.get(path));
        of.cloned().unwrap_or_default()
    }

    /// What the lowerings of the open files found in the manifest at `path`.
    pub fn in_manifest(&self, path: &Path) -> Findings {
        let mut out = Findings::default();
        let its = self.errors.values().filter_map(|x| x.get(path));
        its.for_each(|x| out.add(x.clone()));
        out
    }

    /// Keeps the fixes of what is shown in the file at `path`.
    pub fn fix(&self, path: &Path, fixes: Vec<Carried>) {
        self.lowerings.fix(path, fixes);
    }

    /// Drops what is known of a file that is closed.
    pub fn forget(&mut self, path: &Path) {
        self.errors.remove(path);
        self.lowerings.held().remove(path);
    }

    /// Takes the end of a [`Job::Reach`].
    pub fn reached(&mut self) {
        self.is_busy = false;
    }

    /// Takes what came of the job that ran. Nothing of a file that is not open
    /// is kept.
    pub fn take(&mut self, of: Lowered, is_open: bool) -> Taken {
        self.is_busy = false;
        let Some(Found { findings, said }) = of.found.filter(|_| is_open) else {
            return Taken::Stopped;
        };
        self.errors.insert(of.path.clone(), findings);
        let mut held = self.lowerings.held();
        let is_same = held.get(&of.path).is_some_and(|x| x.is_as(&said));
        held.insert(of.path, said);
        match self.refreshes && !is_same {
            true => Taken::Moved,
            false => Taken::Same,
        }
    }
}

/// Lowers what `jobs` say, until the server stops.
pub fn run(reaches: &Reaches, jobs: &Receiver<Job>, ends: &Sender<Task>) {
    for job in jobs {
        let end = match job {
            Job::File(file) => {
                let found = caught(|| lowered(&file));
                let failed = |why| Found::failed(&file, diagnostics::of_panic(&why));
                let found = found.unwrap_or_else(failed);
                let is_stopped = (file.stop)();
                Task::Lowered(Lowered {
                    path: file.path,
                    found: (!is_stopped).then_some(found),
                })
            }
            Job::Reach(manifest) => {
                manifest.parent().map(|x| reaches.of(x));
                Task::Reached(manifest)
            }
        };
        if ends.send(end).is_err() {
            return;
        }
    }
}

impl Found {
    fn failed(of: &File, why: Value) -> Found {
        let findings = Findings::of(vec![why]);
        Found {
            findings: BTreeMap::from([(of.path.clone(), findings)]),
            said: Said::default(),
        }
    }
}

/// A program that cannot be lowered for what is wrong with it says nothing.
fn lowered(job: &File) -> Found {
    let (view, settings) = (&job.view, &job.settings);
    let loaded = view.starting_in(job.file, job.stop.clone());
    let found = caught(|| effects::lowered(&loaded, view.program.clone(), settings.clone()));
    let found = match found {
        Ok(Some(found)) => found,
        Ok(None) => return Found::default(),
        Err(why) => return Found::failed(job, diagnostics::of_compiler_panic(&why)),
    };
    let mut said = Said::default();
    for mark in found.marks {
        let path = PathBuf::from(&mark.at.file);
        let Some(file) = view.file(&path) else {
            continue;
        };
        let new = || (view.sources.shared(file), Vec::new());
        said.0.entry(path).or_insert_with(new).1.push(mark);
    }
    let own = diagnostics::of_lowering(view, job.file, &found.reports);
    let mut findings = BTreeMap::from([(job.path.clone(), own)]);
    for x in &found.reports {
        let path = PathBuf::from(&x.path);
        if Kind::of(&path).is_manifest() {
            let text = settings.text(&path).unwrap_or_default();
            let of = findings.entry(path).or_default();
            of.add(diagnostics::in_manifest(&text, x));
        }
    }
    Found { findings, said }
}
