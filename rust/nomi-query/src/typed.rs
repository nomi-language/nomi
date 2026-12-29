//! The type that a name leads to.

use nomi_check::arena::{DeclId, FileId, TypeId};
use nomi_check::elaborate::Call;
use nomi_check::program::{Meaning, Means, Program, Shape};
use nomi_check::source::Sources;
use nomi_check::types::TypeKind;

use crate::call::call_at;
use crate::meaning::{definition, field, Named};

/// The declaration of the type that `named`, a name in `file`, leads to: the
/// type it names, past an alias, or that of its value, or that of what a
/// function answers. Nothing for a type that nothing declares, as a tuple's or
/// a function's.
pub fn type_declared(
    program: &Program,
    sources: &Sources,
    file: FileId,
    named: Named,
) -> Option<DeclId> {
    let answered = |ret| {
        let call = call_at(program, sources, file, named.pos);
        call.and_then(|x| given(program, x, ret)).unwrap_or(ret)
    };
    let ty = match named.means {
        Means::Decl(decl) => match program.meaning(decl) {
            Meaning::Type(x) => match x.shape {
                Shape::Alias { target } => target,
                _ => return Some(decl),
            },
            Meaning::Once(ty) => *ty,
            Meaning::Variant(x) => answer(program, x.ty),
            Meaning::Function(x) => answered(answer(program, x.ty)),
            Meaning::Member(x) => answered(x.ret?),
            Meaning::Unknown => return None,
        },
        Means::Local(id) => named.ty.or(program.locals[id].ty)?,
        Means::Field { .. } => {
            let declared = || Some(field(program, definition(program, named.means)?)?.ty);
            named.ty.or_else(declared)?
        }
        Means::Wildcard | Means::Old => named.ty?,
        Means::Module(_) | Means::Directory(_) | Means::Param(_) => return None,
    };
    declared(program, ty)
}

/// The declaration of `ty`.
pub fn declared(program: &Program, ty: TypeId) -> Option<DeclId> {
    match program.types.kind(ty) {
        TypeKind::Named(decl, _) => Some(*decl),
        _ => None,
    }
}

/// What a function of the type `ty` answers, and `ty` when it is another.
fn answer(program: &Program, ty: TypeId) -> TypeId {
    program.types.as_func(ty).map_or(ty, |x| x.ret)
}

/// What the type parameter `ty` is at `call`.
fn given(program: &Program, call: &Call, ty: TypeId) -> Option<TypeId> {
    let TypeKind::Param(param) = *program.types.kind(ty) else {
        return None;
    };
    let own = call.instance.iter().find(|x| x.0 == param).map(|x| x.1);
    own.or_else(|| {
        let through = call.through.as_ref()?;
        let interface = program.type_decl(through.interface)?;
        match interface.shape {
            Shape::Interface { self_param, .. } if self_param == param => Some(through.receiver),
            _ => {
                let at = interface.params.iter().position(|x| *x == param)?;
                through.args.get(at).copied()
            }
        }
    })
}
