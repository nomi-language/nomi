//! Each import's path as a link to the file it names.

use std::path::{Path, PathBuf};

use nomi_project::{files, Manifest, Settings};
use nomi_syntax::ast::*;
use serde_json::{json, Value};

use crate::library::Library;
use crate::position::Lines;
use crate::uri;

/// The links of the file at `path`. An import that names no file, or one of
/// another package, has none.
pub fn links(
    path: &Path,
    folder: Option<&Path>,
    settings: &Settings,
    library: &Library,
    nodes: &[Node],
    lines: &Lines,
) -> Value {
    let imports: Vec<&ImportStmt> = nodes.iter().flat_map(imports).collect();
    if imports.is_empty() {
        return json!([]);
    }
    let root = files::root_of(path, folder);
    let manifest = Manifest::load(&root, settings).ok().flatten();
    let own = manifest.map_or(String::new(), |x| x.name);
    let links = imports.into_iter().filter_map(|import| {
        let names: Vec<&str> = import.module_path.iter().map(name).collect();
        let (file, count) = match names.first()? {
            &"std" => module(library, &names)?,
            _ => project_file(&root, &own, &names)?,
        };
        let (first, last) = (&import.module_path[0], &import.module_path[count - 1]);
        let end = last.pos().right(names[count - 1].len());
        Some(json!({
            "range": lines.range(first.pos(), end).json(),
            "target": uri::of(&file),
        }))
    });
    links.collect()
}

/// The packages that the manifest over the file at `path` names, as an import
/// names them.
pub fn packages(path: &Path, folder: Option<&Path>, settings: &Settings) -> Vec<String> {
    let manifest = Manifest::load(&files::root_of(path, folder), settings);
    let packages = manifest
        .ok()
        .flatten()
        .map_or(Vec::new(), |x| x.dependencies);
    packages.into_iter().map(|x| x.name).collect()
}

pub fn imports(node: &Node) -> Vec<&ImportStmt> {
    match &node.kind {
        NodeKind::ImportStmt(x) => vec![x],
        NodeKind::ImportBlock(x) => x.entries.iter().map(|x| &x.kind).collect(),
        _ => Vec::new(),
    }
}

pub fn name(node: &Node) -> &str {
    match &node.kind {
        NodeKind::Ident(x) => &x.name,
        NodeKind::TypeIdent(x) => &x.name,
        _ => "",
    }
}

/// The file of std's module that the last name to name one does, and how many
/// names lead to it. The name is looked up alone, as Go's server does
/// (`go-defects.md`).
fn module(library: &Library, names: &[&str]) -> Option<(PathBuf, usize)> {
    let counts = (2..=names.len()).rev();
    { counts }.find_map(|n| Some((library.file(names[n - 1])?, n)))
}

/// The file of the package at `root` that the most names lead to, and how many
/// do. The rest are declarations in it.
pub fn project_file(root: &Path, own: &str, names: &[&str]) -> Option<(PathBuf, usize)> {
    // A path can start with the package's own name.
    let before = usize::from(names.len() > 1 && names[0] == own);
    let counts = (before + 1..=names.len()).rev();
    { counts }.find_map(|n| {
        let file = root.join(format!("{}.nomi", names[before..n].join("/")));
        file.is_file().then_some((file, n))
    })
}
