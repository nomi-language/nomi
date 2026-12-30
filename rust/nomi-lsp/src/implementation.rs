//! What implements an interface, or one of its functions. What implements a
//! phrase or a noun is its entry in each catalog.

use nomi_check::arena::DeclId;
use nomi_check::program::{DeclKind, ImplOrigin, Means};
use nomi_query as query;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::checker::catalogs;
use crate::position::Lines;
use crate::reading::At;
use crate::uri;
use crate::view::{Spot, View, Written};

/// The answer to `textDocument/implementation`.
pub fn implementation(at: &At) -> Value {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let named = query::meaning_at(program, sources, at.file, at.pos);
    let Some(Means::Decl(decl)) = named.map(|x| x.means) else {
        return Value::Null;
    };
    let found = match program.decls[decl].kind {
        DeclKind::Interface => of_interface(&at.view, decl, None),
        DeclKind::Member => of_member(&at.view, decl),
        _ => return entries(&at.view, decl),
    };
    Written::new(&at.view).locations(found)
}

/// The entries of the phrase or the noun `decl` in the catalogs of its file.
fn entries(view: &View, decl: DeclId) -> Value {
    let of = &view.program.decls[decl];
    let Some(path) = view.path(of.file) else {
        return Value::Null;
    };
    let name = view.program.text(of.name);
    let found: Vec<Value> = catalogs(&view.sources, of.file, &path)
        .filter_map(|(locale, path)| {
            let text = view.sources.catalog_text(of.file, locale)?;
            let mut entries = view.sources.catalog(of.file, locale)?.entries().iter();
            let start = entries.find(|x| x.name == name)?.span.start;
            let end = entries.map(|x| x.span.start).find(|x| *x > start);
            let table = text.get(start..end.unwrap_or(text.len()))?;
            let range =
                Lines::new(text).range(place(text, start), place(text, start + written(table)));
            Some(json!({"uri": uri::of(&path), "range": range.json()}))
        })
        .collect();
    match found.is_empty() {
        true => Value::Null,
        false => found.into(),
    }
}

/// How much of a table is before the blank lines and the comments that end it.
fn written(table: &str) -> usize {
    let mut len = table.len();
    loop {
        let text = table[..len].trim_end();
        let last = text.rfind('\n').map_or(0, |x| x + 1);
        if last == 0 || !text[last..].trim_start().starts_with('#') {
            return text.len();
        }
        len = last;
    }
}

/// Where the byte `at` of `text` is.
fn place(text: &str, at: usize) -> Pos {
    let before = &text[..at];
    let col = at - before.rfind('\n').map_or(0, |x| x + 1);
    Pos::new(before.matches('\n').count() as u32 + 1, col as u32 + 1)
}

/// The functions that implement `decl`, when it is a function of an interface.
pub fn of_member(view: &View, decl: DeclId) -> Vec<Spot> {
    let of = &view.program.decls[decl];
    let interface = of.parent.filter(|_| of.kind == DeclKind::Member);
    interface.map_or(Vec::new(), |x| of_interface(view, x, Some(decl)))
}

/// The functions of the impls of `interface`, those for its function `member`
/// alone when there is one. A `derive` that writes an impl stands for those
/// that an impl must have. Std's impls are listed when the program has none of its own.
fn of_interface(view: &View, interface: DeclId, member: Option<DeclId>) -> Vec<Spot> {
    let program = &view.program;
    let impls = query::impls_of(program, interface);
    let is_derived = member.is_none_or(|x| !program.member(x).is_some_and(|x| x.has_default));
    let is_own = |x: &Spot| view.paths.contains_key(&x.place.0);
    let mut found: Vec<Spot> = Vec::new();
    for id in impls {
        let block = &program.impls[id];
        match block.origin {
            ImplOrigin::Block => {
                let named = |x: &DeclId| {
                    let name = program.decls[*x].name;
                    member.is_none_or(|x| program.decls[x].name == name)
                };
                let functions = block.items.iter().filter(|x| named(x));
                let place = |x: DeclId| (program.decls[x].file, program.decls[x].pos);
                found.extend(functions.map(|&x| view.spot(place(x), Means::Decl(x))));
            }
            ImplOrigin::Derive if !is_derived => {}
            ImplOrigin::Derive => found.push(view.of_impl(id)),
            // These come with a type, and no text writes them.
            ImplOrigin::TypeBody
            | ImplOrigin::NameOnlyDebug
            | ImplOrigin::OwnOptionFrom
            | ImplOrigin::OptionFrom => {}
        }
    }
    if found.iter().any(is_own) {
        found.retain(is_own);
    }
    found.sort_unstable();
    found.dedup();
    found
}
