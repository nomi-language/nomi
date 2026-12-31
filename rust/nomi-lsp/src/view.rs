//! A checked program, which is what a request reads.
//!
//! A [`View`] never changes. The checker makes one of each program that it
//! checks, and a request that holds one goes on with it whatever is edited.
//! [`Views`] keeps the last ones, as many as its owner says.
//!
//! A program of a few small files takes 5.4 MB, which is its own table of what
//! std declares, and 3 ms to check when nothing else runs. The one of a package that is large
//! takes more for its own files.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use nomi_check::arena::{FileId, ImplId};
use nomi_check::program::{Means, Program};
use nomi_check::render::Report;
use nomi_check::source::{Sources, Stop};
use nomi_compile::entries::shown_in;
use nomi_compile::load::{self, Loaded, Reading, Unread};
use nomi_project::Manifest;
use nomi_query::Place;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::library::{module_of, Library};
use crate::position::{Lines, Range};
use crate::uri;

pub struct View {
    pub sources: Sources,
    pub program: Program,
    /// Where each file that is not std's was read from.
    pub paths: BTreeMap<FileId, PathBuf>,
    /// What else a lowering reads of what was loaded ([`Loaded`]).
    root: PathBuf,
    manifest: Option<Arc<Manifest>>,
    follows: BTreeMap<FileId, Vec<PathBuf>>,
    files: HashMap<PathBuf, FileId>,
    library: Arc<Library>,
}

/// Why there is no [`View`] of a program.
pub enum Unchecked {
    /// The project is not one that loads, and the error in the manifest that
    /// says why. A file that is not read has none.
    Unread(String, Option<Box<Report>>),
    /// Nothing wants it any more.
    Stopped,
}

impl View {
    /// Checks the program that starts in `entries`, with the bodies of the
    /// file at `only` alone when there is one. A file with syntax errors is
    /// checked for what the parser reads of it.
    pub fn check(
        library: &Arc<Library>,
        entries: &[PathBuf],
        reading: &Reading,
        only: Option<&Path>,
        stop: &Stop,
    ) -> Result<View, Unchecked> {
        let loaded = load::starting_in(&library.sources, entries, reading);
        if stop() {
            return Err(Unchecked::Stopped);
        }
        let loaded = loaded.map_err(|x| match x {
            Unread::Project(why, report) => Unchecked::Unread(why, Some(report)),
            other => Unchecked::Unread(other.lines(), None),
        })?;
        View::of(library, loaded, only, stop).ok_or(Unchecked::Stopped)
    }

    /// Checks the file at `path` with the others of its package, whose project
    /// does not load. None when a file of it is not read either.
    pub fn alone(library: &Arc<Library>, path: &Path, reading: &Reading) -> Option<View> {
        let loaded = load::alone(&library.sources, path, reading).ok()?;
        let never: Stop = Arc::new(|| false);
        View::of(library, loaded, Some(path), &never)
    }

    /// The program `loaded`, checked, or None when `stop` ends that.
    fn of(
        library: &Arc<Library>,
        mut loaded: Loaded,
        only: Option<&Path>,
        stop: &Stop,
    ) -> Option<View> {
        loaded.sources.stop = Some(stop.clone());
        // Std's bodies are not checked: they are this binary's own. A lowering
        // of the whole program asks for those it reaches.
        let (sources, paths) = (&loaded.sources, &loaded.paths);
        let program = match only {
            Some(only) => {
                let is_it = |file| paths.get(&file).is_some_and(|x| x == only);
                nomi_check::check_bodies_of(sources, is_it)
            }
            None => nomi_check::check_to_lower(sources, |_| paths.keys().copied().collect()),
        };
        if stop() {
            return None;
        }
        loaded.sources.stop = None;
        Some(View {
            files: loaded.paths.iter().map(|x| (x.1.clone(), *x.0)).collect(),
            sources: loaded.sources,
            program,
            paths: loaded.paths,
            root: loaded.root,
            manifest: loaded.manifest,
            follows: loaded.follows,
            library: library.clone(),
        })
    }

    /// The program that starts in `entry`, one of the files of this one, to be
    /// lowered until `stop`.
    pub fn starting_in(&self, entry: FileId, stop: Stop) -> Loaded {
        let mut sources = self.sources.clone();
        sources.entry = Some(entry);
        sources.stop = Some(stop);
        Loaded {
            sources,
            paths: self.paths.clone(),
            root: self.root.clone(),
            manifest: self.manifest.clone(),
            follows: self.follows.clone(),
            basis: Arc::default(),
        }
    }

    /// Std alone, with its bodies, for a request in one of its files.
    pub fn of_std(library: &Arc<Library>) -> View {
        let sources = library.sources.clone();
        View {
            program: nomi_check::check(&sources),
            sources,
            paths: BTreeMap::new(),
            root: PathBuf::new(),
            manifest: None,
            follows: BTreeMap::new(),
            files: HashMap::new(),
            library: library.clone(),
        }
    }

    /// The file that was read from `path`.
    pub fn file(&self, path: &Path) -> Option<FileId> {
        self.files.get(path).copied().or_else(|| {
            let module = module_of(path)?;
            self.sources.find(&format!("std/{module}"))
        })
    }

    /// What of `file` is not as the manifest of its package says, and where.
    /// Nothing is said of a `fn main` that the parser passed over a part of.
    pub fn misplaced(&self, file: FileId) -> Option<(Pos, String)> {
        let manifest = self.manifest.as_ref()?;
        let is_own = *self.sources[file].package == *self.sources[self.sources.entry?].package;
        let found = is_own.then(|| shown_in(manifest, &self.sources, file))?;
        found.filter(|x| !self.sources[file].is_damaged(x.0))
    }

    pub fn text(&self, file: FileId) -> &str {
        &self.sources[file].text
    }

    /// Where an editor opens `file`.
    pub fn path(&self, file: FileId) -> Option<PathBuf> {
        match self.paths.get(&file) {
            Some(path) => Some(path.clone()),
            None => {
                let module = self.sources[file].module.strip_prefix("std/")?;
                self.library.file(module)
            }
        }
    }

    pub fn uri(&self, file: FileId) -> Option<String> {
        self.path(file).map(|x| uri::of(&x))
    }

    /// The name that starts at `place`. None for the `it` of a lambda that
    /// names no parameter, which is at the lambda's brace.
    pub fn name(&self, place: Place) -> Option<&str> {
        let name = nomi_query::name_at(&self.sources[place.0], place.1);
        name.filter(|x| x.0 == place.1).map(|x| x.1)
    }

    /// Whether what is before the name at `place` says whose it is.
    pub fn is_qualified(&self, (file, pos): Place) -> bool {
        let line = self.text(file).split('\n').nth(pos.line as usize - 1);
        let before = line.and_then(|x| x.get(..pos.col as usize - 1));
        // `1..count` is a range.
        before.is_some_and(|x| x.ends_with("::") || x.ends_with('.') && !x.ends_with(".."))
    }

    pub fn text_of(&self, at: Spot) -> Option<&str> {
        let (file, pos) = at.place;
        let line = self.text(file).split('\n').nth(pos.line as usize - 1)?;
        let start = pos.col as usize - 1;
        line.get(start..start + at.len)
    }

    /// Where the text writes the impl `of`.
    pub fn of_impl(&self, of: ImplId) -> Spot {
        let place = nomi_query::written_at(&self.program, &self.sources, of);
        let block = &self.program.impls[of];
        match block.interface.or(block.receiver) {
            Some(x) => self.spot(place, Means::Decl(x)),
            None => Spot { place, len: 1 },
        }
    }

    /// The text that an editor selects for the name of `of` at `place`: all
    /// of it, or one character where there is none.
    pub fn spot(&self, place: Place, of: Means) -> Spot {
        let (start, len) = nomi_query::written(&self.program, &self.sources, place, of);
        Spot {
            place: (place.0, start),
            len,
        }
    }
}

/// A part of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub place: Place,
    /// In bytes.
    pub len: usize,
}

impl Spot {
    /// Where a file starts, which is what a module's name leads to.
    pub fn top(file: FileId) -> Spot {
        let place = (file, Pos::new(1, 1));
        Spot { place, len: 0 }
    }
}

/// Writes the places of one answer as the protocol does.
pub struct Written<'v> {
    view: &'v View,
    files: HashMap<FileId, (Option<String>, Lines<'v>)>,
}

impl<'v> Written<'v> {
    pub fn new(view: &'v View) -> Written<'v> {
        let files = HashMap::new();
        Written { view, files }
    }

    fn of(&mut self, file: FileId) -> &(Option<String>, Lines<'v>) {
        let view = self.view;
        let new = || (view.uri(file), Lines::new(view.text(file)));
        self.files.entry(file).or_insert_with(new)
    }

    pub fn uri(&mut self, file: FileId) -> Option<String> {
        self.of(file).0.clone()
    }

    pub fn lines(&mut self, file: FileId) -> &Lines<'v> {
        &self.of(file).1
    }

    pub fn range(&mut self, at: Spot) -> Range {
        let (file, start) = at.place;
        self.of(file).1.range(start, start.right(at.len))
    }

    /// A `Location`, or None for a file that nothing opens.
    pub fn location(&mut self, at: Spot) -> Option<Value> {
        let range = self.range(at).json();
        Some(json!({"uri": self.uri(at.place.0)?, "range": range}))
    }

    /// The `Location`s of `all`, or null when there are none.
    pub fn locations(&mut self, all: impl IntoIterator<Item = Spot>) -> Value {
        let found: Vec<Value> = all.into_iter().filter_map(|x| self.location(x)).collect();
        match found.is_empty() {
            true => Value::Null,
            false => found.into(),
        }
    }
}

/// The programs that were checked last, by the file each starts in.
pub struct Views {
    held: Mutex<Vec<(PathBuf, Arc<View>)>>,
    most: usize,
}

impl Views {
    /// Keeps the last `most`.
    pub fn new(most: usize) -> Views {
        let held = Mutex::default();
        Views { held, most }
    }

    /// Drops every one with the file at `path`.
    pub fn forget(&self, path: &Path) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|x| !x.1.files.contains_key(path));
    }

    pub fn clear(&self) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.clear();
    }

    /// Puts `view` in the place of the one of the same entry. What was not asked
    /// for yet is the first to go, so a check of many programs in turn drops
    /// none of those in use.
    pub fn put(&self, entry: &Path, view: Arc<View>) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|x| x.0 != entry);
        held.truncate(self.most.saturating_sub(1));
        held.push((entry.to_path_buf(), view));
    }

    pub fn has(&self, entry: &Path) -> bool {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter().any(|x| x.0 == entry)
    }

    pub fn get(&self, entry: &Path) -> Option<Arc<View>> {
        self.find(|x, _| x == entry)
    }

    /// The one that was asked for last.
    pub fn last(&self) -> Option<Arc<View>> {
        self.find(|_, _| true)
    }

    /// The last one with the file at `path`, which may have changed since.
    pub fn with(&self, path: &Path) -> Option<Arc<View>> {
        self.find(|_, x| x.files.contains_key(path))
    }

    fn find(&self, is_it: impl Fn(&Path, &View) -> bool) -> Option<Arc<View>> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let at = held.iter().position(|x| is_it(&x.0, &x.1))?;
        // What is asked for again is kept before what is not.
        held[..=at].rotate_right(1);
        Some(held[0].1.clone())
    }
}
