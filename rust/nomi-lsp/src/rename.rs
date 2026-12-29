//! Renaming what a name stands for.
//!
//! A rename edits each place that [`mentions`] finds with the old name. One
//! where another name is, as an import with `as` has, stays as it is. A name
//! that an import gives with `as` is the file's own, and is renamed there
//! alone.
//!
//! The Go server renames to a name that is taken. This one refuses, with the
//! place that has the name ([`taken`]).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use nomi_check::arena::{DeclId, FileId, ScopeId};
use nomi_check::program::{DeclKind, Means, Program};
use nomi_project::files;
use nomi_query::{self as query, Place};
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use serde_json::{json, Value};

use crate::document::Document;
use crate::reading::{At, Reader};
use crate::references::{mentions, within, Mentions};
use crate::rpc::Error;
use crate::view::{Spot, View, Written};

/// What a rename is asked of.
struct Target {
    /// The name at the cursor.
    at: Spot,
    name: String,
    means: Means,
    /// Whether an import gives the name to something with another.
    is_alias: bool,
}

/// The answer to `textDocument/prepareRename`.
pub fn prepare(at: &At, path: &Path, folder: Option<&Path>) -> Result<Value, Error> {
    let target = target(at, path, folder)?;
    let range = Written::new(&at.view).range(target.at).json();
    Ok(json!({"range": range, "placeholder": target.name}))
}

/// The error for an answer that would edit a text that is no longer there.
pub fn stale() -> Error {
    let why = "the document changed; its analysis is not ready";
    Error::new(Error::CONTENT_MODIFIED, why)
}

fn refused(why: impl Into<String>) -> Error {
    Error::new(Error::REFUSED, why.into())
}

/// What the name at the cursor stands for, or why it cannot be renamed. The
/// cursor may be just past the name.
fn target(at: &At, path: &Path, folder: Option<&Path>) -> Result<Target, Error> {
    let nothing = || refused("nothing to rename here");
    let (view, program) = (&*at.view, &at.view.program);
    let named = |pos| query::meaning_at(program, &view.sources, at.file, pos);
    let before = Pos::new(at.pos.line, at.pos.col.saturating_sub(1));
    let named = named(at.pos)
        .or_else(|| named(before))
        .ok_or_else(nothing)?;
    let at = view.spot((at.file, named.pos), named.means);
    let place = at.place;
    let name = view.text_of(at).ok_or_else(nothing)?.to_string();
    let own = query::name_of(program, named.means).ok_or_else(nothing)?;
    // A use of a module may have its whole path, `db::schema`.
    let name = match named.means {
        Means::Module(_) if name.contains("::") => own.to_string(),
        _ => name,
    };
    if !is_name(&name) {
        return Err(nothing());
    }
    let is_alias = name != own;
    let target = Target {
        at,
        name,
        means: named.means,
        is_alias,
    };
    let name = &target.name;
    if is_alias {
        return Ok(target);
    }
    let of_path = |what: &str| {
        refused(format!(
            "'{name}' is part of an import path; rename the {what} to change it"
        ))
    };
    match named.means {
        Means::Module(_) => return Err(of_path("file")),
        Means::Directory(_) => return Err(of_path("directory")),
        Means::Field { .. } if query::is_of_record(program, named.means) => {
            return Err(refused(format!(
                "'{name}' is a field of a record whose declaration is not known; rename it where the record is built"
            )));
        }
        Means::Decl(decl) => written(program, decl, name)?,
        _ => {}
    }
    let (file, pos) = query::definition(program, named.means).ok_or_else(nothing)?;
    if file != place.0 {
        if view.sources.is_std(file) {
            return Err(refused(format!(
                "'{name}' is declared in the standard library"
            )));
        }
        let root = |x: &Path| files::root_of(x, folder);
        let declared = view.path(file).map(|x| root(&x));
        if declared != Some(root(path)) {
            return Err(refused(format!(
                "'{name}' is declared outside this project"
            )));
        }
    }
    if let Means::Decl(decl) = named.means {
        keeps_no_contract(program, decl, name)?;
    }
    if view.name((file, pos)) != Some(name) {
        return Err(refused(format!(
            "'{name}' is implicit; name the parameter to rename it"
        )));
    }
    Ok(target)
}

/// Refuses a function that no text writes: `option_from` of a subtype.
fn written(program: &Program, decl: DeclId, name: &str) -> Result<(), Error> {
    let of = &program.decls[decl];
    let block = of.holder.map(|x| &program.impls[x]);
    let is_of_interface = block.is_some_and(|x| x.interface.is_some());
    if of.node.is_some() || is_of_interface {
        return Ok(());
    }
    let owner = block.and_then(|x| x.receiver).or(of.parent);
    let owner = owner.map_or("its type", |x| program.text(program.decls[x].name));
    Err(refused(format!(
        "'{name}' is not written in the source: it comes with the declaration of {owner}, and cannot be renamed"
    )))
}

/// Refuses a function whose name an interface and its impls share.
fn keeps_no_contract(program: &Program, decl: DeclId, name: &str) -> Result<(), Error> {
    let of = &program.decls[decl];
    if of.kind == DeclKind::Member {
        return Err(refused(format!(
            "'{name}' is an interface method; renaming it would not rename its implementations"
        )));
    }
    let interface = of.holder.and_then(|x| program.impls[x].interface);
    match interface.map(|x| program.text(program.decls[x].name)) {
        Some(interface) => Err(refused(format!(
            "'{name}' implements {interface}.{name}; it must keep the interface's name"
        ))),
        None => Ok(()),
    }
}

/// Whether `text` is one identifier.
fn is_name(text: &str) -> bool {
    let tokens = lex(text.as_bytes());
    let mut tokens = tokens
        .iter()
        .filter(|x| !matches!(x.kind, TokenKind::Eof | TokenKind::Newline));
    let first = tokens.next();
    let is = first.is_some_and(|x| {
        matches!(x.kind, TokenKind::Ident | TokenKind::TypeIdent) && x.text == text
    });
    is && tokens.next().is_none()
}

/// The answer to `textDocument/rename`.
pub fn rename(
    reader: &Reader,
    at: &At,
    path: &Path,
    folder: Option<&Path>,
    open: &[&Document],
    to: &str,
) -> Result<Value, Error> {
    let target = target(at, path, folder)?;
    if !is_name(to) {
        return Err(refused(format!("'{to}' is not a name")));
    }
    let mut found = match target.is_alias {
        true => vec![Mentions {
            view: at.view.clone(),
            of: target.means,
            found: within(&at.view, &[at.file], target.means),
        }],
        false => mentions(reader, at, path, target.means),
    };
    for Mentions { view, found, .. } in &mut found {
        found.retain(|x| view.name(x.place) == Some(&target.name));
    }
    if to != target.name {
        for of in &found {
            if let Some(other) = taken(of, target.is_alias, to) {
                return Err(refused(format!(
                    "'{}' cannot be renamed to '{to}', which is a name here already{}",
                    target.name,
                    said_at(&of.view, other)
                )));
            }
        }
    }
    let mut changes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for Mentions { view, of, found } in &found {
        let mut written = Written::new(view);
        let mut seen = HashSet::new();
        for file in found.iter().map(|x| x.place.0) {
            if seen.insert(file) && !is_current(view, file, open) {
                return Err(stale());
            }
        }
        for mention in found {
            let place = mention.place;
            let Some(uri) = written.uri(place.0) else {
                continue;
            };
            let (len, text) = edited(view, *of, place, &target.name, to);
            let range = written.range(Spot { place, len }).json();
            let edit = json!({"range": range, "newText": text});
            changes.entry(uri).or_default().push(edit);
        }
    }
    match changes.is_empty() {
        true => Ok(Value::Null),
        false => Ok(json!({"changes": changes})),
    }
}

/// Whether `file` was checked with the text that an edit will change.
fn is_current(view: &View, file: FileId, open: &[&Document]) -> bool {
    let Some(path) = view.path(file) else {
        return false;
    };
    match open.iter().find(|x| x.path == path) {
        Some(document) => document.text == view.text(file),
        None => std::fs::read_to_string(path).is_ok_and(|x| x == view.text(file)),
    }
}

/// How many bytes at `place` a rename replaces, and with what. A punned label
/// is two names, so renaming one writes both: the field of `Point{x:}` becomes
/// `size: x`, and the value `x: size`.
fn edited(view: &View, of: Means, place: Place, name: &str, to: &str) -> (usize, String) {
    let program = &view.program;
    let is_value = program.uses.contains_key(&place)
        || program.locals.iter().any(|x| (x.1.file, x.1.pos) == place);
    let label = program.labels.get(&place).filter(|_| is_value);
    let len = name.len() + 1;
    match label {
        None => (name.len(), to.to_string()),
        Some(_) if is_label(view, place, of) => (len, format!("{to}: {name}")),
        Some(_) => (len, format!("{name}: {to}")),
    }
}

/// Whether two meanings are of one thing. A body that is checked twice has two
/// of each of its names.
fn is_same(program: &Program, a: Means, b: Means) -> bool {
    let place = |x| query::definition(program, x);
    a == b || matches!((a, b), (Means::Local(_), Means::Local(_))) && place(a) == place(b)
}

/// Whether the punned label at `place` stands for `of` as a label, and not as
/// the value.
fn is_label(view: &View, place: Place, of: Means) -> bool {
    let named = query::meaning_at(&view.program, &view.sources, place.0, place.1);
    named.is_none_or(|x| !is_same(&view.program, x.means, of))
}

/// What has the name `to` where the rename would write it: what a renamed name
/// would then mean, or what a use of `to` means that would then mean what is
/// renamed, or what one place would declare a second time.
fn taken(of: &Mentions, is_alias: bool, to: &str) -> Option<Means> {
    let program = &of.view.program;
    let name = program.names.find(to)?;
    if !is_alias {
        if let Some(other) = query::beside(program, of.of, name) {
            return Some(other);
        }
    }
    let is_member = match of.of {
        Means::Field { .. } => true,
        Means::Decl(decl) => {
            let decl = &program.decls[decl];
            decl.parent.is_some() || decl.holder.is_some()
        }
        _ => false,
    };
    // A member is always written after its owner.
    if is_member && !is_alias {
        return None;
    }
    let is_it = |x: Means| is_same(program, x, of.of);
    // The one of the two names that a place sees first.
    let nearest = |place: Place| {
        let mut seen = query::names_at(program, place.0, place.1).into_iter();
        seen.find(|x| x.name == name || is_it(x.means))
            .map(|x| x.means)
    };
    let is_plain = |x: &Place| !is_qualified(&of.view, *x);
    let uses = of.found.iter().filter(|x| !x.defines).map(|x| x.place);
    let hidden = uses.filter(is_plain).filter_map(nearest);
    let hidden = { hidden }.find(|x| !is_it(*x));
    let twice = || {
        let files: HashSet<FileId> = of.found.iter().map(|x| x.place.0).collect();
        files.into_iter().find_map(|file| {
            let blocks = program
                .frames
                .get(&file)
                .into_iter()
                .flat_map(|x| x.values());
            let blocks = blocks.filter_map(|x| x.block);
            let scopes = blocks.chain([program.files[file].scope]);
            let both = |scope: ScopeId| {
                let names = &program.scopes[scope].names;
                let other = query::target(names.get(&name)?.target)?;
                let mut all = names.values().filter_map(|x| query::target(x.target));
                all.any(is_it).then_some(other).filter(|x| !is_it(*x))
            };
            { scopes }.find_map(both)
        })
    };
    let captured = || {
        let files: HashSet<FileId> = of.found.iter().map(|x| x.place.0).collect();
        let others = program.uses.iter().filter(|(at, x)| {
            files.contains(&at.0)
                && !is_it(x.means)
                && query::name_of(program, x.means) == Some(to)
                && is_plain(at)
        });
        let mut others = others.filter(|x| nearest(*x.0).is_some_and(is_it));
        others.next().map(|x| x.1.means)
    };
    hidden.or_else(twice).or_else(captured)
}

/// Whether what is before the name at `place` says whose it is.
fn is_qualified(view: &View, place: Place) -> bool {
    let line = view
        .text(place.0)
        .split('\n')
        .nth(place.1.line as usize - 1);
    let before = line.and_then(|x| x.get(..place.1.col as usize - 1));
    before.is_some_and(|x| x.ends_with(['.', ':']))
}

/// Where `of` is defined, as a message says it.
fn said_at(view: &View, of: Means) -> String {
    match query::definition(&view.program, of) {
        Some((file, pos)) => {
            let source = &view.sources[file];
            format!(", at {}:{}:{}", source.file_name(), pos.line, pos.col)
        }
        None => String::new(),
    }
}
