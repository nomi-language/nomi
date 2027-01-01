//! Where the type of a value is declared.

use nomi_check::program::{Label, Means};
use nomi_query as query;
use serde_json::Value;

use crate::definition::spots;
use crate::reading::At;
use crate::view::Written;

/// The answer to `textDocument/typeDefinition`: the declaration of the type of
/// what the name at `at` is, of what a function answers, or of what the
/// parameter that a label names takes.
pub fn type_definition(at: &At) -> Value {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let of = match query::meaning_at(program, sources, at.file, at.pos) {
        Some(x) => query::type_declared(program, sources, at.file, x),
        None => match query::label_at(program, sources, at.file, at.pos) {
            Some(Label::Parameter { ty, .. }) => query::declared(program, ty),
            _ => None,
        },
    };
    let found = of.map(|x| spots(&at.view, Means::Decl(x)));
    Written::new(&at.view).locations(found.into_iter().flatten())
}
