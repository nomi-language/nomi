//! Which files of a package have a `fn main`, as its `nomi.toml` says
//! (internal/analysis/entry_enforcement.go): each of its entry points does,
//! and no other file.

use nomi_check::arena::FileId;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_project::Manifest;
use nomi_syntax::ast::{Node, NodeKind};
use nomi_syntax::token::Pos;

use crate::cases;
use crate::load::Loaded;

/// Whether `node` is a function that a run starts.
fn is_main(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::FuncDef(x) if &*x.name == "main")
}

/// The errors of a program whose files are not as its manifest says. Each is
/// said of the entry, which `path` names, as the Go command has it. An entry
/// with tests can be a file that no manifest lists.
pub fn misplaced(loaded: &Loaded, path: &str) -> Vec<Report> {
    let sources = &loaded.sources;
    let (Some(manifest), Some(entry)) = (&loaded.manifest, sources.entry) else {
        return Vec::new();
    };
    let is_placed = !cases::declares(&sources[entry].tree);
    let mut out = Vec::new();
    let mut files: Vec<&FileId> = loaded.paths.keys().collect();
    files.sort_by_key(|x| (**x != entry, &sources[**x].module));
    for &file in files {
        if file == entry && !is_placed {
            continue;
        }
        out.extend(
            { held_to(manifest, sources, file).into_iter() }
                .map(|(pos, message)| Report::new(path, &sources[entry].text, pos, message)),
        );
    }
    out
}

/// What of `file`, one of the package of `manifest`, is not as that says, and
/// where.
pub fn held_to(manifest: &Manifest, sources: &Sources, file: FileId) -> Option<(Pos, String)> {
    let module = &*sources[file].module;
    let main = sources[file].tree.iter().find(|x| is_main(x));
    let top = Pos::new(1, 1);
    Some(match (main, manifest.is_entry(module)) {
        (Some(main), false) => (main.pos(), format!("{module} has a `fn main` but is not declared in nomi.toml entry_points; add \"{module}\" to entry_points, or move `fn main` to an entry file or to a tool under tools/")),
        (None, true) if module.starts_with("tools/") => (top, format!("{module} is a tool, since it is under tools/, but has no `fn main`; add one, or move a helper file into tools/internal/")),
        (None, true) => (top, format!("{module} is declared in nomi.toml entry_points but has no `fn main`; add one, or remove \"{module}\" from entry_points")),
        _ => return None,
    })
}

/// [`held_to`], for the program that an editor has `file` in, which may be one
/// that starts in it: none for a file with tests, which no manifest lists.
pub fn shown_in(manifest: &Manifest, sources: &Sources, file: FileId) -> Option<(Pos, String)> {
    let is_placed = !cases::declares(&sources[file].tree);
    held_to(manifest, sources, file).filter(|_| is_placed)
}
