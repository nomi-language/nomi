//! The calls of a function, and the calls that it makes.
//!
//! A call is one whose callee is the function's name. A function that is
//! passed as a value is not called. What makes a call is a function, a test or
//! a `once`. An item says what it is of by its file and the place of its name,
//! and the server keeps nothing between the requests.

use std::collections::BTreeMap;
use std::path::Path;

use nomi_check::arena::{DeclId, FileId};
use nomi_check::program::{DeclKind, Means};
use nomi_query::{self as query, Place};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::definition::runs;
use crate::reading::{At, Reader};
use crate::references::{mentions, Mentions};
use crate::symbols::{callables, Symbol};
use crate::view::{Spot, View, Written};

/// The answer to `textDocument/prepareCallHierarchy`.
pub fn prepare(at: &At) -> Value {
    let item = named(at).and_then(|x| Items::new(&at.view).of_function(x));
    item.map_or(Value::Null, |x| json!([x]))
}

/// The function that the name at `at` stands for.
fn named(at: &At) -> Option<DeclId> {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let named = query::meaning_at(program, sources, at.file, at.pos)?;
    called(&at.view, (at.file, named.pos), named.means)
}

/// The function that `means` is at `place`.
fn called(view: &View, place: Place, means: Means) -> Option<DeclId> {
    let Means::Decl(decl) = means else {
        return None;
    };
    let decl = runs(view, place, decl);
    let of = &view.program.decls[decl];
    let is_function = matches!(of.kind, DeclKind::Function | DeclKind::HostFunction);
    (is_function && of.node.is_some()).then_some(decl)
}

/// The items of one answer, with the parts of each file that make them.
struct Items<'v> {
    view: &'v View,
    written: Written<'v>,
    files: BTreeMap<FileId, Vec<Symbol>>,
}

impl<'v> Items<'v> {
    fn new(view: &'v View) -> Items<'v> {
        Items {
            view,
            written: Written::new(view),
            files: BTreeMap::new(),
        }
    }

    /// What makes calls in `file`, in the order of its text.
    fn all(&mut self, file: FileId) -> &[Symbol] {
        let tree = &self.view.sources[file].tree;
        self.files.entry(file).or_insert_with(|| callables(tree))
    }

    /// The one with its name at `place`.
    fn at(&mut self, (file, pos): Place) -> Option<Symbol> {
        let mut all = self.all(file).iter();
        all.find(|x| x.at.start == pos).cloned()
    }

    /// The one that the text at `place` is in.
    fn around(&mut self, (file, pos): Place) -> Option<Symbol> {
        let mut all = self.all(file).iter();
        let is_in = |x: &&Symbol| x.whole.start <= pos && pos < x.whole.end;
        all.find(is_in).cloned()
    }

    fn of_function(&mut self, decl: DeclId) -> Option<Value> {
        let of = &self.view.program.decls[decl];
        let place = (of.file, of.pos);
        let symbol = self.at(place)?;
        self.item(of.file, &symbol)
    }

    fn item(&mut self, file: FileId, of: &Symbol) -> Option<Value> {
        let mut item = of.json(self.written.lines(file));
        item["uri"] = self.written.uri(file)?.into();
        Some(item)
    }
}

/// The answer to `callHierarchy/incomingCalls` for the item at `at`. The calls
/// are those of the project of the file at `path`, or those of that folder.
pub fn incoming(reader: &Reader, at: &At, path: &Path) -> Value {
    let Some(decl) = named(at) else {
        return Value::Null;
    };
    let mut out = BTreeMap::new();
    for Mentions { view, of, found } in mentions(reader, at, path, Means::Decl(decl)) {
        let mut items = Items::new(&view);
        let places = found.iter().filter(|x| !x.defines).map(|x| x.place);
        for (file, pos) in places.filter(|x| query::is_callee(&view.sources, x.0, x.1)) {
            let Some(caller) = items.around((file, pos)) else {
                continue;
            };
            let Some(item) = items.item(file, &caller) else {
                continue;
            };
            let range = items.written.range(view.spot((file, pos), of)).json();
            let key = (item["uri"].to_string(), caller.at.start);
            let call = out.entry(key).or_insert((item, Vec::new()));
            call.1.push(range);
        }
    }
    let calls = out.into_values();
    calls
        .map(|(item, ranges)| json!({"from": item, "fromRanges": ranges}))
        .collect()
}

/// The answer to `callHierarchy/outgoingCalls` for the item at `at`: what it
/// calls, in the order of its text.
pub fn outgoing(at: &At) -> Value {
    let (view, file) = (&*at.view, at.file);
    let mut items = Items::new(view);
    let Some(whole) = items.at((file, at.pos)).map(|x| x.whole) else {
        return Value::Null;
    };
    let uses = view
        .program
        .uses
        .iter()
        .filter(|(place, _)| place.0 == file && whole.start <= place.1 && place.1 < whole.end);
    let mut uses: Vec<(Pos, Means)> = uses.map(|(place, x)| (place.1, x.means)).collect();
    uses.sort_unstable_by_key(|x| x.0);
    let mut out: Vec<(DeclId, Value, Vec<Value>)> = Vec::new();
    for (pos, means) in uses {
        if !query::is_callee(&view.sources, file, pos) {
            continue;
        }
        let Some(decl) = called(view, (file, pos), means) else {
            continue;
        };
        let spot: Spot = view.spot((file, pos), means);
        let range = items.written.range(spot).json();
        if let Some(call) = out.iter_mut().find(|x| x.0 == decl) {
            call.2.push(range);
        } else if let Some(item) = items.of_function(decl) {
            out.push((decl, item, vec![range]));
        }
    }
    let calls = out.into_iter();
    calls
        .map(|(_, item, ranges)| json!({"to": item, "fromRanges": ranges}))
        .collect()
}
