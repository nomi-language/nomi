//! What a `nomi.toml` and a `nomi-workspace.toml` say in an editor
//! (internal/lsp, manifest.go, manifest_reach.go and manifest_workspace.go).
//!
//! A name in a list of effects is answered from what the programs of the
//! project reach together, as `nomi effects` works that out: from the files on
//! the disk. [`Reaches`] keeps it until one of them changes.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use nomi_compile::command::effects::reach;
use nomi_compile::effects::fix_of;
use nomi_complete::ManifestPlace;
use nomi_effects::{nothing_has, Reach};
use nomi_project::{lines, workspace, Manifest, Problem, Project, Settings, Workspace};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::diagnostics::{self, Carried, Findings};
use crate::document::Document;
use crate::inputs::Kind;
use crate::position::Lines;
use crate::recover::caught;
use crate::uri;

/// How many calls a hover lists before it counts the rest.
const CALLS: usize = 10;

/// What the programs of each project reach, by its directory. It is worked out
/// once, by the first that asks, and the others wait for that.
#[derive(Default)]
pub struct Reaches(Mutex<HashMap<PathBuf, Known>>);

/// Nothing is reached by a project with a program that does not check.
type Known = Arc<OnceLock<Option<Arc<Reach>>>>;

impl Reaches {
    fn held(&self) -> MutexGuard<'_, HashMap<PathBuf, Known>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drops everything: a file on the disk changed.
    pub fn clear(&self) {
        self.held().clear();
    }

    pub fn of(&self, root: &Path) -> Option<Arc<Reach>> {
        let known = self.held().entry(root.to_path_buf()).or_default().clone();
        let new = || caught(|| reach(root)).ok()?.ok().map(Arc::new);
        known.get_or_init(new).clone()
    }

    /// What [`Reaches::of`] says, or None when it would have to work that out.
    pub fn known(&self, root: &Path) -> Option<Option<Arc<Reach>>> {
        let known = self.held().get(root).cloned();
        known.and_then(|x| x.get().cloned())
    }
}

/// What is wrong with the manifest `document` in itself, or with the manifest
/// of a package that an entry of it leads to.
pub fn problem(document: &Document, settings: &Settings) -> Option<Value> {
    let (path, text) = (&document.path, &document.text);
    if text.is_empty() {
        return None;
    }
    let why = match Kind::of(path) {
        Kind::Workspace => Workspace::problem(path, text, settings),
        _ => Manifest::parse(path, text, settings)
            .err()
            .or_else(|| reached(path, settings)),
    }?;
    let (line, message) = why.seen_in(path, settings);
    Some(diagnostics::at_line(text, line, &message))
}

fn reached(path: &Path, settings: &Settings) -> Option<Problem> {
    let why = Project::load(path.parent()?, settings).err()?;
    let is_here =
        matches!(&why, Problem::Reached(x) if x.by == path || !x.is_member && x.through.is_some());
    is_here.then_some(why)
}

/// Whether `document` is the manifest of a package that says what its programs
/// may have.
pub fn has_lists(document: &Document, settings: &Settings) -> bool {
    let is_package = Kind::of(&document.path) == Kind::Package;
    let read = || Manifest::parse(&document.path, &document.text, settings).ok();
    is_package && read().is_some_and(|x| x.effects.is_some())
}

/// The names in the lists of `document` that nothing needs, by what the
/// programs `reach`.
pub fn unused(document: &Document, reach: &Reach, settings: &Settings) -> Findings {
    let lines = document.lines();
    let mut out = Findings::default();
    for x in reach.unused(&document.path, &document.text, settings) {
        let (start, end) = (Pos::new(x.line, x.start), Pos::new(x.line, x.end));
        let shown = diagnostics::unneeded(lines.range(start, end), &x.message);
        out.shown.push(shown);
        out.fixes.extend(x.fix.map(|fix| Carried {
            pos: start,
            message: x.message,
            fix: fix_of(&fix),
        }));
    }
    out
}

/// The answer to `textDocument/hover` in the manifest `document`.
pub fn hover(
    document: &Document,
    pos: Pos,
    settings: &Settings,
    reach: &dyn Fn() -> Option<Arc<Reach>>,
) -> Option<Value> {
    let place = ManifestPlace::of(&document.text, pos)?;
    let own = match Kind::of(&document.path) {
        Kind::Workspace => of_workspace(document, &place, settings),
        _ => {
            let own = of_package(document, pos, &place, settings);
            own.or_else(|| of_effects(&place, reach))
        }
    };
    let (markdown, at) = own?;
    let place = |x: usize| Pos::new(pos.line, x as u32 + 1);
    let range = document.lines().range(place(at.start), place(at.end));
    Some(json!({
        "contents": {"kind": "markdown", "value": markdown},
        "range": range.json(),
    }))
}

/// What a hover says, and the part of the line that it is over.
type Said = Option<(String, Range<usize>)>;

/// What needs a name in a list of effects, or what a module there reaches.
fn of_effects(place: &ManifestPlace, reach: &dyn Fn() -> Option<Arc<Reach>>) -> Said {
    let (name, at) = place.quoted()?;
    let known = |what: String| format!("{what} known once every program of this project checks.");
    let markdown = match place.list() {
        Some((list, entry)) if name.starts_with("std::") => match reach() {
            None => known(format!("Which code has the effect `{name}` is")),
            Some(reach) => match &reach.needed_by(list, entry, name)[..] {
                [] => {
                    let why = nothing_has(list, entry, name);
                    let (first, rest) = why.split_at(1);
                    format!("{}{rest}.", first.to_uppercase())
                }
                all => format!("```text\n{}```", reach.why_text(name, all, CALLS)),
            },
        },
        None if place.is_module() => match reach() {
            None => known(format!("The effects of `{name}` are")),
            Some(reach) => {
                let of = reach.of_module(name).map(|x| x.text("  "));
                let of = of.unwrap_or_else(|| "  not imported yet\n".to_string());
                format!("```text\n{name}\n{of}```")
            }
        },
        _ => return None,
    };
    Some((markdown, at))
}

/// Which workspace the package is in, on its header or its name.
fn of_package(document: &Document, pos: Pos, place: &ManifestPlace, settings: &Settings) -> Said {
    let is_at = |path: &[&str]| lines::of_key(&document.text, path) == Some(pos.line);
    if !is_at(&["package"]) && !is_at(&["package", "name"]) {
        return None;
    }
    let root = document.path.parent()?;
    let file = workspace::FILE;
    let markdown = match Workspace::of(root, settings) {
        Ok(Some(x)) => {
            let root = x.root.display();
            format!("A member of the workspace at `{root}` ({file}), whose nomi.lock locks every member's packages.")
        }
        Ok(None) => {
            let root = Workspace::excluding(root)?.display();
            format!("Excluded from the workspace at `{root}` ({file}): it keeps a nomi.lock of its own.")
        }
        Err(Problem::Unlisted {
            workspace, entry, ..
        }) => {
            let root = workspace.parent()?.display();
            format!("Under the workspace at `{root}`, whose members do not list it: add `{entry}` to its members, or to its exclude.")
        }
        Err(_) => return None,
    };
    let line = place.line.trim_end_matches([' ', '\t', '\r']);
    let start = line.len() - line.trim_start_matches([' ', '\t']).len();
    Some((markdown, start..line.len()))
}

/// The packages that an entry of a workspace names.
fn of_workspace(document: &Document, place: &ManifestPlace, settings: &Settings) -> Said {
    let (entry, at) = place.quoted()?;
    let is_member = match place.top_key()? {
        "members" => true,
        "exclude" => false,
        _ => return None,
    };
    let mut all = Vec::new();
    for (path, name) in workspace::named(document.path.parent()?, entry, settings) {
        match name {
            Some(name) => all.push(format!("{path}: package {name}")),
            None if !is_member => all.push(path),
            None => {}
        }
    }
    let list = format!("\n\n```text\n{}\n```", all.join("\n"));
    let markdown = match (all.is_empty(), is_member) {
        (true, true) => format!("`{entry}` names no package's directory."),
        (true, false) => format!("`{entry}` names no directory."),
        (false, true) => format!("Members:{list}"),
        (false, false) => format!(
            "Excluded, with every package below it: each keeps a nomi.lock of its own.{list}"
        ),
    };
    Some((markdown, at))
}

/// The answer to `textDocument/references` in the manifest `document`: the
/// calls that need the name there.
pub fn references(
    document: &Document,
    pos: Pos,
    reach: &dyn Fn() -> Option<Arc<Reach>>,
) -> Option<Value> {
    let place = ManifestPlace::of(&document.text, pos)?;
    let (name, _) = place.quoted()?;
    let (list, entry) = place.list()?;
    let all = reach()?.needed_by(list, entry, name);
    let mut texts: HashMap<PathBuf, String> = HashMap::new();
    let one = |x: nomi_effects::Why| {
        // The programs read their files from the disk.
        let text = texts.entry(x.path.clone());
        let text = text.or_insert_with(|| std::fs::read_to_string(&x.path).unwrap_or_default());
        let at = |x: (i32, i32)| Pos::new(x.0 as u32, x.1 as u32);
        let range = Lines::new(text).range(at(x.start), at(x.end));
        json!({"uri": uri::of(&x.path), "range": range.json()})
    };
    let all: Vec<Value> = all.into_iter().map(one).collect();
    (!all.is_empty()).then(|| all.into())
}
