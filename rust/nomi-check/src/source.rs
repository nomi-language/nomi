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
    pub text: Box<str>,
    pub tree: Vec<Node>,
}

impl Source {
    /// The package the module belongs to. A module without a `/` is the
    /// program's own, whose package has no name here.
    pub fn package(&self) -> &str {
        self.module
            .split_once('/')
            .map_or("", |(package, _)| package)
    }

    /// The module's last segment, which names the module in its own file.
    pub fn short_name(&self) -> &str {
        self.module.rsplit('/').next().unwrap_or_default()
    }
}

/// The files, which a clone shares: a program's own are added to a clone of
/// std's.
#[derive(Clone, Default)]
pub struct Sources {
    files: Arena<FileId, Arc<Source>>,
    modules: HashMap<Box<str>, FileId>,
}

impl Sources {
    /// Parses `text` and adds it as `module`.
    pub fn add(&mut self, module: &str, text: &str) -> Result<FileId, Failure> {
        let tree = parse_file(&lex(text.as_bytes()))?.nodes;
        let id = self.files.push(Arc::new(Source {
            module: module.into(),
            text: text.into(),
            tree,
        }));
        self.modules.insert(module.into(), id);
        Ok(id)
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
        if self[from].package() == "std" && path.first() != Some(&"std") {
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
