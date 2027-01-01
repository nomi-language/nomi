//! The commands that change what a project depends on: `nomi fetch`, `add`,
//! `remove`, `update` and `outdated`.
//!
//! [`command::run`] is a whole command, from its words to what it prints. Each
//! command is a function here too, which answers plain data.
//!
//! # How a package is fetched
//!
//! `fetch` walks what the project needs with the loader's own walk
//! (`graph::Selection`), and answers each package from the cache. What the
//! cache lacks it gets first: the tags of the repository, the archive of the
//! one that is selected, and its files, which `archive` writes beside their
//! place. They are held to `nomi.lock` before they are renamed there.
//!
//! `remote` gets both. A host that it knows answers over HTTPS, which the
//! caller does ([`Host::get`]), and any other through the `git` program, as
//! does a known one that refuses, since git has the user's credentials.
//!
//! # How `nomi.toml` is edited
//!
//! `table` writes `[dependencies]` line by line, and leaves every other line
//! as it is. An edit that a fetch then fails after is undone.

mod archive;
pub mod command;
mod edit;
mod fetch;
mod remote;
pub mod table;

use std::path::{Path, PathBuf};

use crate::graph::Graph;
use crate::problem::Problem;
use crate::version::{Id, Release};
use crate::Settings;

pub use archive::Archive;
pub(crate) use edit::written;
pub use edit::{
    add, add_directory, outdated, remove, update, Added, Behind, Later, MovedIn, Removed, Updated,
};

/// What an operation needs of the program that runs it.
pub trait Host {
    /// Asks for `url` with GET, as the user agent `nomi`, and answers what the
    /// server does after its redirects. An error is why no answer came.
    fn get(&self, url: &str) -> Result<Answer, String>;

    /// Tells the user of a line of progress.
    fn log(&self, line: &str);

    /// Is told the directory of a project whose packages `nomi update` is about
    /// to change.
    fn updating(&self, _root: &Path) {}

    /// The imports in `text`, a Nomi source that may not parse whole.
    fn imports(&self, text: &str) -> Vec<Import>;
}

/// A server's answer.
pub struct Answer {
    pub code: u16,
    /// The code and its words, `404 Not Found`.
    pub status: String,
    pub body: Vec<u8>,
}

pub struct Import {
    /// From 1.
    pub line: u32,
    /// The first name of its path.
    pub name: String,
}

/// What every operation of a command works with.
pub struct Session<'a> {
    /// The cache, and the running release.
    pub settings: Settings,
    pub host: &'a dyn Host,
    /// The `git` program, when there is one.
    pub git: Option<PathBuf>,
    /// The hosts whose repositories a test serves, each with its server's
    /// address.
    pub served: Vec<(String, String)>,
    /// Whether nothing may be fetched.
    pub is_offline: bool,
    /// The directory that the command runs in.
    pub here: PathBuf,
}

impl<'a> Session<'a> {
    /// The session of a command, from the process's environment.
    pub fn of_command(settings: Settings, host: &'a dyn Host) -> Session<'a> {
        let served = std::env::var("NOMI_TEST_PACKAGE_HOSTS").unwrap_or_default();
        let pairs = served.split(',').filter_map(|x| x.split_once('='));
        Session {
            settings,
            host,
            git: remote::find_git(),
            served: pairs.map(|(x, y)| (x.into(), y.into())).collect(),
            is_offline: false,
            here: std::env::current_dir().unwrap_or_default(),
        }
    }
}

/// How a package of the build changed from the one `nomi.lock` had.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub id: Id,
    /// None for a package that is new.
    pub from: Option<String>,
    /// None for a package that nothing needs now.
    pub to: Option<String>,
}

/// The packages of a project after a fetch.
#[derive(Debug, Default)]
pub struct Fetched {
    /// The project's directory, or its workspace's.
    pub root: PathBuf,
    /// Those that are in the cache.
    pub packages: Vec<Release>,
    /// What [`reselect`] changed.
    pub changes: Vec<Change>,
}

impl Fetched {
    fn of(root: &Path, graph: Option<Graph>) -> Fetched {
        let Some(graph) = graph else {
            return Fetched {
                root: root.to_path_buf(),
                ..Fetched::default()
            };
        };
        let fetched = graph.dependencies.into_iter().filter(|x| !x.is_local);
        Fetched {
            root: graph.root,
            packages: fetched.map(|x| x.release).collect(),
            changes: Vec::new(),
        }
    }
}

/// Puts what the project at `root` needs into the cache, as `nomi.lock` has
/// it. It is what a command that runs a program does before it loads one, and
/// a package that the lock lacks is a problem.
pub fn fetch_locked(root: &Path, session: &Session) -> Result<Fetched, Problem> {
    let mut fetcher = fetch::Fetcher::new(root, false, session)?;
    let graph = fetcher.fetch()?;
    Ok(Fetched::of(root, graph))
}

/// Puts what the project at `root` needs into the cache and writes
/// `nomi.lock`, for every member when the project is in a workspace. A version
/// that the lock has stays where the manifests ask for less.
pub fn fetch(root: &Path, session: &Session) -> Result<Fetched, Problem> {
    let mut fetcher = fetch::Fetcher::new(root, true, session)?;
    let graph = fetcher.fetch()?;
    Ok(Fetched::of(root, graph))
}

/// Is [`fetch`] with the versions selected from the manifests alone.
pub fn reselect(root: &Path, session: &Session) -> Result<Fetched, Problem> {
    let mut fetcher = fetch::Fetcher::new(root, true, session)?;
    fetcher.from.clear();
    let graph = fetcher.fetch()?;
    let changes = fetcher.changes(graph.as_ref());
    Ok(Fetched {
        changes,
        ..Fetched::of(root, graph)
    })
}
