//! Completion in the files beside a project's source: a `nomi.toml`, a
//! `nomi-workspace.toml`, and the catalogs of translations.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_compile::command::effects::reach;
use nomi_compile::std::locale_data;
use nomi_complete::{catalog, manifest, InCatalog, InManifest, Item};
use nomi_project::{manifest as package, workspace, Manifest, Settings};
use nomi_syntax::token::Pos;

use crate::document::Document;
use crate::view::View;

/// What the files are read with.
pub struct Reads<'a> {
    pub settings: &'a Settings,
    /// The text of a file, which is the editor's of one that is open.
    pub text: &'a dyn Fn(&Path) -> io::Result<String>,
    /// The program with a file of Nomi.
    pub view: &'a dyn Fn(&Path) -> Option<Arc<View>>,
}

impl Reads<'_> {
    /// The items at `pos` in `document`, which is no source. A file of another
    /// kind has none.
    pub fn items(&self, document: &Document, pos: Pos) -> Vec<Item> {
        let name = document.path.file_name().unwrap_or_default();
        let is_workspace = name == workspace::FILE;
        if !is_workspace && name != package::FILE {
            return self.in_catalog(document, pos).unwrap_or_default();
        }
        // The programs are those on the disk, as `nomi effects` reads them.
        let root = document.path.parent().unwrap_or(Path::new(""));
        manifest(&InManifest {
            text: &document.text,
            pos,
            is_workspace,
            reach: &|| reach(root).ok(),
        })
    }

    /// The items in a catalog, which is at the path of a file of Nomi below
    /// the directory of a locale that the package lists.
    fn in_catalog(&self, document: &Document, pos: Pos) -> Option<Vec<Item>> {
        let mut above = document.path.ancestors().skip(1);
        let root = above.find(|x| x.join(package::FILE).is_file())?;
        let path = root.join(package::FILE);
        let text = (self.text)(&path).ok()?;
        let manifest = Manifest::parse(&path, &text, self.settings).ok()?;
        let catalogs = root.join(&manifest.catalogs);
        let inside = document.path.strip_prefix(&catalogs).ok()?;
        let locale = inside.iter().next()?.to_str()?;
        let mut listed = manifest
            .locales
            .as_ref()?
            .iter()
            .chain(&manifest.partial_locales);
        if locale == manifest.source_locale || !listed.any(|x| x == locale) {
            return None;
        }
        let module = inside.strip_prefix(locale).ok()?.with_extension("nomi");
        let source = root.join(module);
        let view = (self.view)(&source)?;
        let all = below(&catalogs.join(locale));
        let all: Vec<String> = all.iter().filter_map(|x| (self.text)(x).ok()).collect();
        Some(catalog(&InCatalog {
            program: &view.program,
            sources: &view.sources,
            file: view.file(&source)?,
            locale,
            data: locale_data(),
            text: &document.text,
            pos,
            all: &all,
        }))
    }
}

/// The catalogs in `dir` and below it.
fn below(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        // A link is not followed, so no directory is read twice.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => out.extend(below(&path)),
            _ if path.extension().is_some_and(|x| x == "toml") => out.push(path),
            _ => {}
        }
    }
    out
}
