//! The Go checker's answers about a program, read from what
//! `TestCheckExport` (`vmhost`) writes, as the builder's input.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::json::parse;
use crate::records::read;
use source::{Source, Std, Text, Texts};

pub mod source;
pub mod tree;
pub mod world;

/// The directory of an export, and the repository it was made of.
pub struct Export {
    pub dir: PathBuf,
    root: PathBuf,
    pub std: &'static Std,
}

/// One program of it.
pub struct Program<'a> {
    pub id: String,
    pub source: &'a Source<'a>,
    /// The name of the file it starts in.
    entry: String,
    /// What an image has before the name of each of its files.
    prefix: &'static str,
}

impl Export {
    /// The one `NOMI_CHECK_CASES` names.
    pub fn named() -> Option<Export> {
        let dir = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from)?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let std = Std::new(dir.clone(), root.clone());
        let std = Box::leak(Box::new(std));
        Some(Export { dir, root, std })
    }

    /// Reads the program in `dir` for `then`, unless the Go builder did not
    /// lower it.
    pub fn read<T>(
        &self,
        dir: &Path,
        then: impl FnOnce(&Program) -> T,
    ) -> Result<Option<T>, String> {
        let manifest = read(&dir.join("manifest.json"))?;
        let manifest = parse(&manifest)?;
        if !manifest.flag("lowered") {
            return Ok(None);
        }
        let entry = manifest.text("entry").to_string();
        let texts;
        let own;
        let mut prefix = "";
        let source: &Source = match manifest.text("population") == "std" {
            true => self.std.module(&entry)?,
            false => {
                let mut files = HashMap::new();
                for f in manifest.list("files") {
                    let name = f.text("name");
                    let kept = dir.join("src").join(name);
                    let path = match kept.exists() {
                        true => kept,
                        // One of the repository's.
                        false => {
                            prefix = ROOT;
                            self.root.join(name)
                        }
                    };
                    let origin = f.text("origin").to_string();
                    files.insert(name.to_string(), Text::new(&read(&path)?, origin, false));
                }
                texts = Texts::read(dir)?;
                own = Source::parse(&texts, files)?;
                &own
            }
        };
        let id = manifest.text("id").to_string();
        Ok(Some(then(&Program {
            id,
            source,
            entry,
            prefix,
        })))
    }

    /// The contents of a file of the program in `dir`, named as its image
    /// names it.
    pub fn contents(&self, dir: &Path, name: &str) -> Result<Vec<u8>, String> {
        let kept = dir.join("src").join(name);
        let path = match kept.exists() {
            true => kept,
            false => self.root.join(name.strip_prefix(ROOT).unwrap_or(name)),
        };
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// How an image a record holds names the repository.
const ROOT: &str = "<root>/";
