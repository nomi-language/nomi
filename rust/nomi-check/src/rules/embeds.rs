//! The files an `embed` names, and what is wrong with a pattern of it
//! (internal/analysis, embed.go).
//!
//! A pattern names files from the package's root. One that names a directory
//! names every file under it but those whose names start with `.` or `_`,
//! which `all:` before it keeps. A directory with a `nomi.toml` is another
//! package. The caller says what a package holds
//! ([`Folder`](crate::source::Folder)).

use std::collections::BTreeMap;

use nomi_syntax::ast::{EmbedDecl, EmbedPattern, Node};
use nomi_syntax::token::Pos;

use crate::arena::FileId;
use crate::aside::Aside;
use crate::declare::Declaring;
use crate::diagnostic::Problem;
use crate::made::{Embedded, Given};
use crate::source::{Entry, EntryKind, Extent, Folder};

/// Why an `embed` holds nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unembedded {
    Pattern {
        text: Box<str>,
        bad: BadPattern,
    },
    /// The file is in no package the caller gave the files of.
    NoFolder {
        name: Box<str>,
    },
    /// A pattern that names nothing, whose base is there.
    NoMatch {
        text: Box<str>,
    },
    /// A pattern whose base does not exist. Only a build refuses it.
    NoBase {
        text: Box<str>,
        base: Box<str>,
    },
    /// A pattern that names files under another package's directory.
    UnderPackage {
        path: Box<str>,
    },
    /// `path`, which a pattern names or which is under what it names.
    Path {
        path: Box<str>,
        bad: BadPath,
    },
    /// A file that cannot be read, with what the system says.
    Contents {
        name: Box<str>,
        path: Box<str>,
        why: Box<str>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadPath {
    Unreadable,
    Link,
    Package,
    /// Neither a file nor a directory.
    Irregular,
    /// A directory with nothing to embed. `hides` says that it has files
    /// that are left out.
    Empty {
        hides: bool,
    },
}

impl Unembedded {
    pub(crate) fn message(&self) -> String {
        match self {
            Unembedded::Pattern { text, bad } => bad.message(text),
            Unembedded::NoFolder { name } => format!(
                "`embed {name}` has no directory to read files from: this file is not on disk or \
                 in a package"
            ),
            Unembedded::NoMatch { text } => {
                format!("the `embed` pattern `{text}` matches no file")
            }
            Unembedded::NoBase { text, base } => {
                format!("the `embed` pattern `{text}` matches no file: `{base}` does not exist")
            }
            Unembedded::UnderPackage { path } => format!(
                "cannot embed files under `{path}`: it is another package, with its own nomi.toml"
            ),
            Unembedded::Path { path, bad } => {
                let what = match bad {
                    BadPath::Unreadable => "it cannot be read",
                    BadPath::Link => "it is a symbolic link",
                    BadPath::Package => "it is another package, with its own nomi.toml",
                    BadPath::Irregular => "it is not a regular file",
                    BadPath::Empty { .. } => "it holds no file to embed",
                };
                format!("cannot embed `{path}`: {what}")
            }
            Unembedded::Contents { name, path, why } => {
                format!("`embed {name}` cannot read `{path}`: {why}")
            }
        }
    }

    pub(crate) fn hints(&self) -> Vec<String> {
        let hint = match self {
            Unembedded::Pattern { bad, .. } => bad.hint().map(str::to_string),
            Unembedded::NoMatch { .. } => {
                Some("a pattern names files from the package root, as an import path does".into())
            }
            Unembedded::NoBase { .. } => Some(
                "a build holds the files an `embed` names; make them before `nomi build` (`nomi \
                 run` and `nomi check` only warn)"
                    .into(),
            ),
            Unembedded::Path {
                bad: BadPath::Link, ..
            } => {
                Some("an `embed` holds regular files only; name the file the link points to".into())
            }
            Unembedded::Path {
                path,
                bad: BadPath::Empty { hides: true },
            } => Some(format!(
                "files whose names start with `.` or `_` are left out of a directory; write \
                 `all:{path}` to embed them too"
            )),
            _ => None,
        };
        hint.into_iter().collect()
    }
}

/// Why a pattern of an `embed` names no files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadPattern {
    Empty,
    FromTheSystemRoot,
    EndsWithSlash,
    Backslash,
    EmptyName,
    Here,
    Above,
    StarStar,
    EmptyClass(Box<str>),
    OpenClass,
    BadRange,
}

impl BadPattern {
    fn message(&self, text: &str) -> String {
        let what: &str = match self {
            BadPattern::Empty => return "an `embed` pattern after `all:` is empty".into(),
            BadPattern::FromTheSystemRoot => "starts with `/`",
            BadPattern::EndsWithSlash => "ends with `/`",
            BadPattern::Backslash => "holds `\\`",
            BadPattern::EmptyName => "has an empty name between two `/`",
            BadPattern::Here => "names `.`",
            BadPattern::Above => "names `..`",
            BadPattern::StarStar => "holds `**`",
            BadPattern::EmptyClass(class) => {
                &format!("is not a valid pattern: the class `{class}` is empty")
            }
            BadPattern::OpenClass => "is not a valid pattern: a `[` has no `]` to close its class",
            BadPattern::BadRange => {
                "is not a valid pattern: a `-` in a class does not join two characters into a \
                 range"
            }
        };
        format!("the `embed` pattern `{text}` {what}")
    }

    fn hint(&self) -> Option<&'static str> {
        Some(match self {
            BadPattern::FromTheSystemRoot => {
                "a pattern names files from the package root; remove the `/`"
            }
            BadPattern::EndsWithSlash => {
                "a directory's name embeds every file under it; remove the `/`"
            }
            BadPattern::Backslash => "names in a pattern are separated by `/` on every system",
            BadPattern::Here => "a pattern names files from the package root; leave out `./`",
            BadPattern::Above => {
                "an `embed` reads only files in its own package, named from the package root"
            }
            BadPattern::StarStar => {
                "a directory's name embeds every file under it: write the directory"
            }
            _ => return None,
        })
    }

    /// What is wrong with the pattern `text`, without its `all:`.
    fn of(text: &str) -> Option<BadPattern> {
        if text.is_empty() {
            return Some(BadPattern::Empty);
        }
        if text.starts_with('/') {
            return Some(BadPattern::FromTheSystemRoot);
        }
        if text.ends_with('/') {
            return Some(BadPattern::EndsWithSlash);
        }
        if text.contains('\\') {
            return Some(BadPattern::Backslash);
        }
        let bad = |name| match name {
            "" => Some(BadPattern::EmptyName),
            "." => Some(BadPattern::Here),
            ".." => Some(BadPattern::Above),
            _ => name.contains("**").then_some(BadPattern::StarStar),
        };
        text.split('/').find_map(bad).or_else(|| bad_class(text))
    }
}

/// What is wrong with the first `[…]` of `text` that is no class.
fn bad_class(text: &str) -> Option<BadPattern> {
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        let from = &rest[at..];
        let inner = from[1..].strip_prefix('^').unwrap_or(&from[1..]);
        if inner.starts_with(']') {
            let class = &from[..from.len() - inner.len() + 1];
            return Some(BadPattern::EmptyClass(class.into()));
        }
        let mut chars = inner.chars();
        loop {
            match chars.next() {
                None => return Some(BadPattern::OpenClass),
                Some(']') => break,
                Some('-') => return Some(BadPattern::BadRange),
                Some(_) if chars.as_str().starts_with('-') => {
                    chars.next();
                    match chars.next() {
                        None => return Some(BadPattern::OpenClass),
                        Some(']' | '-') => return Some(BadPattern::BadRange),
                        Some(_) => {}
                    }
                }
                Some(_) => {}
            }
        }
        rest = chars.as_str();
    }
    None
}

/// Finds the files of the `embed` that `node` is, or reports why it has
/// none.
pub(crate) fn embeds(declared: &mut Declaring<'_>, file: FileId, node: &Node, x: &EmbedDecl) {
    let name = || x.name.clone();
    let start = node.head.pos;
    let keyword = Pos {
        col: start.col + "embed".len() as u32,
        ..start
    };
    let mut wrong: Vec<((Pos, Pos), Unembedded)> = Vec::new();
    let source = &declared.sources[file];
    let folder = declared.sources.package(file).and_then(|x| x.files.clone());
    let mut found = BTreeMap::new();
    let (mut missing, mut absent) = (Vec::new(), Vec::new());
    match &folder {
        None => wrong.push(((start, keyword), Unembedded::NoFolder { name: name() })),
        Some(folder) => {
            let beside = source.module.rsplit_once('/').map(|x| x.0);
            let finder = Finder {
                folder: &**folder,
                beside,
            };
            for pattern in &x.patterns {
                let end = Pos {
                    col: pattern.pos.col + pattern.width,
                    ..pattern.pos
                };
                match finder.pattern(pattern) {
                    Ok(Matched::Files(files)) => {
                        found.extend(files.into_iter().map(|x| (x, ())));
                    }
                    Ok(Matched::Missing(base)) => {
                        absent.push((pattern, end, base.clone()));
                        missing.push(base);
                    }
                    Err(what) => wrong.push(((pattern.pos, end), what)),
                }
            }
        }
    }
    let mut files = Vec::new();
    if let Some(folder) = &folder {
        for (path, ()) in found {
            match folder.stamp(&path) {
                Ok(stamp) => files.push(Embedded {
                    source: folder.source(&path).into(),
                    path: path.into(),
                    size: stamp.size,
                    sum: stamp.sum,
                }),
                Err(why) => {
                    let (path, why) = (path.into(), why.into());
                    let name = name();
                    wrong.push(((start, keyword), Unembedded::Contents { name, path, why }));
                }
            }
        }
    }
    for (pattern, end, base) in absent {
        let what = Aside::NoBase {
            pattern: pattern.text.clone(),
            base,
            name: name(),
            some: !files.is_empty(),
        };
        let start = pattern.pos;
        let at = Extent { start, end };
        declared.program.aside(file, at, what, None, None);
    }
    missing.sort();
    missing.dedup();
    if let (true, Some(&decl)) = (
        wrong.is_empty(),
        declared.program.by_node.get(&(file, node.head.id)),
    ) {
        let given = Given::Embed { files, missing };
        declared.program.given.insert(decl, given);
    }
    for ((start, end), what) in wrong {
        declared.report_to(file, start, end, Problem::Unembedded(Box::new(what)));
    }
}

enum Matched {
    /// The paths from the package's root.
    Files(Vec<String>),
    /// Where the pattern starts, which does not exist.
    Missing(Box<str>),
}

struct Finder<'a> {
    folder: &'a dyn Folder,
    /// The directory of the declaring file, when that is not the root.
    beside: Option<&'a str>,
}

/// `name` in the directory `at`. The root is `.`.
fn within(at: &str, name: &str) -> String {
    match at {
        "." => name.into(),
        _ => format!("{at}/{name}"),
    }
}

impl Finder<'_> {
    fn pattern(&self, pattern: &EmbedPattern) -> Result<Matched, Unembedded> {
        let without = pattern.text.strip_prefix("all:");
        let (text, all) = (without.unwrap_or(&pattern.text), without.is_some());
        if let Some(bad) = BadPattern::of(text) {
            let text = text.into();
            return Err(Unembedded::Pattern { text, bad });
        }
        let mut at = vec![".".to_string()];
        let mut package = None;
        let mut names = text.split('/').peekable();
        while let Some(name) = names.next() {
            let whole = names.peek().is_none();
            let mut next = Vec::new();
            for dir in &at {
                for entry in self.folder.entries(dir).unwrap_or_default() {
                    if !fits(name, &entry.name) {
                        continue;
                    }
                    let path = within(dir, &entry.name);
                    let inside = entry.kind == EntryKind::Directory;
                    if !whole && inside && self.is_package(&path) {
                        package = Some(path);
                    } else if whole || inside {
                        next.push(path);
                    }
                }
            }
            at = next;
        }
        if !at.is_empty() {
            let mut out = Vec::new();
            for path in at {
                self.matched(&path, all, &mut out)?;
            }
            return Ok(Matched::Files(out));
        }
        if let Some(path) = package {
            return Err(Unembedded::UnderPackage { path: path.into() });
        }
        let fixed = text.split('/').take_while(|x| !x.contains(['*', '?', '[']));
        let base = fixed.collect::<Vec<_>>().join("/");
        let beside = self.beside.map(|x| within(x, &base));
        if base.is_empty() || self.exists(&base) || beside.is_some_and(|x| self.exists(&x)) {
            let text = pattern.text.clone();
            return Err(Unembedded::NoMatch { text });
        }
        Ok(Matched::Missing(base.into()))
    }

    fn entry(&self, path: &str) -> Option<Entry> {
        let (dir, name) = path.rsplit_once('/').unwrap_or((".", path));
        let mut entries = self.folder.entries(dir)?.into_iter();
        entries.find(|x| *x.name == *name)
    }

    fn exists(&self, path: &str) -> bool {
        self.entry(path).is_some()
    }

    fn is_package(&self, dir: &str) -> bool {
        let mut entries = self.folder.entries(dir).unwrap_or_default().into_iter();
        entries.any(|x| &*x.name == "nomi.toml" && x.kind != EntryKind::Directory)
    }

    /// Adds the files that `path`, which a pattern names, holds: itself, or
    /// those under it.
    fn matched(&self, path: &str, all: bool, out: &mut Vec<String>) -> Result<(), Unembedded> {
        let bad = |bad| {
            let path = path.into();
            Err(Unembedded::Path { path, bad })
        };
        match self.entry(path).map(|x| x.kind) {
            None => bad(BadPath::Unreadable),
            Some(EntryKind::Link) => bad(BadPath::Link),
            Some(EntryKind::Other) => bad(BadPath::Irregular),
            Some(EntryKind::File) => {
                out.push(path.into());
                Ok(())
            }
            Some(EntryKind::Directory) if self.is_package(path) => bad(BadPath::Package),
            Some(EntryKind::Directory) => {
                let before = out.len();
                let hides = self.under(path, all, out)?;
                match out.len() == before {
                    true => bad(BadPath::Empty { hides }),
                    false => Ok(()),
                }
            }
        }
    }

    /// Adds the files under `dir`, and says whether some were left out.
    fn under(&self, dir: &str, all: bool, out: &mut Vec<String>) -> Result<bool, Unembedded> {
        let bad = |path: &str, bad| {
            let path = path.into();
            Err(Unembedded::Path { path, bad })
        };
        let Some(entries) = self.folder.entries(dir) else {
            return bad(dir, BadPath::Unreadable);
        };
        let mut hides = false;
        for entry in entries {
            if !all && entry.name.starts_with(['.', '_']) {
                hides = true;
                continue;
            }
            let path = within(dir, &entry.name);
            match entry.kind {
                EntryKind::Link => return bad(&path, BadPath::Link),
                EntryKind::Other => return bad(&path, BadPath::Irregular),
                EntryKind::File => out.push(path),
                EntryKind::Directory if self.is_package(&path) => {}
                EntryKind::Directory => hides |= self.under(&path, all, out)?,
            }
        }
        Ok(hides)
    }
}

/// Whether `name` is one that `pattern` stands for: `*` is any characters,
/// `?` one, and `[a-z]` one of a class. The pattern is known to be right.
fn fits(pattern: &str, name: &str) -> bool {
    let mut chars = pattern.chars();
    let Some(first) = chars.next() else {
        return name.is_empty();
    };
    let rest = chars.as_str();
    if first == '*' {
        let ends = name.char_indices().map(|x| x.0).chain([name.len()]);
        return ends.into_iter().any(|x| fits(rest, &name[x..]));
    }
    let mut left = name.chars();
    let Some(c) = left.next() else {
        return false;
    };
    let (one, rest) = match first {
        '?' => (true, rest),
        '[' => {
            let Some((class, rest)) = rest.split_once(']') else {
                return false;
            };
            (is_in(class, c), rest)
        }
        _ => (first == c, rest),
    };
    one && fits(rest, left.as_str())
}

/// Whether `c` is in the class `a-z_`, or for `^a-z` is not.
fn is_in(class: &str, c: char) -> bool {
    let without = class.strip_prefix('^');
    let mut chars = without.unwrap_or(class).chars().peekable();
    let mut found = false;
    while let Some(low) = chars.next() {
        let mut high = low;
        if chars.next_if_eq(&'-').is_some() {
            high = chars.next().unwrap_or(low);
        }
        found |= (low..=high).contains(&c);
    }
    found != without.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_fits_its_pattern() {
        for (pattern, name, want) in [
            ("*.html", "a.html", true),
            ("*.html", "a.htm", false),
            ("a*b*c", "aXbYbc", true),
            ("?.txt", "é.txt", true),
            ("?.txt", ".txt", false),
            ("[a-c]x", "bx", true),
            ("[^a-c]x", "bx", false),
            ("[^a-c]x", "dx", true),
            ("*", "", true),
        ] {
            assert_eq!(fits(pattern, name), want, "{pattern} {name}");
        }
    }
}
