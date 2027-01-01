//! Each `todo` and `dbg` of a file. A check takes both, `nomi build` refuses
//! a program with either, and an editor warns of each one.

use nomi_syntax::ast::{Dbg, Ident, Node, Todo};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::FileId;
use crate::program::Program;
use crate::source::Sources;

pub enum Leftover<'s> {
    /// With the reason that is written after it.
    Todo(Option<&'s str>),
    /// With what it shows, which a stage of a pipe has none of.
    Dbg(Option<&'s Node>),
}

/// Those of `file`, in the order of the text. A bare `todo` that a binding
/// has the name of reads that.
pub fn leftovers<'s>(
    sources: &'s Sources,
    program: &Program,
    file: FileId,
) -> Vec<(Pos, Leftover<'s>)> {
    let mut found = Vec::new();
    for node in &sources[file].tree {
        walk(node.view(), &mut |head, shape| {
            let pos = head.map(|x| x.pos).unwrap_or_default();
            if let Some(x) = cast::<Todo>(shape) {
                let reason = x.reason.as_deref().map(|x| &*x.kind.value);
                let reason = reason.filter(|x| !x.is_empty());
                found.push((pos, Leftover::Todo(reason)));
            } else if let Some(x) = cast::<Dbg>(shape) {
                found.push((pos, Leftover::Dbg(x.expr.as_deref())));
            } else if cast::<Ident>(shape).is_some_and(|x| &*x.name == "todo")
                && !program.uses.contains_key(&(file, pos))
            {
                found.push((pos, Leftover::Todo(None)));
            }
            true
        });
    }
    found.sort_by_key(|x| (x.0.line, x.0.col));
    found
}
