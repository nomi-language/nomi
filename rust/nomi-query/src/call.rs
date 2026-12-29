//! What a call runs.

use nomi_check::arena::{DeclId, FileId};
use nomi_check::elaborate::{Call, Reach, Through};
use nomi_check::program::{ImplOrigin, Program, Shape};
use nomi_check::source::Sources;
use nomi_syntax::ast::{self, Binary, FieldAccess, NodeId, Unary};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::place::{name_at, nodes_at, Around};

/// What the checker decided of the call whose callee is the name at `pos`, or
/// of the function that the name is as a value.
pub fn call_at<'p>(
    program: &'p Program,
    sources: &Sources,
    file: FileId,
    pos: Pos,
) -> Option<&'p Call> {
    let (own, call) = named_at(sources, file, pos)?;
    let record = |of: NodeId| {
        let steps = &program.elaboration;
        let key = (file, of);
        steps.calls.get(&key).or(steps.references.get(&key))
    };
    call.and_then(record).or_else(|| record(own))
}

/// Whether the name at `pos` is the callee of a call, as `f` is in `f(x)` and
/// in `x |> mod.f()`.
pub fn is_callee(sources: &Sources, file: FileId, pos: Pos) -> bool {
    named_at(sources, file, pos).is_some_and(|x| x.1.is_some())
}

/// The node of the function that the name at `pos` is, and the call of it.
fn named_at(sources: &Sources, file: FileId, pos: Pos) -> Option<(NodeId, Option<NodeId>)> {
    let (start, _) = name_at(&sources[file], pos)?;
    let path = nodes_at(&sources[file], start);
    // The callee is the name, or an access that ends in it.
    let named = path
        .iter()
        .position(|x| match cast::<FieldAccess>(x.shape) {
            Some(access) => access.field.head.pos == start,
            // The name of `.Full` is after its dot.
            None if x.shape.name() == "DotVariant" => x.head.pos.right(1) == start,
            None => x.head.pos == start && matches!(x.shape.name(), "Ident" | "TypeIdent"),
        })?;
    let own = path[named].head.id;
    let call = path[..named].last();
    let is_callee = |x: &&Around| cast::<ast::Call>(x.shape).is_some_and(|x| x.func.head.id == own);
    Some((own, call.filter(is_callee).map(|x| x.head.id)))
}

/// The function of an impl that the operator at `pos` runs. Nothing for one
/// that the value's shape or a `derive` answers.
pub fn operator_at(program: &Program, sources: &Sources, file: FileId, pos: Pos) -> Option<DeclId> {
    let path = nodes_at(&sources[file], pos);
    let mut operators = path.iter().rev().filter(|x| {
        let op = cast::<Binary>(x.shape).map(|x| x.op);
        let op = op.or_else(|| cast::<Unary>(x.shape).map(|x| x.op));
        let at = x.head.pos;
        op.is_some_and(|op| {
            at.line == pos.line && (at.col..at.right(op.0.len()).col).contains(&pos.col)
        })
    });
    let key = (file, operators.next()?.head.id);
    let steps = &program.elaboration;
    let through = steps.operators.get(&key);
    let through = through.or_else(|| steps.calls.get(&key)?.through.as_ref())?;
    let Shape::Interface { members, .. } = &program.type_decl(through.interface)?.shape else {
        return None;
    };
    // The function that an impl must have.
    let has_default = |x: DeclId| program.member(x).is_some_and(|x| x.has_default);
    let member = members.iter().copied().find(|&x| !has_default(x))?;
    let runs = runs(program, through, member)?;
    program.decls[runs].node.map(|_| runs)
}

/// The function of an impl that `call` runs, when it is of an interface's
/// function and the type of the value says which.
pub fn runs_for(program: &Program, call: &Call) -> Option<DeclId> {
    runs(program, call.through.as_ref()?, call.decl?)
}

/// The function that gives the literal whose tag is at `pos` its value.
pub fn literal_at(program: &Program, sources: &Sources, file: FileId, pos: Pos) -> Option<DeclId> {
    let (start, tag) = name_at(&sources[file], pos)?;
    // The literal's own place is where its text starts, after the tag.
    let text = start.right(tag.len());
    let path = nodes_at(&sources[file], text);
    let is_it = |x: &&Around| x.shape.name() == "TaggedString" && x.head.pos == text;
    let literal = path.iter().find(is_it)?;
    let read = program.elaboration.tagged.get(&(file, literal.head.id))?;
    let interface = program.type_decl(program.impls[read.by].interface?)?;
    let Shape::Interface { members, .. } = &interface.shape else {
        return None;
    };
    // `CheckedLiteral` has `build` after what checks the text.
    Some(program.runs(read.by, *members.last()?))
}

fn runs(program: &Program, through: &Through, member: DeclId) -> Option<DeclId> {
    match through.reach? {
        // No text has the impl of a type that prints as its name.
        Reach::Impl(x) if program.impls[x].origin == ImplOrigin::NameOnlyDebug => None,
        Reach::Impl(block) => Some(program.runs(block, member)),
        Reach::Structure | Reach::Held | Reach::Instance => None,
    }
}
