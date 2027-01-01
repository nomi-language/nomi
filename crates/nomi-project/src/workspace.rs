//! A workspace: several packages that are developed together under one
//! directory, whose `nomi-workspace.toml` names them, with one `nomi.lock`.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nomi_cache::disk::names;
use nomi_text::quote::quote;

use crate::layout::{self, Run};
use crate::manifest::{self, Manifest, Needs};
use crate::paths::{absolute, below, clean, from_to, is_same, slashed};
use crate::problem::{listed, Problem, Reached};
use crate::schema::{Document, WORKSPACE};
use crate::{lock, Settings};

/// The file at a workspace's root.
pub const FILE: &str = "nomi-workspace.toml";

/// The keys that the file may have.
pub fn keys() -> impl Iterator<Item = &'static str> {
    WORKSPACE.keys()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub root: PathBuf,
    /// The directory of each package, in order.
    pub members: Vec<PathBuf>,
    /// The entries for directories whose packages are on their own.
    pub exclude: Vec<String>,
}

impl Workspace {
    /// The workspace that the package at `root` is in, or that `root` is the
    /// root of. It is the one with the nearest file above, and a package under
    /// it that it does not name is a problem.
    pub fn of(root: &Path, settings: &Settings) -> Result<Option<Workspace>, Problem> {
        let root = absolute(root);
        let has = |x| root.join(x).is_file();
        if !has(manifest::FILE) && !has(FILE) {
            return Ok(None);
        }
        for dir in root.ancestors() {
            let path = dir.join(FILE);
            let text = match settings.text(&path) {
                Ok(text) => text,
                Err(why) if why.kind() == ErrorKind::NotFound || path.is_dir() => continue,
                // Above a directory that is not to be read, a package is on
                // its own.
                Err(_) => return Ok(None),
            };
            let found = Workspace::parse(&path, &text, Some(&root), settings)?;
            if dir == root || found.members.iter().any(|x| is_same(x, &root)) {
                found.refuse_lock()?;
                return Ok(Some(found));
            }
            let entry = from_to(dir, &root);
            if found.exclude.iter().any(|x| takes_in(x, &entry)) {
                return Ok(None);
            }
            return Err(Problem::Unlisted {
                manifest: root.join(manifest::FILE),
                workspace: path,
                entry,
            });
        }
        Ok(None)
    }

    /// The workspace whose root is `dir`, when it is one's.
    pub fn at(dir: &Path, settings: &Settings) -> Result<Option<Workspace>, Problem> {
        match dir.join(FILE).is_file() {
            true => Workspace::of(dir, settings),
            false => Ok(None),
        }
    }

    /// Refuses `dir` where it is the root of a workspace, which is no package,
    /// with the members, each as `shown` has it, and `instead`, what to do
    /// about it.
    pub fn refuse_root(
        dir: &Path,
        settings: &Settings,
        instead: &str,
        shown: &dyn Fn(&Path) -> String,
    ) -> Result<(), String> {
        let found = Workspace::at(dir, settings).map_err(|why| why.to_string())?;
        let Some(found) = found else {
            return Ok(());
        };
        let members = found.members_by(dir);
        let members: Vec<String> = members.iter().map(|x| shown(x)).collect();
        let (dir, members) = (shown(dir), listed(&members));
        Err(format!(
            "{dir} is a workspace's root, which is not a package; {instead}: {members}"
        ))
    }

    /// Adds the package's directory `entry` to the members that the file at
    /// `path` lists.
    pub fn add_member(path: &Path, entry: &str) -> Result<(), String> {
        let text = fs::read_to_string(path).map_err(|why| why.to_string())?;
        let text = Workspace::with_member(path, &text, entry)?;
        fs::write(path, text).map_err(|why| why.to_string())
    }

    /// `text`, the workspace's file at `path`, with the package's directory
    /// `entry` at the end of its members.
    pub fn with_member(path: &Path, text: &str, entry: &str) -> Result<String, String> {
        let doc = Document::read(path, text, &WORKSPACE).map_err(|why| why.to_string())?;
        let members = doc.texts(&["members"]).unwrap_or_default();
        let lines: Vec<&str> = text.split('\n').collect();
        let runs = layout::top(&lines);
        let is_it = |x: &&Run| x.key.as_ref().is_some_and(|x| x.names == ["members"]);
        let Some(run) = runs.iter().find(is_it) else {
            return Err("no line writes members".to_string());
        };
        let with = [&members[..], &[entry.to_string()]].concat();
        let made = layout::with_list(&lines, run, &members, &with);
        let whole = |x: &[&str]| x.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (before, after) = (&lines[..run.lines.start], &lines[run.lines.end..]);
        Ok([whole(before), made, whole(after)].concat().join("\n"))
    }

    /// Whether an entry of `exclude` names the directory `dir`, or one above
    /// it. The packages there are on their own.
    pub fn excludes(&self, dir: &Path) -> bool {
        let path = from_to(&self.root, dir);
        self.exclude.iter().any(|x| takes_in(x, &path))
    }

    /// The members' directories, each as the path that leads to it by `dir`,
    /// which names the root.
    pub fn members_by(&self, dir: &Path) -> Vec<PathBuf> {
        let members = self.members.iter();
        members
            .map(|x| below(dir, &from_to(&self.root, x)))
            .collect()
    }

    /// What is wrong with `text`, the workspace's file at `path`, as a package
    /// in it is refused for.
    pub fn problem(path: &Path, text: &str, settings: &Settings) -> Option<Problem> {
        let read = Workspace::parse(path, text, None, settings);
        read.and_then(|x| x.refuse_lock()).err()
    }

    /// The directory of the workspace that the package at `root` is excluded
    /// from, for one that [`Workspace::of`] has none for.
    pub fn excluding(root: &Path) -> Option<&Path> {
        root.ancestors().find(|x| x.join(FILE).is_file())
    }

    /// Reads `text`, which is the workspace's file at `path`. The manifest of
    /// each member is read too, but for the package at `main`, which the
    /// caller reads.
    pub fn parse(
        path: &Path,
        text: &str,
        main: Option<&Path>,
        settings: &Settings,
    ) -> Result<Workspace, Problem> {
        let doc = Document::read(path, text, &WORKSPACE)?;
        doc.refuse_unknown(&[])?;
        let members = doc.texts(&["members"]);
        let exclude = doc.texts(&["exclude"]).unwrap_or_default();
        let root = path.parent().unwrap_or(Path::new(""));
        let why = match &members {
            None => "a workspace needs members, the directories of its packages from here, such as members = [\"billing\", \"lib/*\"]",
            Some(x) if x.is_empty() => "members lists no package: write each member's directory from here, such as members = [\"billing\", \"lib/*\"]",
            Some(_) => "",
        };
        let members = members.unwrap_or_default();
        if !why.is_empty() {
            return Err(doc.at(&["members"], why.to_string()));
        }
        for (key, entries) in [("members", &members), ("exclude", &exclude)] {
            for (i, entry) in entries.iter().enumerate() {
                let why = if let Some(why) = entry_problem(entry) {
                    format!("{} {why}", quote(entry.as_bytes()))
                } else if entries[..i].contains(entry) {
                    format!("lists {entry} twice")
                } else {
                    continue;
                };
                return Err(doc.at_entry(&[key], entry, format!("{key}: {why}")));
            }
        }
        if root.join(manifest::FILE).is_file() {
            let why = "this directory holds a nomi.toml too: a workspace's root is not a package; move the package into a directory of its own and name it in members";
            return Err(doc.at(&["members"], why.to_string()));
        }
        let mut out = Workspace {
            root: root.to_path_buf(),
            members: Vec::new(),
            exclude,
        };
        out.find_members(&doc, &members, main, settings)?;
        out.check_exclude(&doc)?;
        Ok(out)
    }

    fn find_members(
        &mut self,
        doc: &Document,
        entries: &[String],
        main: Option<&Path>,
        settings: &Settings,
    ) -> Result<(), Problem> {
        let mut seen = HashSet::new();
        for entry in entries {
            let refused =
                |why: String| Err(doc.at_entry(&["members"], entry, format!("members: {why}")));
            let mut found = directories(&self.root, entry);
            found.retain(|x| x.join(manifest::FILE).is_file());
            if found.is_empty() && !entry.contains('*') {
                return refused(format!(
                    "{entry} holds no nomi.toml; a member is a package's directory"
                ));
            }
            for member in found {
                if member.join(FILE).is_file() {
                    let name = from_to(&self.root, &member);
                    return refused(format!("{name} holds a {FILE} of its own; a member is a package, and holds no workspace"));
                }
                if !main.is_some_and(|x| is_same(x, &member)) {
                    let read = Manifest::load(&member, settings);
                    read.map_err(|why| self.in_member(why, entry))?;
                }
                if seen.insert(member.clone()) {
                    self.members.push(member);
                }
            }
        }
        self.members.sort();
        Ok(())
    }

    /// `problem` of the manifest of a package that `entry` names.
    fn in_member(&self, mut problem: Problem, entry: &str) -> Problem {
        if let Problem::TooOld { package, .. } = &mut problem {
            package.push_str(" (a member of this workspace)");
            return problem;
        }
        Problem::Reached(Box::new(Reached {
            problem,
            fetched: None,
            by: self.root.join(FILE),
            entry: entry.to_string(),
            is_member: true,
            through: None,
        }))
    }

    fn check_exclude(&self, doc: &Document) -> Result<(), Problem> {
        for entry in &self.exclude {
            let why = if !entry.contains('*') && !self.root.join(entry).is_dir() {
                format!("{entry} is no directory")
            } else {
                let members = self.members.iter().map(|x| from_to(&self.root, x));
                let Some(member) = { members }.find(|x| takes_in(entry, x)) else {
                    continue;
                };
                format!("{entry} takes in {member}, which members names; a package is a member or excluded, not both")
            };
            return Err(doc.at_entry(&["exclude"], entry, format!("exclude: {why}")));
        }
        Ok(())
    }

    /// Refuses a member with a lock of its own.
    fn refuse_lock(&self) -> Result<(), Problem> {
        let locks = self.members.iter().map(|x| (x, x.join(lock::FILE)));
        let Some((member, lock)) = { locks }.find(|x| x.1.is_file()) else {
            return Ok(());
        };
        let (lock, root) = (slashed(&lock), slashed(&self.root));
        let member = from_to(&self.root, member);
        Err(Problem::Other(format!("{lock}: {member} is a member of the workspace at {root}, whose nomi.lock locks every member's packages; delete this nomi.lock, and `nomi fetch` writes the workspace's")))
    }
}

/// What is wrong with `entry` in `members` or `exclude`. A `*` is within one
/// name, so that no lookup goes through every directory below the root.
fn entry_problem(entry: &str) -> Option<&'static str> {
    let is_outside = matches!(entry, "" | "." | "..") || entry.starts_with("../");
    if is_outside || entry.starts_with('/') || entry.contains([':', '\\']) || clean(entry) != entry
    {
        return Some("is not a directory below the workspace's root: write a clean slash path from the root, such as billing or lib/sql/*");
    }
    if entry.contains(['?', '[', ']']) {
        return Some(
            "holds a pattern character other than `*`, which matches within one path segment",
        );
    }
    entry.contains("**").then_some(
        "holds `**`: `*` matches within one path segment, and an entry matches no more segments than it writes",
    )
}

/// The directories under `root` that `entry` of its workspace's file names, in
/// order: the path of each from there, and the name of the package that it
/// has.
pub fn named(root: &Path, entry: &str, settings: &Settings) -> Vec<(String, Option<String>)> {
    let name = |x: &Path| {
        let needs = Needs::load(x, settings).ok().flatten()?;
        Some(needs.name).filter(|x| !x.is_empty())
    };
    let all = directories(root, entry).into_iter();
    all.map(|x| (from_to(root, &x), name(&x))).collect()
}

/// The directories under `root` that `entry` names, in order.
fn directories(root: &Path, entry: &str) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    for part in entry.split('/') {
        let below = |dir: PathBuf| -> Vec<PathBuf> {
            if !part.contains('*') {
                return vec![dir.join(part)];
            }
            let mut names = names(&dir).unwrap_or_default();
            names.retain(|x| matches(part, &x.0));
            names.into_iter().map(|x| dir.join(x.0)).collect()
        };
        found = found.into_iter().flat_map(below).collect();
    }
    found.retain(|x| x.is_dir());
    found.sort();
    found
}

/// Whether `name` is what `pattern` writes, where a `*` is any text.
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => name.strip_prefix(start).is_some_and(|name| {
            let ends = name.char_indices().map(|x| x.0).chain([name.len()]);
            { ends }.any(|at| matches(rest, &name[at..]))
        }),
    }
}

/// Whether the entry names the directory `path`, or one above it.
fn takes_in(entry: &str, path: &str) -> bool {
    let mut names = path.split('/');
    { entry.split('/') }.all(|x| names.next().is_some_and(|name| matches(x, name)))
}
