//! The files of the folder that the editor opened.
//!
//! A thread of its own reads each one that is not open and keeps what it
//! declares, for a search of the folder. It hands the files on to the checker,
//! which finds what is wrong with them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{json, Value};

use crate::checker::Task;
use crate::document::{parse, Document};
use crate::library::module_of;
use crate::position::Lines;
use crate::symbols::{declared, Declared};
use crate::uri;

/// What each file on the disk declares.
#[derive(Default)]
pub struct Index {
    held: Mutex<Held>,
    read: Condvar,
}

#[derive(Default)]
struct Held {
    files: BTreeMap<PathBuf, Vec<Declared>>,
    /// Whether the whole folder was read.
    is_whole: bool,
}

/// What the index's thread does next.
pub enum Read {
    /// Reads the whole folder.
    Folder(PathBuf),
    /// Reads the file again, which may be gone.
    File(PathBuf),
}

impl Index {
    // A thread that panicked with the lock had put in what it had.
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads what `work` says, until the server stops.
    pub fn run(&self, work: &Receiver<Read>, checker: &Sender<Task>) {
        for read in work {
            match read {
                Read::Folder(folder) => {
                    let files = files(&folder);
                    for file in &files {
                        self.file(file);
                    }
                    self.held().is_whole = true;
                    self.read.notify_all();
                    // The checker stopping is the server stopping.
                    _ = checker.send(Task::Closed(files));
                }
                Read::File(file) => self.file(&file),
            }
        }
    }

    fn file(&self, path: &Path) {
        let found = fs::read_to_string(path).ok().map(|text| {
            let nodes = parse(&text).nodes;
            declared(&nodes, &Lines::new(&text))
        });
        let files = &mut self.held().files;
        match found {
            Some(found) => _ = files.insert(path.to_path_buf(), found),
            None => _ = files.remove(path),
        }
    }

    /// The declarations whose names have the letters of `query` in its order,
    /// as `workspace/symbol` answers them: those of the `open` documents, and
    /// of the other files of the folder. It waits up to `limit` for the first
    /// read of the folder.
    pub fn search(&self, query: &str, open: &[&Document], limit: Duration) -> Value {
        let held = self.held();
        let waited = self
            .read
            .wait_timeout_while(held, limit, |held| !held.is_whole);
        let held = waited.unwrap_or_else(PoisonError::into_inner).0;
        let query: Vec<char> = query.to_lowercase().chars().collect();
        let mut out: Vec<(Text, String, Value)> = Vec::new();
        let mut add = |uri: &str, found: &[Declared]| {
            for x in found.iter().filter(|x| has(&x.name, &query)) {
                let location = json!({"uri": uri, "range": x.at.json()});
                let symbol = json!({"name": x.name, "kind": x.kind as u8, "location": location});
                out.push((x.name.clone(), uri.to_string(), symbol));
            }
        };
        for document in open {
            let found = declared(&document.parsed().nodes, &document.lines());
            add(&document.uri, &found);
        }
        for (path, found) in &held.files {
            if !open.iter().any(|x| x.path == *path) {
                add(&uri::of(path), found);
            }
        }
        out.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        match out.is_empty() {
            true => Value::Null,
            false => out.into_iter().map(|x| x.2).collect(),
        }
    }
}

type Text = nomi_syntax::ast::Text;

/// Whether `name` has the letters of `query`, in small ones, in its order.
fn has(name: &str, query: &[char]) -> bool {
    let mut rest = query.iter().peekable();
    for c in name.to_lowercase().chars() {
        rest.next_if_eq(&&c);
    }
    rest.next().is_none()
}

/// The files of Nomi below `folder`, but for those of [`is_skipped`]
/// directories and of a standard library.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut work = vec![folder.to_path_buf()];
    while let Some(dir) = work.pop() {
        let entries = fs::read_dir(&dir).into_iter().flatten().flatten();
        for entry in entries {
            let path = entry.path();
            // A link is not followed, so no directory is read twice.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && !is_skipped(&path) => work.push(path),
                Ok(kind) if !kind.is_dir() && is_source(&path) => out.push(path),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Whether [`files`] of `folder` has the file at `path`, if it is there.
pub fn covers(folder: &Path, path: &Path) -> bool {
    let mut dirs = path.ancestors().skip(1);
    let below = dirs.by_ref().take_while(|x| *x != folder);
    let is_inside = path.starts_with(folder);
    is_inside && is_source(path) && !below.into_iter().any(is_skipped)
}

fn is_source(path: &Path) -> bool {
    path.extension().is_some_and(|x| x == "nomi") && module_of(path).is_none()
}

/// Whether the directory at `path` holds no source of the project, by its
/// name.
fn is_skipped(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with(['.', '_']) || name == "testdata" || name == "node_modules"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_in_order() {
        let query = |x: &str| x.to_lowercase().chars().collect::<Vec<_>>();
        assert!(has("double_all", &query("dbA")));
        assert!(has("Double", &query("")));
        assert!(!has("double", &query("bd")));
        assert!(!has("double", &query("doublee")));
    }

    #[test]
    fn what_the_folder_covers() {
        let folder = Path::new("/w/testdata/game");
        for (path, is) in [
            ("/w/testdata/game/main.nomi", true),
            ("/w/testdata/game/a/b.nomi", true),
            ("/w/testdata/game/a/b.toml", false),
            ("/w/testdata/game/_old/b.nomi", false),
            ("/w/testdata/game/node_modules/x/b.nomi", false),
            ("/w/testdata/game/std/io.nomi", false),
            ("/w/testdata/main.nomi", false),
        ] {
            assert_eq!(covers(folder, Path::new(path)), is, "{path}");
        }
    }
}
