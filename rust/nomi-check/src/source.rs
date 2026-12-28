//! The program's parsed files.
//!
//! A [`Sources`] is made once and then only read. Every table the checker
//! fills names syntax by a file and a node's id, and a stage that needs the
//! syntax itself walks the tree here.

use std::collections::HashMap;
use std::sync::Arc;

use nomi_locale::Data;
use nomi_phrase::Catalog;
use nomi_syntax::ast::{Head, Node, NodeKind, Spread};
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::token::Pos;

use crate::arena::{Arena, FileId};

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
        let text = self.between(starts_at(node), node.head.span.end);
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The text from `start` to `end`.
    pub(crate) fn between(&self, start: Pos, end: Pos) -> String {
        let mut out = String::new();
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
        out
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

/// A catalog, and the text it is read from.
struct Translations {
    catalog: Catalog,
    text: Box<str>,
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
    /// The translations of a file for a locale.
    catalogs: HashMap<(FileId, Box<str>), Arc<Translations>>,
    /// What is known of every locale.
    pub(crate) locale_data: Option<&'static Data>,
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

    /// The name of every file.
    pub(crate) fn modules(&self) -> impl Iterator<Item = &str> {
        self.modules.keys().map(|x| &**x)
    }

    /// Says what the package that [`Sources::add`] was given as `package` is.
    pub fn describe(&mut self, package: &str, of: Package) {
        self.packages.insert(package.into(), of);
    }

    /// Adds `text`, the catalog of `file` for `locale`.
    pub fn add_catalog(&mut self, file: FileId, locale: &str, text: &str) {
        let catalog = Arc::new(Translations {
            catalog: Catalog::read(text),
            text: text.into(),
        });
        self.catalogs.insert((file, locale.into()), catalog);
    }

    /// Gives what is known of every locale: its plural rules, and the genders
    /// and the cases of its nouns. What the texts of phrases, nouns and
    /// catalogs say is checked only with it.
    pub fn set_locale_data(&mut self, data: &'static Data) {
        self.locale_data = Some(data);
    }

    /// Whether `file` is one of the standard library's.
    pub fn is_std(&self, file: FileId) -> bool {
        &*self[file].package == "std"
    }

    /// What is known of the package `file` is in.
    pub fn package(&self, file: FileId) -> Option<&Package> {
        self.packages.get(&self[file].package)
    }

    pub(crate) fn catalog(&self, file: FileId, locale: &str) -> Option<&Catalog> {
        self.catalogs
            .get(&(file, locale.into()))
            .map(|x| &x.catalog)
    }

    /// The text of the catalog of `file` for `locale`.
    pub fn catalog_text(&self, file: FileId, locale: &str) -> Option<&str> {
        self.catalogs.get(&(file, locale.into())).map(|x| &*x.text)
    }

    /// Where the catalog of `file` for `locale` is, from the package's root.
    pub fn catalog_path(&self, file: FileId, locale: &str) -> String {
        let english = Locales::default();
        let locales = self.package(file).map_or(&english, |x| &x.locales);
        format!("{}/{locale}/{}.toml", locales.dir, self.in_package(file))
    }

    /// Where `file` is, from its package's root and without its extension.
    pub(crate) fn in_package(&self, file: FileId) -> &str {
        let file = &self[file];
        let inside = file.module.strip_prefix(&*file.package);
        inside.unwrap_or(&file.module).trim_start_matches('/')
    }

    pub fn ids(&self) -> impl Iterator<Item = FileId> {
        self.files.ids()
    }

    pub fn find(&self, module: &str) -> Option<FileId> {
        self.modules.get(module).copied()
    }

    /// The file `path` names in an import in `from`. A file of std names
    /// another by its path inside std.
    pub fn import(&self, from: FileId, path: &[&str]) -> Option<FileId> {
        let key = path.join("/");
        if &*self[from].package == "std" && path.first() != Some(&"std") {
            return self.find(&format!("std/{key}"));
        }
        self.find(&key)
    }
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

impl Extent {
    /// The name `name`, which starts at `pos`.
    pub(crate) fn of_name(pos: Pos, name: &str) -> Extent {
        Extent {
            start: pos,
            end: pos.right(name.len()),
        }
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

impl From<&Spread> for Extent {
    fn from(spread: &Spread) -> Extent {
        Extent {
            start: spread.pos,
            end: spread.head.head.span.end,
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

/// The place `count` columns before `pos` on its line.
pub(crate) fn before(pos: Pos, count: u32) -> Pos {
    Pos::new(pos.line, pos.col.saturating_sub(count))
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
