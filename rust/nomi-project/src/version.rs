//! What a requirement names a package by: a repository, a directory in it,
//! and a tag or a commit.

use std::cmp::Ordering;
use std::fmt;

use nomi_text::quote::quote;

/// The compiler's own repository, whose `lib/` shares the compiler's tags.
pub(crate) const COMPILER: &str = "github.com/nomi-language/nomi";

/// Where a fetched package is: its repository, `host/path`, and its directory
/// there, empty for the root.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id {
    pub repo: String,
    pub subdir: String,
}

impl Id {
    /// Whether it names no repository, as an entry with only a `dir` does.
    pub fn is_empty(&self) -> bool {
        self.repo.is_empty()
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &*self.subdir {
            "" => write!(f, "{}", self.repo),
            subdir => write!(f, "{}/{subdir}", self.repo),
        }
    }
}

/// A package at a version, which is a tag, `v1.2.3`, or the 40 digits of a
/// commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub id: Id,
    pub version: String,
}

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.id, self.version)
    }
}

/// The version a build takes `repo` at whatever tag is named, when there is
/// one: a released nomi takes its own repository at its own release.
pub(crate) fn pinned<'a>(running: Option<&'a str>, repo: &str) -> Option<&'a str> {
    running.filter(|_| repo == COMPILER)
}

/// The version a build takes `repo` at when a requirement or `nomi.lock`
/// names `version`.
pub(crate) fn taken<'a>(running: Option<&'a str>, repo: &str, version: &'a str) -> &'a str {
    match pinned(running, repo) {
        Some(running) if !is_commit(version) => running,
        _ => version,
    }
}

/// Whether the running nomi is a release older than `needs`.
pub(crate) fn is_too_old(running: Option<&str>, needs: &str) -> bool {
    running.is_some_and(|x| is_version(needs) && compare(x, needs) == Ordering::Less)
}

/// A tag's parts, in the order that compares two.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Tag<'a> {
    numbers: [Digits<'a>; 3],
    /// A release comes after what leads up to it.
    release: bool,
    before: Vec<Word<'a>>,
}

/// A number with no zero before it, which compares by its length first.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Digits<'a>(usize, &'a str);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Word<'a> {
    Number(Digits<'a>),
    Text(&'a str),
}

fn digits(text: &str) -> Option<Digits<'_>> {
    let number = !text.is_empty() && text.bytes().all(|x| x.is_ascii_digit());
    let short = text == "0" || !text.starts_with('0');
    (number && short).then_some(Digits(text.len(), text))
}

/// The parts of `v1.2.3` or `v1.2.3-rc.1`, or None for another text.
fn tag(text: &str) -> Option<Tag<'_>> {
    let rest = text.strip_prefix('v')?;
    let (numbers, before) = match rest.split_once('-') {
        Some((numbers, before)) => (numbers, Some(before)),
        None => (rest, None),
    };
    let numbers: Option<Vec<_>> = numbers.split('.').map(digits).collect();
    let word = |x| match () {
        () if str::bytes(x).all(|b| b.is_ascii_digit()) => digits(x).map(Word::Number),
        () => x
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            .then_some(Word::Text(x)),
    };
    let words = before.map(|x| x.split('.').map(word).collect::<Option<_>>());
    Some(Tag {
        numbers: numbers?.try_into().ok()?,
        release: words.is_none(),
        before: words.unwrap_or(Some(Vec::new()))?,
    })
}

/// Whether a tag of a repository can be `text`.
pub fn is_version(text: &str) -> bool {
    tag(text).is_some()
}

/// The whole version that a shorter or a longer text, `v1`, `v1.2` or
/// `v1.2.3+more`, stands for. None for a whole one, and for another text.
pub(crate) fn whole(text: &str) -> Option<String> {
    let word = |x: &str| {
        let plain = |x: u8| x.is_ascii_alphanumeric() || x == b'-';
        !x.is_empty() && x.bytes().all(plain)
    };
    let whole = match text.split_once('+') {
        Some((version, build)) if build.split('.').all(word) => version.to_string(),
        Some(_) => return None,
        None if text.contains('-') => return None,
        None => match text.split('.').count() {
            1 => format!("{text}.0.0"),
            2 => format!("{text}.0"),
            _ => return None,
        },
    };
    is_version(&whole).then_some(whole)
}

/// Whether the tag comes before a release.
pub(crate) fn is_prerelease(text: &str) -> bool {
    tag(text).is_some_and(|x| !x.release)
}

/// The order of two versions. A commit, and no version, comes before each
/// tag.
pub(crate) fn compare(a: &str, b: &str) -> Ordering {
    tag(a).cmp(&tag(b))
}

/// Whether `text` is a commit as a manifest writes it: all of its 40 digits
/// in base 16, with no capital.
pub fn is_commit(text: &str) -> bool {
    is_hex(text, 40)
}

pub(crate) fn is_hex(text: &str, count: usize) -> bool {
    text.len() == count && text.bytes().all(|x| matches!(x, b'0'..=b'9' | b'a'..=b'f'))
}

/// What is wrong with `text` as a commit.
pub(crate) fn commit_problem(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    if is_commit(text) {
        return None;
    }
    if (4..40).contains(&text.len()) && is_hex(&lower, text.len()) {
        let text = quote(text.as_bytes());
        return Some(format!(
            "{text} is a short commit: write all 40 hex digits of it"
        ));
    }
    if is_commit(&lower) {
        return Some(format!("write the commit in lowercase, {lower}"));
    }
    let text = quote(text.as_bytes());
    Some(format!(
        "{text} is not a commit: a commit is its 40 hex digits"
    ))
}

/// The versions that can stand for `version`: those of its major version, of
/// its minor one below v1, and below v0.1 itself alone.
pub(crate) fn line(version: &str) -> &str {
    let release = version.split('-').next().unwrap_or_default();
    let mut dots = release.match_indices('.').map(|x| x.0);
    let (major, minor) = (dots.next(), dots.next());
    let up_to = |at: Option<usize>| &release[..at.unwrap_or(release.len())];
    match (up_to(major), up_to(minor)) {
        ("v0", "v0.0") => release,
        ("v0", minor) => minor,
        (major, _) => major,
    }
}

/// Which versions make a line where `version` is.
pub(crate) fn line_rule(version: &str) -> &'static str {
    match line(version).split('.').collect::<Vec<_>>()[..] {
        ["v0", _, _] => "below v0.1.0 each release is a line of its own",
        ["v0", _] => "below v1.0.0 each minor version is a line of its own",
        _ => "from v1.0.0 each major version is a line of its own",
    }
}

/// What is wrong with `repo` as a repository: it is `host/path`, with no
/// scheme and no `.git`.
pub(crate) fn repo_problem(repo: &str) -> Option<String> {
    let why = |why: &str| {
        let repo = quote(repo.as_bytes());
        Some(format!("{repo} is not a repository: {why}"))
    };
    if repo.contains("://") {
        return why("write it with no scheme, as host/path, such as github.com/owner/name");
    }
    let is_label = |x: &str| {
        !x.is_empty()
            && x.bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    };
    let (host, path) = repo.split_once('/').unwrap_or_default();
    if !host.contains('.') || !host.split('.').all(is_label) {
        return why("it is a host and a path, such as github.com/owner/name");
    }
    if let Some(problem) = path_problem(path) {
        return why(&problem);
    }
    if repo.ends_with(".git") {
        return why("leave out the .git");
    }
    None
}

/// What is wrong with `dir` as a directory inside a repository.
pub(crate) fn subdir_problem(dir: &str) -> Option<String> {
    let quoted = quote(dir.as_bytes());
    if dir.is_empty() || dir.starts_with('/') || dir == "." || crate::paths::clean(dir) != dir {
        return Some(format!(
            "{quoted} is not a directory in a repository: it is a clean slash path below the root, such as lib/sql"
        ));
    }
    let problem = path_problem(dir)?;
    Some(format!(
        "{quoted} is not a directory in a repository: {problem}"
    ))
}

fn path_problem(path: &str) -> Option<String> {
    let is_plain = |x: u8| x.is_ascii_alphanumeric() || b"._~-".contains(&x);
    path.split('/').find_map(|x| match x {
        "" | "." | ".." => Some("an element of the path is empty, `.` or `..`".to_string()),
        _ if x.bytes().all(is_plain) => None,
        _ => {
            let x = quote(x.as_bytes());
            Some(format!(
                "{x} holds a character other than letters, digits, `.`, `_`, `~` and `-`"
            ))
        }
    })
}
