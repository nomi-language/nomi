//! What a file's or a folder's new name changes in the files that import it.
//!
//! An editor asks before it renames, while the files are still where they
//! were. Each import that leads to a moved file gets its new path. One that
//! gives the file its own last name, with no `as`, also changes the uses of
//! that name: `users.make()` becomes `people.make()`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use nomi_check::program::Means;
use nomi_project::{files, Manifest, Settings};
use nomi_syntax::ast::ImportStmt;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::document::{parse, Document};
use crate::index;
use crate::links::{imports, name, project_file};
use crate::position::Lines;
use crate::reading::Reader;
use crate::rename::{is_name, stale};
use crate::rpc::Error;
use crate::uri;

/// The renames that an editor asks about: of a file of Nomi, and of any
/// folder, which may hold one.
pub fn filters() -> Value {
    json!([
        {"scheme": "file", "pattern": {"glob": "**/*.nomi", "matches": "file"}},
        {"scheme": "file", "pattern": {"glob": "**/*", "matches": "folder"}},
    ])
}

struct Move {
    from: PathBuf,
    to: PathBuf,
    is_dir: bool,
}

impl Move {
    fn new(x: &Value) -> Option<Move> {
        let from = uri::path(x["oldUri"].as_str()?)?;
        let to = uri::path(x["newUri"].as_str()?)?;
        let is_dir = from.is_dir();
        let is_source = |x: &Path| x.extension().is_some_and(|x| x == "nomi");
        let is_ours = is_dir || is_source(&from) && is_source(&to);
        is_ours.then_some(Move { from, to, is_dir })
    }

    /// Where `path` is after the move, when it moves.
    fn of(&self, path: &Path) -> Option<PathBuf> {
        let rest = path.strip_prefix(&self.from).ok()?;
        match self.is_dir {
            true => Some(self.to.join(rest)),
            false => (path == self.from).then(|| self.to.clone()),
        }
    }
}

/// The answer to `workspace/willRenameFiles` for `files`, over the `open`
/// documents and the files of the `folder`.
pub fn edits(
    reader: &Reader,
    open: &[&Document],
    folder: Option<&Path>,
    settings: &Settings,
    files: &Value,
) -> Result<Value, Error> {
    let moves = files.as_array().into_iter().flatten();
    let moves: Vec<Move> = moves.filter_map(Move::new).collect();
    if moves.is_empty() {
        return Ok(Value::Null);
    }
    let closed = folder.map(index::files).into_iter().flatten();
    let texts = closed.filter_map(|x| Some((x.clone(), fs::read_to_string(x).ok()?)));
    let mut texts: BTreeMap<PathBuf, String> = texts.collect();
    texts.extend(open.iter().map(|x| (x.path.clone(), x.text.clone())));
    // An import of a moved file has its name, or that of its folder.
    let names = moves.iter().map(|x| x.from.file_stem().unwrap_or_default());
    let names: Vec<_> = names.map(|x| x.to_string_lossy()).collect();
    let mut changes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (path, text) in &texts {
        if !names.iter().any(|x| text.contains(&**x)) {
            continue;
        }
        let of = Importer { path, text, folder };
        let edits = of.edits(reader, settings, &moves)?;
        if !edits.is_empty() {
            changes.insert(uri::of(path), edits);
        }
    }
    match changes.is_empty() {
        true => Ok(Value::Null),
        false => Ok(json!({"changes": changes})),
    }
}

/// A file that may import what moves.
struct Importer<'a> {
    path: &'a Path,
    text: &'a str,
    folder: Option<&'a Path>,
}

impl Importer<'_> {
    fn edits(
        &self,
        reader: &Reader,
        settings: &Settings,
        moves: &[Move],
    ) -> Result<Vec<Value>, Error> {
        let nodes = parse(self.text).nodes;
        let imports: Vec<&ImportStmt> = nodes.iter().flat_map(imports).collect();
        let root = files::root_of(self.path, self.folder);
        let manifest = Manifest::load(&root, settings).ok().flatten();
        let own = manifest.map_or(String::new(), |x| x.name);
        let mut edits: BTreeMap<Pos, (usize, String)> = BTreeMap::new();
        let mut renamed: HashMap<PathBuf, (&str, String)> = HashMap::new();
        for import in imports {
            let names: Vec<&str> = import.module_path.iter().map(name).collect();
            if names.first() == Some(&"std") {
                continue;
            }
            let Some((file, count)) = project_file(&root, &own, &names) else {
                continue;
            };
            let to = moves.iter().find_map(|x| x.of(&file));
            let Some(mut path) = to.and_then(|x| import_path(&root, &x)) else {
                continue;
            };
            let last = path.last().cloned().unwrap_or_default();
            if names.len() > 1 && names[0] == own {
                path.insert(0, own.clone());
            }
            let start = import.module_path[0].pos();
            let end = import.module_path[count - 1]
                .pos()
                .right(names[count - 1].len());
            edits.insert(start, ((end.col - start.col) as usize, path.join("::")));
            let is_bare = count == names.len()
                && import.names.is_empty()
                && !import.include_parent
                && import.module_alias.is_none();
            if is_bare && names[count - 1] != last {
                renamed.insert(file, (names[count - 1], last));
            }
        }
        if !renamed.is_empty() {
            for (pos, len, to) in self.uses(reader, &renamed)? {
                let ends = |x: (&Pos, &(usize, String))| x.0.right(x.1 .0);
                let before = edits.range(..=pos).next_back();
                if before.is_none_or(|x| x.0.line != pos.line || ends(x) <= pos) {
                    edits.insert(pos, (len, to));
                }
            }
        }
        let lines = Lines::new(self.text);
        let edits = edits.into_iter().map(|(pos, (len, to))| {
            json!({"range": lines.range(pos, pos.right(len)).json(), "newText": to})
        });
        Ok(edits.collect())
    }

    /// Each use of the names that the imports of the `renamed` files give
    /// them, with its length and the new name.
    fn uses(
        &self,
        reader: &Reader,
        renamed: &HashMap<PathBuf, (&str, String)>,
    ) -> Result<Vec<(Pos, usize, String)>, Error> {
        let Some(view) = reader.view(self.path, Some(self.text)) else {
            return Ok(Vec::new());
        };
        let file = view.file(self.path).ok_or_else(stale)?;
        if view.text(file) != self.text {
            return Err(stale());
        }
        let uses = view.program.uses.iter().filter_map(|(&place, x)| {
            let Means::Module(of) = x.means else {
                return None;
            };
            let (from, to) = renamed.get(&view.path(of)?)?;
            let is_it = place.0 == file && view.name(place) == Some(from);
            let is_it = is_it && !view.is_qualified(place);
            is_it.then(|| (place.1, from.len(), to.clone()))
        });
        Ok(uses.collect())
    }
}

/// The path of an import that names the file at `path` from `root`. None when
/// it is outside, or when a name on the way is not one an import can have.
fn import_path(root: &Path, path: &Path) -> Option<Vec<String>> {
    let path = path.strip_prefix(root).ok()?.with_extension("");
    let names = path.iter().map(|x| x.to_string_lossy().into_owned());
    let names: Vec<String> = names.collect();
    names.iter().all(|x| is_name(x)).then_some(names)
}
