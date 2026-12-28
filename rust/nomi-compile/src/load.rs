//! Reads a program's files from disk: the file it starts in, and what that
//! imports of its own package. A package it depends on is not read.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_check::arena::FileId;
use nomi_check::source::{Entry, EntryKind, Folder, Locale, Locales, Package, Sources, Stamp};
use nomi_syntax::ast::{ImportStmt, NodeKind};
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::shape::{cast, walk, Field};

/// Why a program's files are not read.
pub enum Unread {
    /// The file at the path does not parse.
    Refused(PathBuf, Failure),
    Disk(String),
}

/// A program's files, with std's.
pub struct Loaded {
    pub sources: Sources,
    /// Where each file of the program's own was read from.
    pub paths: BTreeMap<FileId, PathBuf>,
    /// The directory of its package.
    pub root: PathBuf,
}

/// Reads the program that starts in the file at `path`, and adds it to
/// `std`.
pub fn program(std: &Sources, path: &Path) -> Result<Loaded, Unread> {
    let dir = path.parent().unwrap_or(Path::new(""));
    let is_root = |dir: &&Path| dir.join("nomi.toml").is_file();
    let root = dir.ancestors().find(is_root).unwrap_or(dir);
    let mut loaded = Loaded {
        sources: std.clone(),
        paths: BTreeMap::new(),
        root: root.to_path_buf(),
    };
    let module = path.with_extension("");
    let module = module.strip_prefix(root).unwrap_or(&module);
    let module: Vec<_> = module.iter().map(|x| x.to_string_lossy()).collect();
    let mut work = vec![module.join("/")];
    while let Some(module) = work.pop() {
        if loaded.sources.find(&module).is_some() {
            continue;
        }
        let path = root.join(format!("{module}.nomi"));
        let text = fs::read_to_string(&path).map_err(|e| disk(&path, e))?;
        let added = loaded.sources.add("", &module, &text);
        let file = added.map_err(|why| Unread::Refused(path.clone(), why))?;
        loaded.sources.entry.get_or_insert(file);
        loaded.paths.insert(file, path);
        work.extend(imported(&loaded.sources, file, root));
    }
    let files: Vec<FileId> = loaded.paths.keys().copied().collect();
    describe(&mut loaded.sources, "", root, &files);
    Ok(loaded)
}

fn disk(path: &Path, why: std::io::Error) -> Unread {
    Unread::Disk(format!("{}: {why}", path.display()))
}

/// The modules in the package at `root` that `file` imports. A path's last
/// names can be declarations of the module that the ones before them name.
fn imported(sources: &Sources, file: FileId, root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for node in &sources[file].tree {
        walk(node.view(), &mut |_, shape| {
            let Some(import) = cast::<ImportStmt>(shape) else {
                return true;
            };
            let names = import.module_path.iter().map(|node| match &node.kind {
                NodeKind::Ident(x) => &*x.name,
                NodeKind::TypeIdent(x) => &*x.name,
                _ => "",
            });
            let names: Vec<&str> = names.collect();
            let paths = (1..=names.len()).rev().map(|n| names[..n].join("/"));
            let found = paths
                .into_iter()
                .find(|module| root.join(format!("{module}.nomi")).is_file());
            out.extend(found);
            true
        });
    }
    out
}

/// Says what the package at `root` is, whose files are `files`, and adds
/// their catalogs.
pub fn describe(sources: &mut Sources, package: &str, root: &Path, files: &[FileId]) {
    let manifest = fs::read_to_string(root.join("nomi.toml")).unwrap_or_default();
    let manifest = Manifest(&manifest);
    let locales = manifest.locales();
    for &file in files {
        for locale in &locales.listed {
            let path = format!("{}/{}.toml", locale.tag, sources[file].module);
            if let Ok(text) = fs::read_to_string(root.join(&*locales.dir).join(path)) {
                sources.add_catalog(file, &locale.tag, &text);
            }
        }
    }
    let name = manifest.texts("package", "name").pop().unwrap_or_default();
    let of = Package {
        name: name.into(),
        locales,
        files: Some(Arc::new(Disk(root.to_path_buf()))),
    };
    sources.describe(package, of);
}

/// The text of a `nomi.toml`, of which only the texts and the lists of texts
/// are read.
struct Manifest<'a>(&'a str);

impl Manifest<'_> {
    /// What `key` of `table` is: its text, or each of its list's.
    fn texts(&self, table: &str, key: &str) -> Vec<String> {
        let mut here = false;
        let mut lines = self.0.lines().map(str::trim);
        while let Some(line) = lines.next() {
            if let Some(name) = line.strip_prefix('[') {
                here = name.trim_end().strip_suffix(']') == Some(table);
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            if !here || name.trim() != key {
                continue;
            }
            let mut value = value.trim().to_string();
            while value.starts_with('[') && !value.contains(']') {
                match lines.next() {
                    Some(more) => value.push_str(more),
                    None => break,
                }
            }
            let texts = value.split('"').skip(1).step_by(2);
            return texts.map(String::from).collect();
        }
        Vec::new()
    }

    fn locales(&self) -> Locales {
        let mut out = Locales::default();
        if let Some(source) = self.texts("i18n", "source_locale").pop() {
            out.source = source.into();
        }
        if let Some(dir) = self.texts("i18n", "catalogs").pop() {
            out.dir = dir.into();
        }
        let whole = self.texts("i18n", "locales");
        let partial = self.texts("i18n", "partial_locales");
        let whole = whole.into_iter().map(|tag| (tag, false));
        let tags = whole.chain(partial.into_iter().map(|tag| (tag, true)));
        let tags: Vec<_> = tags.filter(|(tag, _)| **tag != *out.source).collect();
        if tags.is_empty() {
            return out;
        }
        let data = nomi_locale::Data::decode(&crate::std::every_locale()).unwrap_or_default();
        for (tag, partial) in tags {
            let above = nomi_locale::locale_fallbacks(&data, &tag);
            let above = above.into_iter().filter(|x| *x != tag);
            out.listed.push(Locale {
                partial,
                above: above.map(String::into).collect(),
                gendered: !nomi_locale::grammar(&data, &tag).genders.is_empty(),
                tag: tag.into(),
            });
        }
        out
    }
}

/// A package's directory. The crate has no SHA-256, so a stamp's sum is
/// empty.
struct Disk(PathBuf);

impl Folder for Disk {
    fn entries(&self, path: &str) -> Option<Vec<Entry>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.0.join(path)).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            let kind = match () {
                () if kind.is_symlink() => EntryKind::Link,
                () if kind.is_dir() => EntryKind::Directory,
                () if kind.is_file() => EntryKind::File,
                () => EntryKind::Other,
            };
            let name = entry.file_name().to_str()?.into();
            out.push(Entry { name, kind });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Some(out)
    }

    fn stamp(&self, path: &str) -> Result<Stamp, String> {
        let of = fs::metadata(self.0.join(path)).map_err(|x| x.to_string())?;
        let (size, sum) = (of.len(), "".into());
        Ok(Stamp { size, sum })
    }

    fn source(&self, path: &str) -> String {
        self.0.join(path).display().to_string()
    }
}
