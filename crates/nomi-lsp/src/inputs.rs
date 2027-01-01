//! The files beside a project's source: a `nomi.toml`, a
//! `nomi-workspace.toml`, and the catalogs of translations.
//!
//! [`Kind::of`] says which of them a document is, and nothing else does.
//! [`manifests`](crate::manifests) has the answers in the first two, and
//! [`catalogs`](crate::catalogs) those in the last.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_compile::std::locale_data;
use nomi_complete::{catalog, manifest, InCatalog, InManifest, Item};
use nomi_effects::Reach;
use nomi_project::{manifest as package, workspace, Manifest, Settings};
use nomi_syntax::token::Pos;

use crate::document::Document;
use crate::manifests::Reaches;
use crate::view::View;

/// What a document is, by its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A file of Nomi, or a text that is in no file yet.
    Source,
    Package,
    Workspace,
    /// A catalog, when it is where a package has one, or a file that means
    /// nothing here.
    Other,
}

impl Kind {
    pub fn of(path: &Path) -> Kind {
        let name = path.file_name().unwrap_or_default();
        match path.extension().and_then(|x| x.to_str()) {
            _ if name == package::FILE => Kind::Package,
            _ if name == workspace::FILE => Kind::Workspace,
            Some("toml" | "lock") => Kind::Other,
            _ => Kind::Source,
        }
    }

    pub fn is_source(self) -> bool {
        self == Kind::Source
    }

    pub fn is_manifest(self) -> bool {
        matches!(self, Kind::Package | Kind::Workspace)
    }
}

/// The texts of the manifests among `open`, which [`Settings::edited`] takes.
pub fn edited<'d>(open: impl Iterator<Item = &'d Arc<Document>>) -> Arc<BTreeMap<PathBuf, String>> {
    let manifests = open.filter(|x| Kind::of(&x.path).is_manifest());
    let texts = manifests.map(|x| (x.path.clone(), x.text.clone()));
    Arc::new(texts.collect())
}

/// Where a catalog is: at the path of a file of Nomi, below the directory of a
/// locale that its package lists.
pub struct Placed {
    pub locale: String,
    /// The file that it has the translations of.
    pub source: PathBuf,
    /// The directory of the locale's catalogs.
    dir: PathBuf,
}

impl Placed {
    /// None when `path` is no such place.
    pub fn of(path: &Path, settings: &Settings) -> Option<Placed> {
        if Kind::of(path) != Kind::Other {
            return None;
        }
        let mut above = path.ancestors().skip(1);
        let root = above.find(|x| x.join(package::FILE).is_file())?;
        let manifest = root.join(package::FILE);
        let text = settings.text(&manifest).ok()?;
        let manifest = Manifest::parse(&manifest, &text, settings).ok()?;
        let catalogs = root.join(&manifest.catalogs);
        let inside = path.strip_prefix(&catalogs).ok()?;
        let locale = inside.iter().next()?.to_str()?;
        let listed = manifest.locales.as_ref()?.iter();
        let mut listed = listed.chain(&manifest.partial_locales);
        if locale == manifest.source_locale || !listed.any(|x| x == locale) {
            return None;
        }
        let module = inside.strip_prefix(locale).ok()?.with_extension("nomi");
        Some(Placed {
            locale: locale.to_string(),
            source: root.join(module),
            dir: catalogs.join(locale),
        })
    }
}

/// What the files are read with.
pub struct Reads<'a> {
    pub settings: &'a Settings,
    pub reaches: &'a Reaches,
    /// The text of a file, which is the editor's of one that is open.
    pub text: &'a dyn Fn(&Path) -> io::Result<String>,
    /// The program with a file of Nomi.
    pub view: &'a dyn Fn(&Path) -> Option<Arc<View>>,
}

impl Reads<'_> {
    /// The items at `pos` in `document`, which is no source. A file of another
    /// kind has none.
    pub fn items(&self, document: &Document, pos: Pos) -> Vec<Item> {
        let kind = Kind::of(&document.path);
        if !kind.is_manifest() {
            let items = self.in_catalog(document, pos, &|x| Some(catalog(x)));
            return items.unwrap_or_default();
        }
        manifest(&InManifest {
            text: &document.text,
            pos,
            is_workspace: kind == Kind::Workspace,
            reach: &|| self.reach(document),
        })
    }

    /// What the programs of the package of `document`, its manifest, reach.
    pub fn reach(&self, document: &Document) -> Option<Arc<Reach>> {
        self.reaches.of(document.path.parent()?)
    }

    /// What `answer` says of `pos` in `document`, when that is a catalog.
    pub fn in_catalog<T>(
        &self,
        document: &Document,
        pos: Pos,
        answer: &dyn Fn(&InCatalog) -> Option<T>,
    ) -> Option<T> {
        let placed = Placed::of(&document.path, self.settings)?;
        let view = (self.view)(&placed.source)?;
        let all = below(&placed.dir);
        let all: Vec<String> = all.iter().filter_map(|x| (self.text)(x).ok()).collect();
        answer(&InCatalog {
            program: &view.program,
            sources: &view.sources,
            file: view.file(&placed.source)?,
            locale: &placed.locale,
            data: locale_data(),
            text: &document.text,
            pos,
            all: &all,
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_says_what_a_document_is() {
        for (path, kind) in [
            ("/w/main.nomi", Kind::Source),
            ("untitled:Untitled-1", Kind::Source),
            ("/w/nomi.toml", Kind::Package),
            ("/w/nomi-workspace.toml", Kind::Workspace),
            ("/w/locales/de/main.toml", Kind::Other),
            ("/w/nomi.lock", Kind::Other),
        ] {
            assert_eq!(Kind::of(Path::new(path)), kind, "{path}");
        }
    }
}
