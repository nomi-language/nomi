//! The packages a project needs, and the version of each.
//!
//! One tag versions a whole repository, so a version is selected for each
//! repository: the highest of the one `nomi.lock` holds and those that the
//! manifests reached ask for. A manifest is read at the selected version, and
//! what it asks for can raise another, so the walk is made again until none
//! is raised.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_text::quote::quote;

use crate::cache::{self, Held};
use crate::lock::{self, Locked};
use crate::manifest::{self, Manifest, Requirement};
use crate::paths::{self, absolute, is_same};
use crate::problem::{Problem, Reached};
use crate::version::{self, compare, is_commit, Id, Release};
use crate::workspace::Workspace;
use crate::Settings;

/// A package the project needs.
pub(crate) struct Dependency {
    /// Its name in the program. The project's own name for it when it has
    /// one, and otherwise the first that a package reached it by, with `~2`
    /// after it when that one is taken.
    pub key: String,
    pub release: Release,
    /// None when the cache does not hold it.
    pub root: Option<PathBuf>,
    pub is_local: bool,
    pub is_direct: bool,
    /// The key of the package that names it, or empty for the project.
    pub via: String,
    /// Each name its files import a package by, with the package's key.
    pub names: BTreeMap<String, String>,
    pub manifest: Option<Arc<Manifest>>,
}

#[derive(Default)]
pub(crate) struct Graph {
    /// Each name the project's files import a package by, with its key.
    pub names: BTreeMap<String, String>,
    pub dependencies: Vec<Dependency>,
    pub missing: Vec<Release>,
}

/// The packages that the one at `root` needs, whose manifest is `manifest`.
pub(crate) fn load(
    root: &Path,
    manifest: &Manifest,
    workspace: Option<&Workspace>,
    settings: &Settings,
) -> Result<Graph, Problem> {
    let lock = lock::load(workspace.map_or(root, |x| &x.root))?;
    let running = settings.release.as_deref();
    let held = lock::versions(&lock, running);
    let mut selected = held.clone();
    loop {
        let walk = Walk {
            root,
            manifest,
            in_workspace: workspace.is_some(),
            selected: &selected,
            lock: &lock,
            settings,
            graph: Graph::default(),
            taken: HashSet::new(),
            wanted: BTreeMap::new(),
            asked: BTreeMap::new(),
            conflict: None,
        };
        let Walk {
            graph,
            wanted,
            asked,
            conflict,
            ..
        } = walk.run()?;
        let mut raised = false;
        for (repo, version) in wanted {
            let now = selected.entry(repo).or_default();
            if compare(&version, now).is_gt() {
                *now = version;
                raised = true;
            }
        }
        if raised {
            continue;
        }
        for (repo, asked) in &asked {
            let Some(version) = held.get(repo) else {
                continue;
            };
            let version = version.clone();
            let by = None;
            if let Some(clash) = clash(repo, &Ask { version, by }, asked) {
                return Err(clash);
            }
        }
        return match conflict {
            Some(clash) => Err(clash),
            None => Ok(graph),
        };
    }
}

/// A repository at a version, and who asks for it. Without a name it is what
/// `nomi.lock` holds.
struct Ask {
    version: String,
    by: Option<String>,
}

impl Ask {
    fn text(&self, repo: &str) -> String {
        let commit = is_commit(&self.version);
        let version = &self.version;
        match &self.by {
            Some(by) if commit => format!("{by} requires {repo} at commit {version}"),
            Some(by) => format!("{by} requires {repo} {version}"),
            None if commit => format!("{} holds {repo} at commit {version}", lock::FILE),
            None => format!("{} holds {repo} at {version}", lock::FILE),
        }
    }
}

/// Why one build cannot take both, when it cannot. It takes a repository at
/// one tag or at one commit.
fn clash(repo: &str, a: &Ask, b: &Ask) -> Option<Problem> {
    let why = match (is_commit(&a.version), is_commit(&b.version)) {
        (true, true) if a.version != b.version => "a build takes a repository at one point, so every requirement on it at a commit names the same commit",
        (false, false) if version::line(&a.version) != version::line(&b.version) => "one tag versions a whole repository, so every requirement on it must be in one line: a major version from v1 on, a minor version from v0.1 on, and below v0.1 one release",
        (x, y) if x != y => "a build takes a repository at one point, so its requirements are all at tags or all at one commit",
        _ => return None,
    };
    let hint = match (&a.by, &b.by) {
        (Some(_), Some(_)) => "",
        _ => "; `nomi fetch --update` selects again from the manifests",
    };
    let (a, b) = (a.text(repo), b.text(repo));
    Some(Problem::Other(format!("{a} and {b}: {why}{hint}")))
}

/// A package that is loaded from a directory.
struct Local {
    dir: PathBuf,
    manifest: Option<Arc<Manifest>>,
    release: Release,
    /// The package that each entry with a `dir` is, by the entry's name. One
    /// that is not here is found by its repository.
    entries: HashMap<String, usize>,
    /// The key in the project's own manifest that leads here.
    top: String,
}

/// The packages that are loaded from directories. A fetched package's `dir`
/// is no directory of this disk.
#[derive(Default)]
struct Locals {
    all: Vec<Local>,
    /// By the directory with its links followed, so that a circle ends.
    by_dir: HashMap<PathBuf, usize>,
    /// The package that stands for each repository's. The project's own entry
    /// comes before another's, and the first of those before the rest.
    by_id: HashMap<Id, usize>,
    /// Those the project's own manifest names, by the entry's name.
    top: HashMap<String, usize>,
}

/// An entry of the manifest of the package at `owner`.
struct Written<'a> {
    owner: &'a Path,
    entry: &'a Requirement,
    /// The key in the project's own manifest that leads to `owner`, or empty
    /// when that is the project.
    top: &'a str,
}

impl Locals {
    fn of(root: &Path, manifest: &Manifest, settings: &Settings) -> Result<Locals, Problem> {
        let mut out = Locals::default();
        let own = &manifest.dependencies;
        let named: HashSet<&Id> = own
            .iter()
            .map(|x| &x.id)
            .filter(|x| !x.is_empty())
            .collect();
        for entry in own.iter().filter(|x| !x.dir.is_empty()) {
            let owner = root;
            let at = out.read(
                Written {
                    owner,
                    entry,
                    top: "",
                },
                settings,
            )?;
            if !entry.id.is_empty() {
                out.by_id.insert(entry.id.clone(), at);
            }
            out.top.insert(entry.name.clone(), at);
        }
        let mut next = 0;
        while let Some(owner) = out.all.get(next) {
            let (dir, top) = (owner.dir.clone(), owner.top.clone());
            let manifest = owner.manifest.clone();
            for entry in manifest.iter().flat_map(|x| &x.dependencies) {
                let is_own = is_same(&entry.directory(&dir), root);
                if entry.dir.is_empty() || named.contains(&entry.id) || is_own {
                    continue;
                }
                let (owner, top) = (&*dir, &*top);
                let mut at = out.read(Written { owner, entry, top }, settings)?;
                if !entry.id.is_empty() {
                    at = *out.by_id.entry(entry.id.clone()).or_insert(at);
                }
                out.all[next].entries.insert(entry.name.clone(), at);
            }
            next += 1;
        }
        Ok(out)
    }

    /// The package in the directory that an entry names.
    fn read(&mut self, at: Written, settings: &Settings) -> Result<usize, Problem> {
        let dir = at.entry.directory(at.owner);
        let key = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if let Some(&found) = self.by_dir.get(&key) {
            return Ok(found);
        }
        if !dir.is_dir() {
            let file = at.owner.join(manifest::FILE);
            let (file, name, written) = (file.display(), &at.entry.name, &at.entry.dir);
            let why = match dir.exists() {
                true => format!("{written} is not a directory"),
                false => format!("directory {written} does not exist"),
            };
            return Err(Problem::Other(format!(
                "{file}: [dependencies] {name}: {why}"
            )));
        }
        let read = Manifest::load(&dir, settings);
        let name = format!("the package in {}", at.entry.dir);
        let manifest = read.map_err(|why| at.reached(why, &name, None))?;
        let top = if at.top.is_empty() {
            &at.entry.name
        } else {
            at.top
        };
        self.all.push(Local {
            dir,
            manifest: manifest.map(Arc::new),
            release: Release {
                id: at.entry.id.clone(),
                version: at.entry.version.clone(),
            },
            entries: HashMap::new(),
            top: top.to_string(),
        });
        self.by_dir.insert(key, self.all.len() - 1);
        Ok(self.all.len() - 1)
    }
}

impl Written<'_> {
    /// `problem` of the manifest of the package that the entry names, which a
    /// message calls `name`.
    fn reached(&self, mut problem: Problem, name: &str, fetched: Option<Release>) -> Problem {
        if let Problem::TooOld { package, .. } = &mut problem {
            *package = name.to_string();
            return problem;
        }
        let through = Some(self.top).filter(|x| !x.is_empty());
        Problem::Reached(Box::new(Reached {
            problem,
            fetched,
            by: self.owner.join(manifest::FILE),
            entry: self.entry.name.clone(),
            is_member: false,
            through: through.map(String::from),
        }))
    }
}

/// An entry that is still to be followed.
struct Step {
    /// The place among the dependencies of the package whose entry it is, or
    /// None for the project's own.
    owner: Option<usize>,
    entry: Requirement,
    local: Option<usize>,
    /// What a message calls the package that asks. None for a neighbor in the
    /// owner's own repository, which is at the owner's version.
    by: Option<String>,
    from: PathBuf,
    top: String,
}

struct Walk<'a> {
    root: &'a Path,
    manifest: &'a Manifest,
    in_workspace: bool,
    selected: &'a BTreeMap<String, String>,
    lock: &'a [Locked],
    settings: &'a Settings,
    graph: Graph,
    /// The names that no other package may have in the program.
    taken: HashSet<String>,
    /// The highest version that a repository is asked for at.
    wanted: BTreeMap<String, String>,
    /// The first that each repository is asked for by.
    asked: BTreeMap<String, Ask>,
    conflict: Option<Problem>,
}

impl<'a> Walk<'a> {
    fn run(mut self) -> Result<Walk<'a>, Problem> {
        let own = &self.manifest.dependencies;
        let locals = Locals::of(self.root, self.manifest, self.settings)?;
        self.take_names();
        let mut work = VecDeque::new();
        for entry in own {
            let name = &self.manifest.name;
            let by = match self.in_workspace {
                true => format!("{name} ([dependencies] {})", entry.name),
                false => name.clone(),
            };
            work.push_back(Step {
                owner: None,
                entry: entry.clone(),
                local: locals.top.get(&entry.name).copied(),
                by: Some(by),
                from: self.root.to_path_buf(),
                top: String::new(),
            });
        }
        let mut seen = HashMap::new();
        while let Some(step) = work.pop_front() {
            let id = &step.entry.id;
            let local = step.local.or_else(|| locals.by_id.get(id).copied());
            if local.is_none() && id.is_empty() {
                // The project's own directory.
                continue;
            }
            let version = match local {
                Some(_) => String::new(),
                None => self.version(&step),
            };
            let place = match local {
                Some(_) => (local, Id::default()),
                None => (None, id.clone()),
            };
            if let Some(&at) = seen.get(&place) {
                self.name(&step, at);
                continue;
            }
            let mut found = match local {
                Some(at) => self.local(&step, &locals.all[at]),
                None => self.fetched(&step, version)?,
            };
            if let Some(manifest) = &found.manifest {
                found.names.insert(manifest.name.clone(), found.key.clone());
            }
            let at = self.graph.dependencies.len();
            seen.insert(place, at);
            let more = follow(&step, &found, local.map(|x| &locals.all[x]), at)?;
            self.graph.dependencies.push(found);
            self.name(&step, at);
            work.extend(more);
        }
        Ok(self)
    }

    /// `std`, the project, and the files and directories at its root, which
    /// its own imports name, with what it calls its dependencies.
    fn take_names(&mut self) {
        self.taken.insert("std".to_string());
        self.taken.insert(self.manifest.name.clone());
        for (name, is_dir) in paths::names(self.root).unwrap_or_default() {
            if is_dir {
                self.taken.insert(name);
            } else if let Some(name) = name.strip_suffix(".nomi") {
                self.taken.insert(name.to_string());
            }
        }
        let own = self.manifest.dependencies.iter();
        self.taken.extend(own.map(|x| x.name.clone()));
    }

    /// Has the package that wrote the entry call the package at `at` by it.
    fn name(&mut self, step: &Step, at: usize) {
        let key = self.graph.dependencies[at].key.clone();
        let names = match step.owner {
            Some(owner) => &mut self.graph.dependencies[owner].names,
            None => &mut self.graph.names,
        };
        names.insert(step.entry.name.clone(), key);
    }

    /// The version that the package an entry names is taken at.
    fn version(&mut self, step: &Step) -> String {
        let repo = &step.entry.id.repo;
        let running = self.settings.release.as_deref();
        let version = version::taken(running, repo, &step.entry.version);
        if step.by.is_some() {
            let ask = Ask {
                version: version.to_string(),
                by: step.by.clone(),
            };
            match self.asked.get(repo) {
                None => _ = self.asked.insert(repo.clone(), ask),
                Some(first) if self.conflict.is_none() => {
                    self.conflict = clash(repo, first, &ask);
                }
                Some(_) => {}
            }
            let wanted = self.wanted.entry(repo.clone()).or_default();
            if compare(version, wanted).is_gt() {
                *wanted = version.to_string();
            }
        }
        let selected = self.selected.get(repo);
        let higher = |x: &&String| !is_commit(version) && compare(x, version).is_gt();
        selected.filter(higher).map_or(version, |x| x).to_string()
    }

    fn found(&mut self, step: &Step, release: Release) -> Dependency {
        let name = &step.entry.name;
        let mut key = name.clone();
        if step.owner.is_some() {
            let mut n = 2;
            while self.taken.contains(&key) {
                key = format!("{name}~{n}");
                n += 1;
            }
        }
        self.taken.insert(key.clone());
        let owner = step.owner.map(|x| self.graph.dependencies[x].key.clone());
        Dependency {
            key,
            release,
            root: None,
            is_local: false,
            is_direct: step.owner.is_none(),
            via: owner.unwrap_or_default(),
            names: BTreeMap::new(),
            manifest: None,
        }
    }

    fn local(&mut self, step: &Step, local: &Local) -> Dependency {
        let mut out = self.found(step, local.release.clone());
        out.root = Some(local.dir.clone());
        out.is_local = true;
        out.manifest = local.manifest.clone();
        out
    }

    fn fetched(&mut self, step: &Step, version: String) -> Result<Dependency, Problem> {
        let id = step.entry.id.clone();
        let release = Release { id, version };
        let mut out = self.found(step, release.clone());
        let Some(dir) = self.materialize(&release).map_err(Problem::Other)? else {
            self.graph.missing.push(release);
            return Ok(out);
        };
        let name = format!("package {release}");
        let read = Manifest::load(&dir, self.settings);
        let at = Written {
            owner: &step.from,
            entry: &step.entry,
            top: &step.top,
        };
        let manifest = read.map_err(|why| at.reached(why, &name, Some(release)))?;
        out.manifest = manifest.map(Arc::new);
        out.root = Some(dir);
        Ok(out)
    }

    /// The directory of a package in the cache, or None when it is not there.
    /// Its files are held to the hash that `nomi.lock` has for them.
    fn materialize(&self, package: &Release) -> Result<Option<PathBuf>, String> {
        let is_strict = self.settings.is_strict;
        let Some(cache) = &self.settings.cache else {
            return match is_strict {
                true => Err("no package cache: NOMI_PACKAGE_CACHE is unset, and the environment names no home directory".to_string()),
                false => Ok(None),
            };
        };
        let held = cache::look(cache, package);
        if !is_strict {
            return Ok(match held {
                Ok(Held::Package(copy)) => Some(copy.dir),
                _ => None,
            });
        }
        let is_it = |x: &&Locked| x.id == package.id && x.version == package.version;
        let Some(locked) = self.lock.iter().find(is_it) else {
            let running = self.settings.release.as_deref();
            let why = match version::taken(running, &package.id.repo, "") {
                running if running != package.version => String::new(),
                running => format!(": this nomi is release {running}, and takes the first-party libraries at that version"),
            };
            return Err(format!(
                "nomi.lock has no entry for package {package}{why}; run `nomi fetch` to add it"
            ));
        };
        let copy = match held? {
            Held::Package(copy) => copy,
            Held::Nothing => return Ok(None),
            Held::NoDirectory => {
                let Id { repo, subdir } = &package.id;
                let version = &package.version;
                return Err(format!(
                    "repository {repo} has no directory {subdir} at {version}"
                ));
            }
        };
        const CHANGED: &str =
            "These files are in the package cache, so the cache or nomi.lock has been changed";
        if copy.hash != locked.hash {
            return Err(format!("verifying {package}: checksum mismatch\n\tfiles:     {}\n\tnomi.lock: {}\n\nSECURITY ERROR\nThe files do not match the hash nomi.lock records for them. {CHANGED}", copy.hash, locked.hash));
        }
        if copy.commit != locked.commit {
            return Err(format!("verifying {package}: tag {} names commit {}, and nomi.lock records {}\n\nSECURITY ERROR\nThe tag has moved since nomi.lock was written. {CHANGED}", package.version, copy.commit, locked.commit));
        }
        if let Some(link) = copy.link {
            return Err(format!("{package} holds {link}, a link: nomi installs only files and directories, so a package's directory may hold no link"));
        }
        if !copy.dir.join(manifest::FILE).is_file() {
            return Err(format!(
                "{package} has no nomi.toml, so it is not a Nomi package"
            ));
        }
        Ok(Some(copy.dir))
    }
}

/// What the manifest of `found`, the dependency at `at`, asks for.
fn follow(
    step: &Step,
    found: &Dependency,
    local: Option<&Local>,
    at: usize,
) -> Result<Vec<Step>, Problem> {
    let (Some(manifest), Some(root)) = (&found.manifest, &found.root) else {
        return Ok(Vec::new());
    };
    let top = match &*step.top {
        "" => step.entry.name.clone(),
        top => top.to_string(),
    };
    let mut out = Vec::new();
    for entry in &manifest.dependencies {
        let mut by = Some(match local {
            Some(_) => root.display().to_string(),
            None => found.release.to_string(),
        });
        let mut entry = entry.clone();
        if local.is_none() && !entry.dir.is_empty() {
            match neighbor(&found.release, &entry).map_err(Problem::Other)? {
                Some(neighbor) => entry = neighbor,
                None => continue,
            }
            by = None;
        }
        out.push(Step {
            owner: Some(at),
            local: local.and_then(|x| x.entries.get(&entry.name).copied()),
            entry,
            by,
            from: root.clone(),
            top: top.clone(),
        });
    }
    Ok(out)
}

/// The package that `entry`, an entry with a `dir` in the manifest of the
/// fetched `of`, names: the one in that directory of its repository, or None
/// when that is itself.
fn neighbor(of: &Release, entry: &Requirement) -> Result<Option<Requirement>, String> {
    let dir = &entry.dir;
    let refused = |why: &str| {
        let (name, dir) = (&entry.name, quote(dir.as_bytes()));
        Err(format!(
            "{of}: {}: [dependencies] {name}: dir {dir}{why}",
            manifest::FILE
        ))
    };
    let subdir = paths::clean(&format!("{}/{dir}", of.id.subdir));
    let subdir = match &*of.id.subdir {
        "" => paths::clean(dir),
        _ => subdir,
    };
    if dir.starts_with('/') || dir.contains(':') || subdir == ".." || subdir.starts_with("../") {
        return refused(" leaves the repository; a fetched package names a package of another repository by `repo` and `version`");
    }
    let subdir = if subdir == "." { String::new() } else { subdir };
    if subdir == of.id.subdir {
        return Ok(None);
    }
    if let Some(why) = version::subdir_problem(&subdir).filter(|_| !subdir.is_empty()) {
        return refused(&format!(": {why}"));
    }
    let repo = of.id.repo.clone();
    Ok(Some(Requirement {
        name: entry.name.clone(),
        id: Id { repo, subdir },
        version: of.version.clone(),
        ..Requirement::default()
    }))
}

/// Whether the package at `root` is among those of `graph`.
pub(crate) fn position(graph: &Graph, root: &Path) -> Option<usize> {
    let at = |x: &Dependency| x.root.as_deref().is_some_and(|x| is_same(x, root));
    graph.dependencies.iter().position(at)
}

/// The directory whose manifest a program at `root` is loaded with. A tool of
/// a dependency runs in the project that has the dependency.
pub(crate) fn main_package(root: &Path, settings: &Settings) -> PathBuf {
    let Some(main) = settings.main_package.as_deref() else {
        return root.to_path_buf();
    };
    let read = || {
        let settings = Settings {
            is_strict: false,
            ..settings.clone()
        };
        let manifest = Manifest::load(main, &settings).ok()??;
        let workspace = Workspace::of(main, &settings).ok()?;
        let graph = load(main, &manifest, workspace.as_ref(), &settings).ok()?;
        position(&graph, root)
    };
    match !is_same(main, root) && read().is_some() {
        true => absolute(main),
        false => root.to_path_buf(),
    }
}
