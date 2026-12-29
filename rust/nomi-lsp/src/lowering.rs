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

use std::collections::HashMap;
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
use crate::diagnostics;
use crate::reading::At;
use crate::recover::caught;
use crate::view::View;

/// An open file to lower.
pub struct Job {
    pub path: PathBuf,
    /// The program that it is checked in.
    pub view: Arc<View>,
    pub file: FileId,
    pub stop: Stop,
}

/// What came of a [`Job`].
pub struct Lowered {
    pub path: PathBuf,
    /// Nothing when it was stopped.
    found: Option<Found>,
}

#[derive(Default)]
struct Found {
    errors: Vec<Value>,
    said: Said,
}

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
pub struct Lowerings(Mutex<HashMap<PathBuf, Said>>);

impl Lowerings {
    fn held(&self) -> MutexGuard<'_, HashMap<PathBuf, Said>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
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
    /// Whether the editor can be told to ask for the colors again.
    refreshes: bool,
    is_busy: bool,
    /// The errors that the last lowering of each open file found.
    errors: HashMap<PathBuf, Vec<Value>>,
}

impl Lowerer {
    pub fn new(jobs: Sender<Job>, lowerings: Arc<Lowerings>, refreshes: bool) -> Lowerer {
        Lowerer {
            jobs,
            lowerings,
            refreshes,
            is_busy: false,
            errors: HashMap::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.is_busy
    }

    pub fn start(&mut self, job: Job) {
        self.is_busy = self.jobs.send(job).is_ok();
    }

    pub fn errors(&self, path: &Path) -> &[Value] {
        self.errors.get(path).map_or(&[], |x| x)
    }

    /// Drops what is known of a file that is closed.
    pub fn forget(&mut self, path: &Path) {
        self.errors.remove(path);
        self.lowerings.held().remove(path);
    }

    /// Takes what came of the job that ran. Nothing of a file that is not open
    /// is kept.
    pub fn take(&mut self, of: Lowered, is_open: bool) -> Taken {
        self.is_busy = false;
        let Some(Found { errors, said }) = of.found.filter(|_| is_open) else {
            return Taken::Stopped;
        };
        self.errors.insert(of.path.clone(), errors);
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
pub fn run(settings: &Settings, jobs: &Receiver<Job>, ends: &Sender<Task>) {
    for job in jobs {
        let found = caught(|| lowered(&job, settings));
        let found = found.unwrap_or_else(|why| Found {
            errors: vec![diagnostics::of_panic(&why)],
            said: Said::default(),
        });
        let is_stopped = (job.stop)();
        let end = Lowered {
            path: job.path,
            found: (!is_stopped).then_some(found),
        };
        if ends.send(Task::Lowered(end)).is_err() {
            return;
        }
    }
}

/// A program that cannot be lowered for what is wrong with it says nothing.
fn lowered(job: &Job, settings: &Settings) -> Found {
    let view = &job.view;
    let loaded = view.starting_in(job.file, job.stop.clone());
    let found = caught(|| effects::lowered(&loaded, view.program.clone(), settings.clone()));
    let found = match found {
        Ok(Some(found)) => found,
        Ok(None) => return Found::default(),
        Err(why) => {
            return Found {
                errors: vec![diagnostics::of_compiler_panic(&why)],
                said: Said::default(),
            }
        }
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
    let errors = diagnostics::of_lowering(view, job.file, &found.reports);
    Found { errors, said }
}
