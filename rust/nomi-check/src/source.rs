//! The program's parsed files.
//!
//! A [`Sources`] is made once and then only read. Every table the checker
//! fills names syntax by a file and a node's id, and a stage that needs the
//! syntax itself walks the tree here.

use std::collections::HashMap;
use std::sync::Arc;

use nomi_syntax::ast::Node;
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;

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
    /// The module's last segment, which names the module in its own file.
    pub fn short_name(&self) -> &str {
        self.module.rsplit('/').next().unwrap_or_default()
    }
}

/// What a package's manifest says of it.
#[derive(Clone, Default)]
pub struct Package {
    /// The name a message gives the package.
    pub name: Box<str>,
    pub locales: Locales,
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
    /// The names in each catalog: the translations of a file for a locale.
    catalogs: HashMap<(FileId, Box<str>), Vec<Box<str>>>,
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

    /// Says what the manifest of the package that [`Sources::add`] was given
    /// as `package` holds.
    pub fn describe(&mut self, package: &str, manifest: Package) {
        self.packages.insert(package.into(), manifest);
    }

    /// Adds the catalog of `file` for `locale`, with an entry for each of
    /// `names`.
    pub fn add_catalog(&mut self, file: FileId, locale: &str, names: Vec<Box<str>>) {
        self.catalogs.insert((file, locale.into()), names);
    }

    /// What is known of the package `file` is in.
    pub fn package(&self, file: FileId) -> Option<&Package> {
        self.packages.get(&self[file].package)
    }

    pub(crate) fn catalog(&self, file: FileId, locale: &str) -> Option<&[Box<str>]> {
        let names = self.catalogs.get(&(file, locale.into()));
        names.map(|x| &x[..])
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
