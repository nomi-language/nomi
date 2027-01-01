//! Where what a name stands for is defined.

use nomi_check::arena::{DeclId, FileId};
use nomi_check::program::{Label, Means};
use nomi_query::{self as query, Place};
use nomi_syntax::ast::ImportStmt;
use nomi_syntax::shape::cast;
use serde_json::Value;

use crate::reading::At;
use crate::view::{Spot, View, Written};

/// The answer to `textDocument/definition`.
pub fn definition(at: &At) -> Value {
    Written::new(&at.view).locations(defined(at))
}

/// Where the name at `at` leads. A punned label, `Point{x:}`, leads to its
/// field and to its value. A call of an interface's function leads to the
/// impl that answers it, when the type of the value says which, and an
/// operator to its function.
fn defined(at: &At) -> Vec<Spot> {
    let view = &*at.view;
    let (program, sources) = (&view.program, &view.sources);
    let named = query::meaning_at(program, sources, at.file, at.pos);
    let label = match query::label_at(program, sources, at.file, at.pos) {
        Some(Label::Field(x)) => {
            let place = query::definition(program, x.means);
            place.map(|place| view.spot(place, x.means))
        }
        Some(Label::Parameter { of, name, .. }) => of.and_then(|of| {
            let place = query::parameter(program, sources, of, name)?;
            let len = program.text(name).len();
            Some(Spot { place, len })
        }),
        None => None,
    };
    let Some(named) = named else {
        let operator = || query::operator_at(program, sources, at.file, at.pos);
        let operator = || {
            let means = Means::Decl(operator()?);
            Some(view.spot(query::definition(program, means)?, means))
        };
        return label.or_else(operator).into_iter().collect();
    };
    // The name in a pattern that a punned label binds is defined there.
    if label.is_some() && named.defines {
        return label.into_iter().collect();
    }
    let own = match named.means {
        Means::Decl(decl) if named.defines => {
            let of = &program.decls[decl];
            let interface = of.holder.and_then(|x| program.impls[x].interface);
            let member = interface.and_then(|x| program.members.get(&(x, of.name)));
            Means::Decl(member.copied().unwrap_or(decl))
        }
        Means::Decl(decl) => Means::Decl(runs(view, (at.file, named.pos), decl)),
        // `std` in `import std::io` leads where the import does.
        Means::Directory(_) => match imported(at) {
            Some(file) => Means::Module(file),
            None => return Vec::new(),
        },
        means => means,
    };
    label.into_iter().chain(spots(view, own)).collect()
}

/// What runs where `decl` is named at `place`: the impl's function for an
/// interface's, where the type of the value says which, and the function that
/// reads a literal for its tag.
pub fn runs(view: &View, place: Place, decl: DeclId) -> DeclId {
    let (program, sources) = (&view.program, &view.sources);
    let call = || query::call_at(program, sources, place.0, place.1);
    let read = query::literal_at(program, sources, place.0, place.1);
    // What a `derive` writes is no place to go to from the interface.
    let is_written = |x: &DeclId| program.decls[*x].node.is_some();
    let runs = read.or_else(|| query::runs_for(program, call()?).filter(is_written));
    runs.unwrap_or(decl)
}

/// The file that the import at `at` names.
fn imported(at: &At) -> Option<FileId> {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let path = query::nodes_at(&sources[at.file], at.pos);
    let import = path.iter().find_map(|x| cast::<ImportStmt>(x.shape))?;
    let means = |pos| query::meaning_at(program, sources, at.file, pos).map(|x| x.means);
    let mut segments = import.module_path.iter().rev();
    segments.find_map(|x| match means(x.pos())? {
        Means::Module(file) => Some(file),
        _ => None,
    })
}

/// Every place that defines `of`. A function that a `derive` writes is where
/// that names the interface.
pub fn spots(view: &View, of: Means) -> Vec<Spot> {
    let program = &view.program;
    match of {
        Means::Module(file) => vec![Spot::top(file)],
        Means::Decl(decl) if program.decls[decl].node.is_none() => {
            let block = program.decls[decl].holder;
            block.map(|x| view.of_impl(x)).into_iter().collect()
        }
        _ => {
            let sites = sites(view, of).into_iter();
            sites.map(|x| view.spot(x, of)).collect()
        }
    }
}

/// Every place in the text that defines `of` by its name. The type parameters
/// of a `derive` for a generic type have none: the checker makes them.
pub fn sites(view: &View, of: Means) -> Vec<Place> {
    let mut sites = query::sites(&view.program, of);
    if let Means::Param(_) = of {
        let name = query::name_of(&view.program, of);
        sites.retain(|x| view.name(*x) == name);
    }
    sites
}
