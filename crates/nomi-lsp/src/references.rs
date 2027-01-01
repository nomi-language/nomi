//! Every place that names one thing, which is what references, highlights and
//! a rename are made of.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use nomi_check::arena::FileId;
use nomi_check::program::{Decl, Means};
use nomi_query::{self as query, Place};
use serde_json::{json, Value};

use crate::definition::sites;
use crate::implementation;
use crate::reading::{At, Reader};
use crate::view::{Spot, View, Written};

/// A name that stands for the thing asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mention {
    pub place: Place,
    /// Whether it is defined there.
    pub defines: bool,
}

/// The mentions that one program has, in the order of its files.
pub struct Mentions {
    pub view: Arc<View>,
    /// What they stand for there.
    pub of: Means,
    pub found: Vec<Mention>,
}

/// Every mention in the project of what `of` is in the program at `at`, whose
/// file is at `path`. What a body defines is named in its own file alone, and
/// the name of a module is each file's own, since its import gives it. So is
/// the label of a record, which no declaration joins to another.
pub fn mentions(reader: &Reader, at: &At, path: &Path, of: Means) -> Vec<Mentions> {
    let is_own = matches!(
        of,
        Means::Local(_) | Means::Param(_) | Means::Module(_) | Means::Directory(_)
    ) || query::is_of_record(&at.view.program, of);
    if is_own {
        let found = in_file(at, of);
        let view = at.view.clone();
        return vec![Mentions { view, of, found }];
    }
    let Some(name) = query::name_of(&at.view.program, of) else {
        return Vec::new();
    };
    let parts = reader.project(path, name).into_iter();
    let parts = parts.filter_map(|part| {
        let of = translated(&at.view, of, &part.view)?;
        let found = within(&part.view, &part.files, of);
        Some(Mentions {
            view: part.view,
            of,
            found,
        })
    });
    parts.collect()
}

/// The mentions of `of` in the file of `at`. A directory's name in one import
/// is the only one of it: `std` in the next import is another name.
pub fn in_file(at: &At, of: Means) -> Vec<Mention> {
    let mut found = within(&at.view, &[at.file], of);
    if let Means::Directory(_) = of {
        let name = query::name_at(&at.view.sources[at.file], at.pos);
        found.retain(|x| name.is_some_and(|name| x.place.1 == name.0));
    }
    found
}

/// The mentions of `of` in `files`. An import defines the name that it gives.
/// The `self` of `import shop.{self}` is no name of the module, and the type
/// `self` in an interface is one of the interface. The label of a record's
/// field defines nothing.
pub fn within(view: &View, files: &[FileId], of: Means) -> Vec<Mention> {
    let program = &view.program;
    let sites = match of {
        // A file is no place that names it.
        Means::Module(_) => Vec::new(),
        // What comes with a type has no name in the text.
        Means::Decl(x) if program.decls[x].node.is_none() => Vec::new(),
        _ => sites(view, of),
    };
    let is_module = matches!(of, Means::Module(_));
    let is_defined = !query::is_of_record(program, of);
    let labels = query::arguments_of(program, &view.sources, of);
    let uses = query::uses_of(program, of).into_iter();
    let uses = uses.chain(labels);
    let imported = |x: &Place| program.files[x.0].imported.iter().any(|y| y.pos == x.1);
    let is_self = |x: &Place| is_module && view.name(*x) == Some("self");
    let uses = uses.filter(|x| !sites.contains(x) && !is_self(x));
    let uses = uses.map(|x| (x, imported(&x)));
    let all: BTreeSet<Mention> = uses
        .chain(sites.iter().map(|x| (*x, is_defined)))
        .filter(|x| files.contains(&x.0 .0))
        .map(|(place, defines)| Mention { place, defines })
        .collect();
    all.into_iter().collect()
}

/// What `of`, of the program `from`, is in the program `to`: what is defined
/// at the same place under the same name. What the checker makes for a
/// declaration, as `option_from` of a subtype, is at the place of that.
fn translated(from: &Arc<View>, of: Means, to: &Arc<View>) -> Option<Means> {
    if Arc::ptr_eq(from, to) {
        return Some(of);
    }
    let (file, pos) = query::definition(&from.program, of)?;
    let file = to.file(&from.path(file)?)?;
    let name = query::name_of(&from.program, of)?;
    if matches!(of, Means::Decl(x) if from.program.decls[x].node.is_none()) {
        let mut made = to.program.decls.iter().filter(|x| x.1.node.is_none());
        let is_it = |x: &Decl| (x.file, x.pos) == (file, pos) && to.program.text(x.name) == name;
        return Some(Means::Decl(made.find(|x| is_it(x.1))?.0));
    }
    query::defined_at(&to.program, file, pos, name)
}

/// The answer to `textDocument/references`. Of a function that an interface
/// declares, the functions of its impls are references too.
pub fn references(reader: &Reader, at: &At, path: &Path, with_definition: bool) -> Value {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let Some(named) = query::meaning_at(program, sources, at.file, at.pos) else {
        return Value::Null;
    };
    let mut out = BTreeMap::new();
    let mut add = |view: &View, spots: &mut dyn Iterator<Item = Spot>| {
        if let Value::Array(all) = Written::new(view).locations(spots) {
            let key = |x: &Value| {
                let start = &x["range"]["start"];
                let number = |x: &Value| x.as_u64().unwrap_or_default();
                let uri = x["uri"].as_str().unwrap_or_default().to_string();
                (uri, number(&start["line"]), number(&start["character"]))
            };
            out.extend(all.into_iter().map(|x| (key(&x), x)));
        }
    };
    let of = named.means;
    for Mentions { view, of, found } in mentions(reader, at, path, of) {
        let found = found.iter().filter(|x| with_definition || !x.defines);
        add(&view, &mut found.map(|x| view.spot(x.place, of)));
    }
    if let Means::Decl(decl) = of {
        let impls = implementation::of_member(&at.view, decl);
        add(&at.view, &mut impls.into_iter());
    }
    out.into_values().collect()
}

/// The answer to `textDocument/documentHighlight`.
pub fn highlights(at: &At) -> Value {
    const READ: u8 = 2;
    const WRITE: u8 = 3;
    let (program, sources) = (&at.view.program, &at.view.sources);
    let Some(named) = query::meaning_at(program, sources, at.file, at.pos) else {
        return Value::Null;
    };
    let of = named.means;
    let mut written = Written::new(&at.view);
    let found = in_file(at, of).into_iter();
    // Each part of a module's path names it, and the path is one place.
    let spots: BTreeMap<Spot, bool> = found
        .map(|x| (at.view.spot(x.place, of), x.defines))
        .collect();
    let spots = spots.into_iter().map(|(spot, defines)| {
        json!({
            "range": written.range(spot).json(),
            "kind": if defines { WRITE } else { READ },
        })
    });
    spots.collect()
}
