//! What implements an interface, or one of its functions.

use nomi_check::arena::DeclId;
use nomi_check::program::{DeclKind, ImplOrigin, Means};
use nomi_query as query;
use serde_json::Value;

use crate::reading::At;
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
        _ => of_member(&at.view, decl),
    };
    Written::new(&at.view).locations(found)
}

/// The functions that implement `decl`, when it is a function of an interface.
pub fn of_member(view: &View, decl: DeclId) -> Vec<Spot> {
    let of = &view.program.decls[decl];
    let interface = of.parent.filter(|_| of.kind == DeclKind::Member);
    interface.map_or(Vec::new(), |x| of_interface(view, x, Some(decl)))
}

/// The functions of the impls of `interface`, those for its function `member`
/// alone when there is one. A `derive` that writes an impl stands for all of
/// them. Std's impls are listed when the program has none of its own.
fn of_interface(view: &View, interface: DeclId, member: Option<DeclId>) -> Vec<Spot> {
    let program = &view.program;
    let impls = query::impls_of(program, interface);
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
                let places = functions.map(|&x| (program.decls[x].file, program.decls[x].pos));
                found.extend(places.map(|x| view.spot(x)));
            }
            ImplOrigin::Derive => {
                found.push(view.spot(query::written_at(program, &view.sources, id)))
            }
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
