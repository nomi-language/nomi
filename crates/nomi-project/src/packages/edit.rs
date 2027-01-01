//! The operations that edit `[dependencies]` of a `nomi.toml`, and the one that
//! says what an edit could raise.
//!
//! One tag versions a whole repository, so the entries of a repository move
//! together, in every member of a workspace.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nomi_cache::disk::{self, SHARED};

use super::fetch::Fetcher;
use super::remote::{self, Kind, Tags};
use super::{table, Change, Session};
use crate::graph::{Dependency, Graph};
use crate::manifest::{self, Needs, Requirement};
use crate::paths::{self, absolute, from_to, is_same, slashed};
use crate::problem::Problem;
use crate::version::{
    self, commit_problem, compare, is_commit, is_prerelease, is_version, line, Id, Release,
};

/// What [`add`] and [`add_directory`] put in a manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    /// The entry's name, which the project's files import the package by.
    pub name: String,
    /// The package at the version that was selected. That of a directory is
    /// its entry's, and is often empty.
    pub release: Release,
    /// The directory as the entry writes it, for one that was added.
    pub dir: Option<String>,
    /// Whether no version was named, and the one that the project has its
    /// repository at was taken.
    pub is_held: bool,
    /// Whether the running release's version was taken in place of the one
    /// that was named.
    pub is_pinned: bool,
    /// The project's other entries of the repository, which moved with it.
    pub moved: Vec<String>,
    /// Those of the other members of the workspace.
    pub moved_in: Vec<MovedIn>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovedIn {
    /// The member's directory from the workspace's root.
    pub member: String,
    pub names: Vec<String>,
}

/// What [`remove`] took out.
#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    pub entry: Requirement,
    /// The packages that `nomi.lock` had and nothing needs now, the entry's
    /// own among them.
    pub unneeded: Vec<Release>,
}

/// What [`update`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updated {
    pub changes: Vec<Change>,
    /// The entries at a commit, which has no later release.
    pub at_commit: Vec<Requirement>,
    /// The repositories that only a dependency names and that rose, which
    /// `nomi.lock` alone has.
    pub raised: Vec<String>,
    pub later: Vec<Later>,
    /// The names of the project's own entries that lead to a package which
    /// changed.
    pub entries: Vec<String>,
}

/// A repository with a release past the line that the project has it in.
#[derive(Clone, Debug, PartialEq)]
pub struct Later {
    /// The project's first entry of the repository, at its version now.
    pub entry: Requirement,
    pub newest: String,
}

/// A repository with a later release than the one it is taken at.
#[derive(Clone, Debug, PartialEq)]
pub struct Behind {
    pub repo: String,
    pub version: String,
    /// The latest release of its line, which [`update`] takes.
    pub in_line: String,
    pub newest: String,
    /// The packages whose manifests name it, when the project's does not.
    pub via: Vec<String>,
}

fn other<T>(why: String) -> Result<T, Problem> {
    Err(Problem::Other(why))
}

/// The files that a command edited, as they were.
#[derive(Default)]
struct Edits(Vec<(PathBuf, String)>);

impl Edits {
    /// Has `act` change the dependencies of the package at `root`.
    fn edit(
        &mut self,
        root: &Path,
        session: &Session,
        act: impl FnOnce(&mut Vec<Requirement>) -> Result<(), String>,
    ) -> Result<(), Problem> {
        let path = root.join(manifest::FILE);
        let at = slashed(&path);
        let settings = &session.settings;
        let text = std::fs::read_to_string(&path);
        let text = text.map_err(|why| Problem::Other(format!("open {at}: {why}")))?;
        let was = Needs::parse(&path, &text, settings);
        let was = was.map_err(|why| match why {
            Problem::TooOld { .. } => Problem::Other(format!("{at}: {why}")),
            why => why,
        })?;
        let was = was.dependencies;
        let mut now = was.clone();
        act(&mut now).map_err(Problem::Other)?;
        let edited = table::write(&path, &text, (&was, &now), settings);
        let edited = edited.map_err(|why| Problem::Other(format!("writing {at}: {why}")))?;
        if edited != text {
            let done = disk::replace(&path, edited.as_bytes(), SHARED);
            done.map_err(|why| Problem::Other(format!("write {at}: {why}")))?;
            if !self.0.iter().any(|x| x.0 == path) {
                self.0.push((path, text));
            }
        }
        Ok(())
    }

    /// Answers `done`, with every file as it was when that is a problem.
    fn or_undo<T>(self, done: Result<T, Problem>) -> Result<T, Problem> {
        if done.is_err() {
            for (path, text) in self.0 {
                // The problem is the one to tell of.
                let _ = disk::replace(&path, text.as_bytes(), SHARED);
            }
        }
        done
    }
}

/// The version that `entries` take each repository at: a commit, or the
/// highest tag. An entry with a directory takes none.
fn versions(entries: &[Requirement]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::<String, String>::new();
    for x in entries.iter().filter(|x| is_fetched(x)) {
        let now = out.entry(x.id.repo.clone()).or_default();
        let is_higher = is_commit(&x.version) || compare(&x.version, now).is_gt();
        if !is_commit(now) && is_higher {
            now.clone_from(&x.version);
        }
    }
    out
}

fn is_fetched(entry: &Requirement) -> bool {
    entry.dir.is_empty() && !entry.id.is_empty()
}

/// Sets each entry to the version that `to` has for its repository, and
/// answers the names of those that it changed.
fn move_to(entries: &mut [Requirement], to: &BTreeMap<String, String>) -> Vec<String> {
    let mut moved = Vec::new();
    for x in entries.iter_mut().filter(|x| is_fetched(x)) {
        let version = to.get(&x.id.repo).filter(|to| **to != x.version);
        if let Some(version) = version {
            x.version.clone_from(version);
            moved.push(x.name.clone());
        }
    }
    moved
}

/// Puts `entry` among `entries` in place of the one of its name, whose limits
/// on effects it keeps.
fn put(entries: &mut Vec<Requirement>, mut entry: Requirement) -> Result<(), String> {
    let at = entries.iter().position(|x| x.name == entry.name);
    if let Some(at) = at {
        let was = entries.remove(at);
        (entry.effects, entry.effects_in_tests) = (was.effects, was.effects_in_tests);
    }
    let same = |x: &&Requirement| !entry.id.is_empty() && x.id == entry.id;
    if let Some(same) = entries.iter().find(same) {
        let (id, name) = (&entry.id, &same.name);
        return Err(format!("nomi.toml already names {id} {name}"));
    }
    entries.push(entry);
    Ok(())
}

/// The manifest of the package at `root`, which there has to be.
fn needed(root: &Path, session: &Session) -> Result<Needs, Problem> {
    match Needs::load(root, &session.settings)? {
        Some(needs) => Ok(needs),
        None => other(format!("no nomi.toml in {}", slashed(root))),
    }
}

/// Names the package `wanted`, `repo[/subdir][@version]`, in the manifest at
/// `root`, and fetches what the project then needs. The entry is called `name`,
/// or else what the project already calls the package, or what it calls itself.
///
/// With no version it is the one that the project has the repository at, or
/// else the latest release. One that is named, and `latest`, moves the other
/// entries of the repository too, down as well as up.
pub fn add(
    root: &Path,
    name: Option<&str>,
    wanted: &str,
    session: &Session,
) -> Result<Added, Problem> {
    let mut fetcher = Fetcher::new(root, true, session)?;
    let (target, query) = wanted.split_once('@').unwrap_or((wanted, ""));
    if let Some(why) = query_problem(query) {
        return other(format!("{wanted}: {why}"));
    }
    if let Some(why) = version::repo_problem(target) {
        return other(why);
    }
    let id = locate(&mut fetcher, target)?;
    let own = needed(root, session)?;
    let all = fetcher.requirements(&own.dependencies)?;
    let taken = versions(&all).remove(&id.repo);
    // What a dependency brings is at the version that the lock has.
    let taken = taken.or_else(|| fetcher.from.get(&id.repo).cloned());
    let version = version_for(&mut fetcher, &id, query, taken.as_deref())?;
    let is_named = !query.is_empty();
    let is_held = !is_named && taken.as_ref() == Some(&version);
    let is_pinned =
        is_named && version != query && fetcher.pinned(&id.repo) == Some(version.as_str());
    let release = Release {
        id: id.clone(),
        version: version.clone(),
    };
    let dir = fetcher.package(&release).map_err(Problem::Other)?;
    let theirs = Needs::load(&dir, &session.settings).map_err(|mut why| {
        if let Problem::TooOld { package, .. } = &mut why {
            *package = format!("package {release}");
        }
        why
    })?;
    let is_it = |x: &&Requirement| x.id == id && name.is_none_or(|name| x.name == name);
    let kept = own.dependencies.iter().rfind(is_it);
    let kept = kept.cloned().unwrap_or_default();
    let names = [name.unwrap_or_default().to_string(), kept.name];
    let name = { names.into_iter() }
        .find(|x| !x.is_empty())
        .unwrap_or_else(|| theirs.unwrap_or_default().name);
    let to = BTreeMap::from([(id.repo.clone(), version.clone())]);
    let mut edits = Edits::default();
    let act = || {
        let mut moved = Vec::new();
        edits.edit(root, session, |entries| {
            let entry = Requirement {
                name: name.clone(),
                id: id.clone(),
                version: version.clone(),
                dir: kept.dir.clone(),
                ..Requirement::default()
            };
            put(entries, entry)?;
            moved = move_to(entries, &to);
            Ok(())
        })?;
        let mut moved_in = Vec::new();
        let workspace = fetcher.workspace.clone().filter(|_| is_named);
        for workspace in workspace.iter() {
            for member in &workspace.members {
                let mut needs = Needs::load(member, &session.settings)?.unwrap_or_default();
                let names = move_to(&mut needs.dependencies, &to);
                if names.is_empty() || is_same(member, root) {
                    continue;
                }
                edits.edit(member, session, |entries| {
                    move_to(entries, &to);
                    Ok(())
                })?;
                let member = from_to(&workspace.root, member);
                moved_in.push(MovedIn { member, names });
            }
        }
        if is_named {
            // The lock does not hold the repository up.
            fetcher.from.remove(&id.repo);
        }
        let graph = fetcher.fetch()?;
        let found = graph.as_ref().and_then(|x| x.find(&id));
        Ok(Added {
            name: name.clone(),
            release: found.map_or(release, |x| x.release.clone()),
            dir: None,
            is_held,
            is_pinned,
            moved,
            moved_in,
        })
    };
    let done = act();
    edits.or_undo(done)
}

/// What is wrong with `query` as a version to add.
fn query_problem(query: &str) -> Option<String> {
    let is_digits = query.len() >= 4 && query.bytes().all(|x| x.is_ascii_hexdigit());
    match query {
        "" | "latest" => None,
        _ if is_version(query) || is_commit(query) => None,
        _ => Some(match (version::whole(query), is_digits) {
            (Some(whole), _) => format!("write the full version, {whole}"),
            (None, true) => commit_problem(query)?,
            (None, false) => {
                "a version is `latest`, a tag such as v1.2.3, or a commit's 40 hex digits"
                    .to_string()
            }
        }),
    }
}

/// The package that `target` names, `repo[/subdir]`. Where a host does not say
/// how long a repository's name is, it is the longest that answers.
fn locate(fetcher: &mut Fetcher, target: &str) -> Result<Id, Problem> {
    let names: Vec<&str> = target.split('/').collect();
    let id = |count: usize| Id {
        repo: names[..count].join("/"),
        subdir: names[count..].join("/"),
    };
    if let Some(depth) = remote::depth(target, fetcher.session) {
        if names.len() <= depth {
            let host = names[0];
            return other(format!("{target} names no repository: a repository on {host} has {depth} path elements after the host"));
        }
        return Ok(id(depth + 1));
    }
    let mut first = None;
    for count in (2..=names.len()).rev() {
        let id = id(count);
        match fetcher.remote.tags(&id.repo) {
            Ok(_) => return Ok(id),
            Err(why) if why.kind == Kind::Missing => _ = first.get_or_insert(why.text),
            // The longest name is the one that was asked for.
            Err(why) => return other(why.text),
        }
    }
    other(first.unwrap_or_default())
}

/// The version that `id` is added at for `query`, in a project that has the
/// repository at `taken`.
fn version_for(
    fetcher: &mut Fetcher,
    id: &Id,
    query: &str,
    taken: Option<&str>,
) -> Result<String, Problem> {
    if is_commit(query) {
        return Ok(query.to_string());
    }
    let pin = fetcher.pinned(&id.repo);
    if let Some(taken) = taken.filter(|x| query.is_empty() && (pin.is_none() || is_commit(x))) {
        return Ok(taken.to_string());
    }
    if let Some(pin) = pin {
        return pinned(fetcher, id, pin);
    }
    if !matches!(query, "" | "latest") {
        return Ok(query.to_string());
    }
    let tags = fetcher.remote.tags(&id.repo);
    let tags = tags.map_err(|why| Problem::Other(why.text))?;
    match highest(tags, None) {
        Some(version) => Ok(version.to_string()),
        None if id.repo == version::COMPILER => other(format!("{} has no release yet, so its first-party libraries have no version to take; add one from a checkout with `nomi add <directory>`", id.repo)),
        None => other(format!("repository {} has no release tag, such as v1.0.0; name a version: `nomi add {id}@<version>`", id.repo)),
    }
}

/// The running release, `pin`, when `id`'s repository has a tag of it.
fn pinned(fetcher: &mut Fetcher, id: &Id, pin: &str) -> Result<String, Problem> {
    let tags = fetcher.remote.tags(&id.repo);
    let tags = tags.map_err(|why| Problem::Other(why.text))?;
    match tags.contains_key(pin) {
        true => Ok(pin.to_string()),
        false => other(format!("this nomi is release {pin}, which takes the first-party libraries at {pin}, and {} has no tag {pin}: the release was published without it; `nomi add {id}@<commit>` takes it at a commit, and `nomi add <directory>` from a checkout", id.repo)),
    }
}

/// The highest release among `tags`, in the line of `of` when it is given.
fn highest<'t>(tags: &'t Tags, of: Option<&str>) -> Option<&'t str> {
    let all = tags.keys().map(String::as_str);
    let all = all.filter(|x| !is_prerelease(x) && of.is_none_or(|of| line(x) == line(of)));
    all.max_by(|x, y| compare(x, y))
}

/// The highest release in the line of `version`, and the highest of all, each
/// `version` or later.
fn latest(tags: &Tags, version: &str) -> (String, String) {
    let or_later = |x: Option<&str>, least: &str| {
        let x = x.filter(|x| compare(x, least).is_ge());
        x.unwrap_or(least).to_string()
    };
    let in_line = or_later(highest(tags, Some(version)), version);
    let newest = or_later(highest(tags, None), &in_line);
    (in_line, newest)
}

fn tags_to_compare<'f>(fetcher: &'f mut Fetcher, repo: &str) -> Result<&'f Tags, Problem> {
    let tags = fetcher.remote.tags(repo);
    tags.map_err(|why| {
        Problem::Other(format!(
            "finding the latest version of {repo}: {}",
            why.text
        ))
    })
}

/// The version that an update takes `id`'s repository at from `version`.
fn newest(fetcher: &mut Fetcher, id: &Id, version: &str) -> Result<String, Problem> {
    match fetcher.pinned(&id.repo) {
        Some(pin) => pinned(fetcher, id, pin),
        None => Ok(latest(tags_to_compare(fetcher, &id.repo)?, version).0),
    }
}

/// Names the package in the directory `dir`, a path from the session's own, in
/// the manifest at `root`, and fetches what the project then needs. An entry of
/// that name that names a repository keeps it.
pub fn add_directory(
    root: &Path,
    name: Option<&str>,
    dir: &str,
    session: &Session,
) -> Result<Added, Problem> {
    let path = paths::below(&absolute(&session.here), dir);
    if !path.is_dir() {
        return other(format!("{dir} is not a directory"));
    }
    if is_same(&path, root) {
        return other(format!("{dir} is this project's own directory"));
    }
    let Some(theirs) = Needs::load(&path, &session.settings)? else {
        return other(format!(
            "{dir} has no nomi.toml, so it is not a Nomi package"
        ));
    };
    let mut entry = Requirement {
        name: name.map_or(theirs.name, String::from),
        dir: written(&from_to(root, &path)),
        ..Requirement::default()
    };
    let mut edits = Edits::default();
    let mut act = || {
        edits.edit(root, session, |entries| {
            let same = entries.iter().find(|x| x.name == entry.name);
            if let Some(same) = same.filter(|x| !x.id.is_empty()) {
                (entry.id, entry.version) = (same.id.clone(), same.version.clone());
            }
            put(entries, entry.clone())
        })?;
        Fetcher::new(root, true, session)?.fetch()?;
        Ok(())
    };
    let done = act();
    edits.or_undo(done)?;
    Ok(Added {
        name: entry.name,
        release: Release {
            id: entry.id,
            version: entry.version,
        },
        dir: Some(entry.dir),
        is_held: false,
        is_pinned: false,
        moved: Vec::new(),
        moved_in: Vec::new(),
    })
}

/// A directory as an entry writes it, which does not read as a repository.
pub(crate) fn written(dir: &str) -> String {
    let is_plain = dir != "." && dir != ".." && !dir.starts_with("../") && !dir.starts_with('/');
    match is_plain {
        true => format!("./{dir}"),
        false => dir.to_string(),
    }
}

/// Takes the entry called `name` out of the manifest at `root`, and what only
/// it needed out of `nomi.lock`.
pub fn remove(root: &Path, name: &str, session: &Session) -> Result<Removed, Problem> {
    let mut edits = Edits::default();
    let mut act = || {
        let mut taken = None;
        edits.edit(root, session, |entries| {
            let at = entries.iter().position(|x| x.name == name);
            let at = at.ok_or_else(|| format!("nomi.toml has no dependency {name}"))?;
            taken = Some(entries.remove(at));
            Ok(())
        })?;
        let mut fetcher = Fetcher::new(root, true, session)?;
        let graph = fetcher.fetch()?;
        let is_needed = |x: &Id| graph.as_ref().is_some_and(|graph| graph.find(x).is_some());
        let unneeded = fetcher.lock.iter().filter(|x| !is_needed(&x.id));
        Ok(Removed {
            entry: taken.unwrap_or_default(),
            unneeded: unneeded
                .map(|x| Release {
                    id: x.id.clone(),
                    version: x.version.clone(),
                })
                .collect(),
        })
    };
    let done = act();
    edits.or_undo(done)
}

/// Moves the entry called `only`, or every one of the project and of the
/// members of its workspace, to the latest release of its line, with the other
/// entries of its repository. With no name it raises what only a dependency
/// names too, in `nomi.lock`.
pub fn update(root: &Path, only: Option<&str>, session: &Session) -> Result<Updated, Problem> {
    let mut fetcher = Fetcher::new(root, true, session)?;
    let workspace = fetcher.workspace.clone().filter(|_| only.is_none());
    let edited = workspace.map_or_else(|| vec![root.to_path_buf()], |x| x.members);
    let mut each = Vec::new();
    for dir in &edited {
        each.push((dir, needed(dir, session)?.dependencies));
    }
    let own: Vec<_> = each.iter().flat_map(|x| x.1.clone()).collect();
    let all = match only {
        Some(_) => fetcher.requirements(&own)?,
        None => own.clone(),
    };
    let mut out = Updated::default();
    let mut repos = BTreeMap::new();
    let mut is_found = only.is_none();
    for x in own
        .iter()
        .filter(|x| only.is_none_or(|only| x.name == only))
    {
        is_found = true;
        if !is_fetched(x) {
            if only.is_some() {
                let (name, dir) = (&x.name, &x.dir);
                return other(format!(
                    "{name} is the directory {dir}, which has no releases to update to"
                ));
            }
        } else if is_commit(&x.version) {
            out.at_commit.push(x.clone());
        } else {
            repos.entry(&x.id.repo).or_insert(x);
        }
    }
    if !is_found {
        let only = only.unwrap_or_default();
        return other(format!("nomi.toml has no dependency {only}"));
    }
    let taken = versions(&all);
    let mut to = BTreeMap::new();
    for (repo, entry) in repos {
        let from = taken.get(repo).map_or("", String::as_str);
        let version = newest(&mut fetcher, &entry.id, from)?;
        if fetcher.pinned(repo).is_none() {
            let (_, newest) = latest(tags_to_compare(&mut fetcher, repo)?, &version);
            if line(&newest) != line(&version) {
                let mut entry = entry.clone();
                entry.version.clone_from(&version);
                out.later.push(Later { entry, newest });
            }
        }
        to.insert(repo.clone(), version);
    }
    let mut edits = Edits::default();
    let mut act = || {
        for (dir, entries) in &mut each {
            if !move_to(entries, &to).is_empty() {
                edits.edit(dir, session, |entries| {
                    move_to(entries, &to);
                    Ok(())
                })?;
            }
        }
        if only.is_none() {
            out.raised = raise(&mut fetcher, &versions(&own))?;
        }
        let graph = fetcher.fetch()?;
        Ok(fetcher.changes(graph.as_ref()))
    };
    let done = act();
    out.changes = edits.or_undo(done)?;
    out.entries = entries_to(root, &out.changes, session);
    Ok(out)
}

/// Raises each repository that only a dependency names to the latest release of
/// its line, until none rises. `named` are those that a manifest of the project
/// names.
fn raise(fetcher: &mut Fetcher, named: &BTreeMap<String, String>) -> Result<Vec<String>, Problem> {
    let mut raised = Vec::new();
    loop {
        let graph = fetcher.graph(true)?.unwrap_or_default();
        let mut rose = false;
        let mut reached = Vec::new();
        for x in &graph.dependencies {
            let Release { id, version } = &x.release;
            let is_other = x.is_local || id.is_empty() || is_commit(version);
            if is_other || named.contains_key(&id.repo) || reached.contains(&&id.repo) {
                continue;
            }
            reached.push(&id.repo);
            let now = newest(fetcher, id, version)?;
            if compare(&now, version).is_gt() {
                fetcher.from.insert(id.repo.clone(), now);
                raised.push(id.repo.clone());
                rose = true;
            }
        }
        if !rose {
            raised.sort();
            raised.dedup();
            return Ok(raised);
        }
    }
}

/// The names of the entries at `root` that lead to a package of `changes`. A
/// project that does not load has none.
fn entries_to(root: &Path, changes: &[Change], session: &Session) -> Vec<String> {
    let load = || Fetcher::new(root, false, session)?.graph(false);
    let graph: Graph = load().ok().flatten().unwrap_or_default();
    let found = changes.iter().filter_map(|x| graph.find(&x.id));
    let found = found.filter(|x| x.manifest.is_some());
    let mut out: Vec<String> = found.flat_map(|x| graph.through(&x.key)).collect();
    out.sort();
    out.dedup();
    out
}

/// The repositories of the build that have a later release, by name. It writes
/// nothing but the cache, and asks each host anew. The compiler's own
/// repository is one of them.
pub fn outdated(root: &Path, session: &Session) -> Result<Vec<Behind>, Problem> {
    let mut fetcher = Fetcher::new(root, false, session)?;
    let graph = fetcher.graph(true)?.unwrap_or_default();
    let mut all = Vec::<Behind>::new();
    for x in &graph.dependencies {
        let Release { id, version } = &x.release;
        if x.is_local || id.is_empty() || is_commit(version) {
            continue;
        }
        let at = all.iter().position(|x| x.repo == id.repo);
        let at = at.unwrap_or_else(|| {
            all.push(Behind {
                repo: id.repo.clone(),
                version: version.clone(),
                in_line: String::new(),
                newest: String::new(),
                via: Vec::new(),
            });
            all.len() - 1
        });
        let is_it = |x: &Dependency| x.is_direct && x.release.id.repo == id.repo;
        let is_named = graph.dependencies.iter().any(is_it);
        if !x.via.is_empty() && !is_named && !all[at].via.contains(&x.via) {
            all[at].via.push(x.via.clone());
        }
    }
    for x in &mut all {
        let tags = tags_to_compare(&mut fetcher, &x.repo)?;
        (x.in_line, x.newest) = latest(tags, &x.version);
    }
    all.retain(|x| x.newest != x.version);
    all.sort_by(|x, y| x.repo.cmp(&y.repo));
    Ok(all)
}
