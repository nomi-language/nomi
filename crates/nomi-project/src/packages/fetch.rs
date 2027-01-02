//! A fetch: the packages of a project, each from the cache, and `nomi.lock`
//! written from them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nomi_cache::disk::{self, Temporary, SHARED};

use super::remote::{self, Failure, Kind, Remote};
use super::{Change, Session};
use crate::cache::{self, Held, Place};
use crate::graph::{self, Graph, Main, Selection};
use crate::lock::{self, Locked};
use crate::manifest::{Needs, Requirement};
use crate::paths::slashed;
use crate::problem::Problem;
use crate::version::{is_commit, Release};
use crate::workspace::Workspace;

pub(crate) struct Fetcher<'a> {
    pub session: &'a Session<'a>,
    root: PathBuf,
    /// Whether `nomi.lock` is written, and a package may be one that it does
    /// not have.
    is_updating: bool,
    pub workspace: Option<Workspace>,
    lock_dir: PathBuf,
    /// The lock as it was read.
    pub lock: Vec<Locked>,
    /// The version that each repository starts at, which is the lock's until a
    /// command changes it.
    pub from: BTreeMap<String, String>,
    /// The packages that are not in the lock.
    found: Vec<Locked>,
    pub remote: Remote<'a>,
}

impl<'a> Fetcher<'a> {
    pub fn new(
        root: &Path,
        is_updating: bool,
        session: &'a Session<'a>,
    ) -> Result<Fetcher<'a>, Problem> {
        let settings = &session.settings;
        let root = graph::main_package(root, settings);
        let workspace = Workspace::of(&root, settings)?;
        let lock_dir = workspace.as_ref().map_or(&root, |x| &x.root).clone();
        let lock = lock::load(&lock_dir)?;
        Ok(Fetcher {
            session,
            from: lock::versions(&lock, settings.release.as_deref()),
            root,
            is_updating,
            workspace,
            lock_dir,
            lock,
            found: Vec::new(),
            remote: Remote::new(session),
        })
    }

    /// The version that the running release takes `repo` at.
    pub fn pinned(&self, repo: &str) -> Option<&'a str> {
        crate::version::pinned(self.session.settings.release.as_deref(), repo)
    }

    /// What the project needs, or with `is_whole` what every member of its
    /// workspace does, each package in the cache. None when there is no
    /// project.
    pub fn graph(&mut self, is_whole: bool) -> Result<Option<Graph>, Problem> {
        let session = self.session;
        let own = Needs::load(&self.root, &session.settings).map_err(|mut why| {
            if let Problem::TooOld { package, .. } = &mut why {
                package.push_str(" (this project)");
            }
            why
        })?;
        let main = |root: &Path, needs: Needs| Main {
            root: root.to_path_buf(),
            name: needs.name,
            dependencies: needs.dependencies,
        };
        let workspace = self.workspace.clone();
        let whole = workspace.as_ref().filter(|_| is_whole);
        let mut mains = Vec::new();
        match (whole, own) {
            (Some(workspace), _) => {
                for member in &workspace.members {
                    let needs = Needs::load(member, &session.settings)?;
                    mains.push(main(member, needs.unwrap_or_default()));
                }
            }
            (None, Some(own)) => mains.push(main(&self.root, own)),
            (None, None) => return Ok(None),
        }
        let from = self.from.clone();
        let selection = Selection {
            mains: &mains,
            in_workspace: workspace.is_some(),
            whole,
            from: &from,
            settings: &session.settings,
        };
        selection.run(&mut |x| self.package(x).map(Some)).map(Some)
    }

    /// Gets what the project needs, and writes `nomi.lock` when the fetch is
    /// one that does.
    pub fn fetch(&mut self) -> Result<Option<Graph>, Problem> {
        let graph = self.graph(self.is_updating);
        if let Some(cache) = &self.session.settings.cache {
            cache::prune(cache);
        }
        let graph = graph?;
        if let Some(graph) = graph.as_ref().filter(|_| self.is_updating) {
            self.write_lock(graph).map_err(Problem::Other)?;
        }
        Ok(graph)
    }

    fn locked(&self, package: &Release) -> Option<&Locked> {
        lock::find(&self.found, package).or_else(|| lock::find(&self.lock, package))
    }

    fn write_lock(&self, graph: &Graph) -> Result<(), String> {
        let mut packages = Vec::new();
        for x in &graph.dependencies {
            if x.is_local || x.root.is_none() {
                continue;
            }
            let locked = self.locked(&x.release);
            let none = || format!("no verified hash for package {}", x.release);
            let mut locked = locked.ok_or_else(none)?.clone();
            locked.direct = x.is_direct;
            packages.push(locked);
        }
        let path = self.lock_dir.join(lock::FILE);
        let is_empty = packages.is_empty();
        let text = lock::write(packages);
        match std::fs::read(&path) {
            Ok(now) if now == text.as_bytes() => return Ok(()),
            // A project that fetches nothing has no lock.
            Err(_) if is_empty && !path.exists() => return Ok(()),
            _ => {}
        }
        let failed = |why| format!("write {}: {why}", slashed(&path));
        disk::replace(&path, text.as_bytes(), SHARED).map_err(failed)
    }

    /// The directory of `package` in the cache, which gets its repository first
    /// when it does not hold it whole.
    pub fn package(&mut self, package: &Release) -> Result<PathBuf, String> {
        let cache = self.session.settings.cache.as_ref();
        let cache = cache.ok_or(cache::NO_CACHE)?;
        let mut held = cache::look(cache, package)?;
        let is_part = matches!(held, Held::Incomplete);
        if !matches!(held, Held::Package(_)) {
            if self.locked(package).is_none() && !self.is_updating {
                return Err(self.no_entry(package));
            }
            if is_part || matches!(held, Held::Nothing) {
                let done = self.download(cache, package, is_part);
                done.map_err(|why| match why.kind {
                    Kind::Offline => why.text,
                    _ => format!("fetching {package}: {}", why.text),
                })?;
                held = cache::look(cache, package)?;
            }
        }
        let copy = match held {
            Held::Package(copy) => copy,
            Held::NoDirectory => return Err(graph::no_directory(package)),
            Held::Nothing | Held::Incomplete => {
                let place = Place::of(cache, &package.id.repo, &package.version);
                let tree = slashed(&place.tree);
                return Err(format!("fetched {package}, and the package cache still does not hold it whole at {tree}"));
            }
        };
        match lock::find(&self.lock, package) {
            Some(locked) => locked.verify(&copy.hash, &copy.commit, false)?,
            None if !self.is_updating => return Err(self.no_entry(package)),
            None => {
                self.found
                    .retain(|x| x.id != package.id || x.version != package.version);
                self.found.push(Locked {
                    id: package.id.clone(),
                    version: package.version.clone(),
                    commit: copy.commit.clone(),
                    hash: copy.hash.clone(),
                    direct: false,
                });
            }
        }
        copy.usable(package)
    }

    fn no_entry(&self, package: &Release) -> String {
        lock::no_entry(package, self.session.settings.release.as_deref())
    }

    /// Gets the repository of `package` at its version. The cache changes only
    /// once every package of it that is in the lock was held to that.
    fn download(&mut self, cache: &Path, package: &Release, is_part: bool) -> Result<(), Failure> {
        if self.session.is_offline {
            return Err(remote::offline(&format!("package {package}"), is_part));
        }
        let (repo, version) = (&package.id.repo, &package.version);
        let commit = match is_commit(version) {
            true => version.clone(),
            false => {
                let named = self.remote.tags(repo)?.get(version).cloned();
                named.ok_or_else(|| format!("repository {repo} has no tag {version}"))?
            }
        };
        let archive = self.remote.archive(repo, version)?;
        let note = match is_part {
            true => " (the cached copy was incomplete)",
            false => "",
        };
        let line = format!("nomi: fetching {repo} {version}{note}");
        self.session.host.log(&line);
        let place = Place::of(cache, repo, version);
        let (dir, name) = place.parent();
        let made = Temporary::new(dir, &name);
        let made = made.map_err(|why| format!("write {}: {why}", slashed(dir)))?;
        let entries = archive.extract(made.path());
        let entries = entries.map_err(|why| format!("extracting {repo} at {version}: {why}"))?;
        for locked in &self.lock {
            if locked.id.repo == *repo && locked.version == *version {
                let hash = cache::hash(&entries, &locked.id.subdir);
                locked.verify(&hash, &commit, true)?;
            }
        }
        cache::install(cache, package, &commit, (made.path(), &entries))?;
        Ok(())
    }

    /// The entries of the project, `own`, or those of every member of its
    /// workspace.
    pub fn requirements(&self, own: &[Requirement]) -> Result<Vec<Requirement>, Problem> {
        let Some(workspace) = &self.workspace else {
            return Ok(own.to_vec());
        };
        let mut out = Vec::new();
        for member in &workspace.members {
            let needs = Needs::load(member, &self.session.settings)?;
            out.extend(needs.unwrap_or_default().dependencies);
        }
        Ok(out)
    }

    /// How each package of `graph` differs from the lock as it was read, by
    /// name.
    pub fn changes(&self, graph: Option<&Graph>) -> Vec<Change> {
        let mut was = BTreeMap::new();
        for x in &self.lock {
            was.insert(x.id.clone(), x.version.clone());
        }
        let mut out = Vec::new();
        for x in graph.into_iter().flat_map(|x| &x.dependencies) {
            let Release { id, version } = &x.release;
            if x.is_local || id.is_empty() {
                continue;
            }
            let from = was.remove(id);
            if from.as_ref() != Some(version) {
                let (id, to) = (id.clone(), Some(version.clone()));
                out.push(Change { id, from, to });
            }
        }
        out.extend(was.into_iter().map(|(id, from)| {
            let (from, to) = (Some(from), None);
            Change { id, from, to }
        }));
        out.sort_by_cached_key(|x| x.id.to_string());
        out
    }
}
