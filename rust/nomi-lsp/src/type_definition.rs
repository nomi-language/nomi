//! Where the type of a value is declared.

use nomi_check::program::Means;
use nomi_query as query;
use serde_json::Value;

use crate::definition::spots;
use crate::reading::At;
use crate::view::Written;

/// The answer to `textDocument/typeDefinition`: the declaration of the type of
/// what the name at `at` is, or of what a function answers.
pub fn type_definition(at: &At) -> Value {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let named = query::meaning_at(program, sources, at.file, at.pos);
    let of = named.and_then(|x| query::type_declared(program, sources, at.file, x));
    let found = of.map(|x| spots(&at.view, Means::Decl(x)));
    Written::new(&at.view).locations(found.into_iter().flatten())
}
