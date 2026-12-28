//! The program's parsed files.
//!
//! A [`Sources`] is made once and then only read. Every table the checker
//! fills names syntax by a file and a node's id, and a stage that needs the
//! syntax itself walks the tree here.

use std::collections::HashMap;
use std::sync::Arc;

use nomi_phrase::Catalog;
use nomi_syntax::ast::{Head, Node, NodeKind};
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::token::Pos;

use crate::arena::{Arena, FileId};
use crate::diagnostic::Missing;

/// A module's file.
pub struct Source {
    /// The module's key, `std/jobs/testing`: its path from the package's
    /// root with the package's name before it.
    pub module: Box<str>,
    /// The package the module belongs to. The program's own has no name here:
    /// [`Sources::describe`] gives the one its messages say.
    pub package: Box<str>,
    pub text: Box<str>,
    pub tree: Vec<Node>,
}

impl Source {
    /// The text that the expression `node` was read from, on one line.
    pub(crate) fn written(&self, node: &Node) -> String {
        let mut out = String::new();
        let (start, end) = (starts_at(node), node.head.span.end);
        let lines = self.text.split_inclusive('\n').enumerate();
        for (i, line) in lines.skip(start.line.max(1) as usize - 1) {
            let at = i as u32 + 1;
            if at > end.line {
                break;
            }
            let from = match at == start.line {
                true => (start.col as usize).saturating_sub(1),
                false => 0,
            };
            let to = match at == end.line {
                true => (end.col as usize).saturating_sub(1),
                false => line.len(),
            };
            out.push_str(line.get(from..to).unwrap_or_default());
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The module's last segment, which names the module in its own file.
    pub fn short_name(&self) -> &str {
        self.module.rsplit('/').next().unwrap_or_default()
    }

    /// The file's own name, `testing.nomi`.
    pub fn file_name(&self) -> String {
        format!("{}.nomi", self.short_name())
    }
}

/// The files of a package, which an `embed` names. A path is from the
/// package's root, with `/` between its names, and the root is `.`.
pub trait Folder: Send + Sync {
    /// What the directory `path` holds, by name. None when `path` is none, or
    /// cannot be read.
    fn entries(&self, path: &str) -> Option<Vec<Entry>>;
    /// What the contents of the file `path` are, or why they cannot be read.
    fn stamp(&self, path: &str) -> Result<Stamp, String>;
    /// Where a program that runs reads the file `path` from.
    fn source(&self, path: &str) -> String;
}

pub struct Entry {
    pub name: Box<str>,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    /// A symbolic link, whatever it leads to.
    Link,
    Other,
}

pub struct Stamp {
    pub size: u64,
    /// The SHA-256 of the contents, in hex.
    pub sum: Box<str>,
}

/// What the caller knows of a package.
#[derive(Clone, Default)]
pub struct Package {
    /// The name a message gives the package.
    pub name: Box<str>,
    /// What its manifest says.
    pub locales: Locales,
    /// Absent when it has none, as a text that is on no disk.
    pub files: Option<Arc<dyn Folder>>,
}

/// The locales a package's phrases and nouns are read in.
#[derive(Clone)]
pub struct Locales {
    /// The one its declarations are written in.
    pub source: Box<str>,
    /// The English name of that one's language.
    pub language: Box<str>,
    /// The others, which each have a catalog for each file.
    pub listed: Vec<Locale>,
    /// Where the catalogs are, from the package's root.
    pub dir: Box<str>,
}

#[derive(Clone)]
pub struct Locale {
    pub tag: Box<str>,
    /// Whether a phrase may be left without a translation.
    pub partial: bool,
    /// The locales whose texts it shows where it has none, the nearest first.
    pub above: Vec<Box<str>>,
    /// Whether the language's nouns have a gender.
    pub gendered: bool,
}

impl Default for Locales {
    fn default() -> Self {
        Locales {
            source: "en".into(),
            language: "English".into(),
            listed: Vec::new(),
            dir: "locales".into(),
        }
    }
}

/// The files, which a clone shares: a program's own are added to a clone of
/// std's.
#[derive(Clone, Default)]
pub struct Sources {
    files: Arena<FileId, Arc<Source>>,
    modules: HashMap<Box<str>, FileId>,
    packages: HashMap<Box<str>, Package>,
    /// What the files of a package call the others, by the package.
    names: HashMap<Box<str>, HashMap<Box<str>, Box<str>>>,
    /// The translations of a file for a locale.
    catalogs: HashMap<(FileId, Box<str>), Arc<Catalog>>,
    /// The file a run starts at.
    pub entry: Option<FileId>,
}

impl Sources {
    /// Parses `text` and adds it as `module` of `package`.
    pub fn add(&mut self, package: &str, module: &str, text: &str) -> Result<FileId, Failure> {
        let tree = parse_file(&lex(text.as_bytes()))?.nodes;
        let id = self.files.push(Arc::new(Source {
            module: module.into(),
            package: package.into(),
            text: text.into(),
            tree,
        }));
        self.modules.insert(module.into(), id);
        Ok(id)
    }

    /// Says what the package that [`Sources::add`] was given as `package` is.
    pub fn describe(&mut self, package: &str, of: Package) {
        self.packages.insert(package.into(), of);
    }

    /// Says what the files of `package` import others by: the names that its
    /// manifest gives them, each with what [`Sources::add`] was given for the
    /// package it names. The files of one that nothing is said of call each
    /// package what `add` was given for it.
    pub fn name_packages(&mut self, package: &str, names: HashMap<Box<str>, Box<str>>) {
        self.names.insert(package.into(), names);
    }

    /// Adds `text`, the catalog of `file` for `locale`.
    pub fn add_catalog(&mut self, file: FileId, locale: &str, text: &str) {
        let catalog = Arc::new(Catalog::read(text));
        self.catalogs.insert((file, locale.into()), catalog);
    }

    /// What is known of the package `file` is in.
    pub fn package(&self, file: FileId) -> Option<&Package> {
        self.packages.get(&self[file].package)
    }

    pub(crate) fn catalog(&self, file: FileId, locale: &str) -> Option<&Catalog> {
        self.catalogs.get(&(file, locale.into())).map(|x| &**x)
    }

    pub fn ids(&self) -> impl Iterator<Item = FileId> {
        self.files.ids()
    }

    pub fn find(&self, module: &str) -> Option<FileId> {
        self.modules.get(module).copied()
    }

    /// The file `path` names in an import in `from`.
    pub fn import(&self, from: FileId, path: &[&str]) -> Option<FileId> {
        match self.reach(from, path) {
            Reached::File(file) => Some(file),
            _ => None,
        }
    }

    /// What `path` names in an import in `from`. A package's name alone is
    /// the file of that name at its root, or else the root.
    pub fn reach(&self, from: FileId, path: &[&str]) -> Reached {
        let own = &*self[from].package;
        let (package, below) = self.led(from, path);
        let lacks = match package {
            "std" => Missing::Std,
            _ if below.len() == path.len() => Missing::Program,
            _ if package == own => Missing::Own,
            _ => Missing::Dependency,
        };
        if !below.is_empty() {
            return self.below(package, below, lacks);
        }
        if package != own {
            let named = self.module(package, path);
            return named.map_or(Reached::Directory(Missing::Root), Reached::File);
        }
        match self.below(own, path, Missing::Program) {
            Reached::Nothing(lacks @ Missing::Program) => Reached::Directory(lacks),
            found => found,
        }
    }

    /// The package that `path`, of an import in `from`, leads into, and the
    /// path below its root. A first name that the package of `from` gives a
    /// package leads to that one, and any other path stays in its own.
    fn led<'p>(&self, from: FileId, path: &'p [&'p str]) -> (&str, &'p [&'p str]) {
        let own = &*self[from].package;
        let first = path.split_first();
        let led = first.and_then(|(name, below)| Some((self.named(own, name)?, below)));
        led.unwrap_or((own, path))
    }

    /// The package that the files of `package` call `name`. Those of std call
    /// none but std.
    fn named(&self, package: &str, name: &str) -> Option<&str> {
        if name == "std" || package == "std" {
            return (name == "std").then_some("std");
        }
        let own = self.packages.get_key_value(package);
        if let Some((own, _)) = own.filter(|x| &*x.1.name == name) {
            return Some(own);
        }
        match self.names.get(package) {
            Some(names) => names.get(name).map(|x| &**x),
            None => self.packages.get_key_value(name).map(|x| &**x.0),
        }
    }

    /// The file or the directory at `path` below the root of `package`, or
    /// `lacks`.
    fn below(&self, package: &str, path: &[&str], lacks: Missing) -> Reached {
        if let Some(file) = self.module(package, path) {
            return Reached::File(file);
        }
        match self.directory(package, path) {
            Some(Directory::Own) => Reached::Directory(lacks),
            Some(Directory::Package) => Reached::Nothing(Missing::Package),
            None => Reached::Nothing(lacks),
        }
    }

    /// The file at `path` below the root of `package`.
    fn module(&self, package: &str, path: &[&str]) -> Option<FileId> {
        let found = self.find(&key(package, path));
        found.filter(|x| &*self[*x].package == package)
    }

    /// The directory at `path` below the root of `package`: one on disk, or
    /// one that a file of the program is in.
    fn directory(&self, package: &str, path: &[&str]) -> Option<Directory> {
        if path.is_empty() {
            return Some(Directory::Own);
        }
        let folder = self.packages.get(package).and_then(|x| x.files.as_ref());
        if let Some(entries) = folder.and_then(|x| x.entries(&path.join("/"))) {
            let is_package = entries.iter().any(|x| &*x.name == "nomi.toml");
            return Some(match is_package {
                true => Directory::Package,
                false => Directory::Own,
            });
        }
        let key = key(package, path);
        let known = self.modules.iter().any(|(module, file)| {
            let below = module.strip_prefix(&key);
            below.is_some_and(|x| x.starts_with('/')) && &*self[*file].package == package
        });
        known.then_some(Directory::Own)
    }

    /// Whether `path`, of an import in `from`, is a directory's, beside a
    /// file of its name or not.
    pub(crate) fn is_directory(&self, from: FileId, path: &[&str]) -> bool {
        let (package, below) = self.led(from, path);
        self.directory(package, below) == Some(Directory::Own)
    }

    /// The directory above what `path` names in an import in `from` that is
    /// another package's root, from the root of the package the path leads
    /// into.
    pub(crate) fn passes(&self, from: FileId, path: &[&str]) -> Option<String> {
        let (package, below) = self.led(from, path);
        let mut above = (1..below.len()).map(|n| &below[..n]);
        let found = above.find(|x| self.directory(package, x) == Some(Directory::Package));
        found.map(|x| x.join("/"))
    }
}

/// Whose a directory is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Directory {
    Own,
    /// Another package's root.
    Package,
}

/// The key of the module at `path` below the root of `package`.
fn key(package: &str, path: &[&str]) -> String {
    let rest = path.join("/");
    match package {
        "" => rest,
        _ => format!("{package}/{rest}"),
    }
}

/// What the path of an import names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
    File(FileId),
    /// A directory with no file of its name beside it, and what an import
    /// that needs a file lacks.
    Directory(Missing),
    Nothing(Missing),
}

impl std::ops::Index<FileId> for Sources {
    type Output = Source;
    fn index(&self, id: FileId) -> &Source {
        &self.files[id]
    }
}

/// What a problem is said of: all of a node, or the token that starts at a
/// place, whose end is found when the problems are put in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Extent {
    pub start: Pos,
    pub end: Pos,
}

impl From<Pos> for Extent {
    fn from(start: Pos) -> Extent {
        let end = Pos::default();
        Extent { start, end }
    }
}

impl From<&Head> for Extent {
    fn from(head: &Head) -> Extent {
        Extent {
            start: head.pos,
            end: head.span.end,
        }
    }
}

impl From<&Node> for Extent {
    fn from(node: &Node) -> Extent {
        Extent {
            start: starts_at(node),
            end: node.head.span.end,
        }
    }
}

/// Where an expression's text starts. A node's own place may be further in,
/// as a binary expression's is at its operator.
pub(crate) fn starts_at(node: &Node) -> Pos {
    match &node.kind {
        NodeKind::Call(x) => starts_at(&x.func),
        NodeKind::Unwrap(x) => starts_at(&x.expr),
        NodeKind::Binary(x) => starts_at(&x.left),
        NodeKind::Is(x) => starts_at(&x.value),
        NodeKind::Ascription(x) => starts_at(&x.value),
        NodeKind::FieldAccess(x) => starts_at(&x.object),
        _ => node.head.pos,
    }
}
