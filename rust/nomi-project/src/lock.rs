//! `nomi.lock`: a line for each package the project fetches, `<repository>
//! <directory> <version> <commit> <hash>`, with `direct` after it for one
//! that the project's own manifest names.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use nomi_text::quote::quote;

use crate::paths::slashed;
use crate::problem::Problem;
use crate::version::{self, compare, is_commit, is_hex, Id, Release};

/// The file beside the manifest, or at the workspace's root.
pub const FILE: &str = "nomi.lock";

/// The word that stands for the version of a package taken at a commit.
const AT_COMMIT: &str = "commit";

#[derive(Clone, Debug, PartialEq)]
pub struct Locked {
    pub id: Id,
    /// A tag, or the commit for a package taken at one.
    pub version: String,
    /// The commit that the tag named.
    pub commit: String,
    /// The hash of its files, `sha256:` and 64 digits.
    pub hash: String,
    pub direct: bool,
}

/// Reads the lock in `dir`, which holds nothing when there is none.
pub(crate) fn load(dir: &Path) -> Result<Vec<Locked>, Problem> {
    let path = dir.join(FILE);
    let text = match fs::read(&path) {
        Ok(text) => text,
        Err(why) if why.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(why) => return Err(Problem::Other(format!("read {}: {why}", slashed(&path)))),
    };
    parse(&String::from_utf8_lossy(&text)).map_err(|(line, message)| Problem::Manifest {
        path,
        line: Some(line),
        message,
    })
}

const HEADER: &str = "\
# nomi.lock locks each package this project fetches: its repository, its
# directory there (. for the root), the tag (or `commit` for a package taken
# at a commit), the commit and the hash of its files. nomi fetch, add,
# remove and update write it; commit it.
";

/// The text of a lock that holds `packages`.
pub(crate) fn write(mut packages: Vec<Locked>) -> String {
    packages.sort_by(|x, y| x.id.cmp(&y.id));
    let mut out = HEADER.to_string();
    for x in &packages {
        let subdir = Some(&*x.id.subdir).filter(|x| !x.is_empty());
        let version = if is_commit(&x.version) {
            AT_COMMIT
        } else {
            &x.version
        };
        let (repo, subdir) = (&x.id.repo, subdir.unwrap_or("."));
        let direct = if x.direct { " direct" } else { "" };
        let (commit, hash) = (&x.commit, &x.hash);
        out.push_str(&format!(
            "{repo} {subdir} {version} {commit} {hash}{direct}\n"
        ));
    }
    out
}

/// What `lock` holds of `package`, at the version that it has.
pub(crate) fn find<'l>(lock: &'l [Locked], package: &Release) -> Option<&'l Locked> {
    let is_it = |x: &&Locked| x.id == package.id && x.version == package.version;
    lock.iter().find(is_it)
}

/// What to say of a package that the lock does not have.
pub(crate) fn no_entry(package: &Release, running: Option<&str>) -> String {
    let why = match version::pinned(running, &package.id.repo) {
        Some(running) if running == package.version => format!(
            ": this nomi is release {running}, and takes the first-party libraries at that version"
        ),
        _ => String::new(),
    };
    format!("nomi.lock has no entry for package {package}{why}; run `nomi fetch` to add it")
}

impl Locked {
    /// Holds a copy of the package to the lock: the hash of its files, and
    /// the commit that its version named. A copy that is `new` is not in the
    /// cache yet.
    pub(crate) fn verify(&self, hash: &str, commit: &str, new: bool) -> Result<(), String> {
        let package = Release {
            id: self.id.clone(),
            version: self.version.clone(),
        };
        let so = match new {
            true => "So the repository's tag, the host or nomi.lock has been changed. Nothing was installed",
            false => "These files are in the package cache, so the cache or nomi.lock has been changed",
        };
        if hash != self.hash {
            return Err(format!("verifying {package}: checksum mismatch\n\tfiles:     {hash}\n\tnomi.lock: {}\n\nSECURITY ERROR\nThe files do not match the hash nomi.lock records for them. {so}", self.hash));
        }
        if commit != self.commit {
            return Err(format!("verifying {package}: tag {} names commit {commit}, and nomi.lock records {}\n\nSECURITY ERROR\nThe tag has moved since nomi.lock was written. {so}", self.version, self.commit));
        }
        Ok(())
    }
}

/// The version that `lock` has each repository at.
pub(crate) fn versions(lock: &[Locked], running: Option<&str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::<String, String>::new();
    for locked in lock {
        let version = version::taken(running, &locked.id.repo, &locked.version);
        let held = out.entry(locked.id.repo.clone()).or_default();
        if is_commit(version) || compare(version, held).is_gt() {
            *held = version.to_string();
        }
    }
    out.retain(|_, version| !version.is_empty());
    out
}

fn parse(text: &str) -> Result<Vec<Locked>, (u32, String)> {
    let mut out: Vec<Locked> = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let refused = |why| (i as u32 + 1, why);
        let made = package(line).map_err(refused)?;
        if out.iter().any(|x| x.id == made.id) {
            return Err(refused(format!("{} is listed twice", made.id)));
        }
        out.push(made);
    }
    Ok(out)
}

fn package(line: &str) -> Result<Locked, String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let (words, direct) = match words[..] {
        [ref words @ .., "direct"] if words.len() == 5 => (words, true),
        ref words => (words, false),
    };
    let &[repo, subdir, version, commit, hash] = words else {
        let line = quote(line.as_bytes());
        return Err(format!("a line is a repository, its subdir or ., a version, a commit, a sha256: hash and `direct` or nothing: {line}"));
    };
    let subdir = if subdir == "." { "" } else { subdir };
    let problem = version::repo_problem(repo);
    let subdir_problem = || version::subdir_problem(subdir).filter(|_| !subdir.is_empty());
    if let Some(problem) = problem.or_else(subdir_problem) {
        return Err(problem);
    }
    let id = Id {
        repo: repo.to_string(),
        subdir: subdir.to_string(),
    };
    let quoted = |x: &str| quote(x.as_bytes());
    let at_commit = version == AT_COMMIT;
    if at_commit && !is_commit(commit) {
        let commit = quoted(commit);
        return Err(format!(
            "{id} at a commit: {commit} is not a commit's 40 hex digits"
        ));
    }
    if !at_commit && !version::is_version(version) {
        return Err(format!("{id}: {} is not a version", quoted(version)));
    }
    if !is_hex(commit, 40) && !is_hex(commit, 64) {
        let commit = quoted(commit);
        return Err(format!("{id} {version}: {commit} is not a commit"));
    }
    if !hash.strip_prefix("sha256:").is_some_and(|x| is_hex(x, 64)) {
        let hash = quoted(hash);
        return Err(format!("{id} {version}: {hash} is not a sha256: hash"));
    }
    Ok(Locked {
        id,
        version: if at_commit { commit } else { version }.to_string(),
        commit: commit.to_string(),
        hash: hash.to_string(),
        direct,
    })
}
