//! An `export fn`, which a host calls by its name with its arguments in JSON
//! and which answers in JSON.
//!
//! So its name is exported once in a program, and each of its types is one
//! known type that crosses as JSON. A `host fn` of a program goes the other
//! way: some hosts answer one in JSON, and [`host`] notes what keeps them
//! from it.

use nomi_syntax::ast::{ExternFunc, FuncDef, NodeKind, Param, TypeParam};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::declare::Declaring;
use crate::diagnostic::{Diagnostic, Problem};
use crate::infer::Infer;
use crate::known::Item;
use crate::made::Given;
use crate::names::Name;
use crate::program::{Meaning, Program};
use crate::related::Beside;
use crate::scope::dependencies_first;
use crate::source::{Extent, Sources};
use crate::types::TypeKind;

/// What a host cannot call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Uncallable {
    Generic {
        function: Box<str>,
    },
    /// `part` has a type that is no one known type.
    Open {
        part: Box<str>,
        ty: TypeId,
    },
    /// `part` holds a value of `inner` that JSON cannot say.
    Crosses {
        part: Box<str>,
        ty: TypeId,
        inner: TypeId,
        interface: Name,
        /// Whether a `derive` could make it.
        derives: bool,
    },
    /// A function of the name `function` that `by` exports.
    Twice {
        function: Box<str>,
        by: Box<str>,
    },
}

impl Uncallable {
    pub fn message(&self, program: &Program) -> String {
        match self {
            Uncallable::Generic { function } => format!(
                "exported function `{function}` cannot be generic: a host calls it with JSON \
                 values of one known type"
            ),
            Uncallable::Open { part, ty } => format!(
                "{part} has type `{}`, which is not concrete: a host passes JSON values of one \
                 known type",
                program.display(*ty)
            ),
            Uncallable::Crosses {
                part,
                ty,
                inner,
                interface,
                ..
            } => {
                let (inner, ty) = (program.display(*inner), program.display(*ty));
                let what = match inner == ty {
                    true => format!("`{inner}`"),
                    false => format!("`{inner}`, in `{ty}`,"),
                };
                let interface = program.text(*interface);
                format!("{part} cannot cross as JSON: {what} does not implement `{interface}`")
            }
            Uncallable::Twice { function, by } => format!(
                "exported function `{function}` is already exported by {by}: a host calls \
                 exported functions by name, so each name is exported once"
            ),
        }
    }

    pub(crate) fn hints(&self, program: &Program) -> Vec<String> {
        match self {
            Uncallable::Generic { .. } => vec![
                "declare it with concrete types, as a wrapper over the generic function".into(),
            ],
            Uncallable::Crosses {
                inner,
                interface,
                derives: true,
                ..
            } => vec![format!(
                "add `derive {} for {}`",
                program.text(*interface),
                program.display(*inner)
            )],
            Uncallable::Crosses { .. } => vec![
                "a parameter's type must implement `FromJson` and a result's `ToJson`: std \
                 implements both for Int, Float, String, Bool, List, Vector, Set, Option, Result \
                 and Map with String keys, and a struct or enum the program declares can derive \
                 them"
                    .into(),
            ],
            _ => Vec::new(),
        }
    }
}

/// Reports what keeps a host from calling the function `decl` of `file`.
pub(crate) fn export(declared: &mut Declaring<'_>, file: FileId, decl: DeclId, x: &FuncDef) {
    let function = x.name.clone();
    if let Some(TypeParam { pos, .. }) = x.type_params.first() {
        let problem = Problem::Uncallable(Uncallable::Generic { function });
        return declared.report(file, *pos, 0, problem);
    }
    let Meaning::Function(of) = declared.program.meaning(decl) else {
        return;
    };
    let Some(ty) = declared.program.types.as_func(of.ty).cloned() else {
        return;
    };
    let place = declared.program.decls[decl].pos;
    let mut wrong = Vec::new();
    for (i, (param, &ty)) in x.params.iter().zip(&*ty.params).enumerate() {
        let written = param
            .type_annotation
            .as_ref()
            .map(|x| Extent::from(&x.head));
        let at = written.unwrap_or(param.pos.into());
        let part = part_of(i, param, "exported", &function);
        wrong.extend(crosses(declared, ty, Item::FromJson, part).map(|x| (at, x)));
    }
    if !declared.program.is_item(ty.ret, Item::Unit) {
        let written = x.return_type_expr.as_ref().map(|x| Extent::from(&x.head));
        let at = written.unwrap_or(place.into());
        let part = format!("the result of exported function `{function}`");
        wrong.extend(crosses(declared, ty.ret, Item::ToJson, part).map(|x| (at, x)));
    }
    for (at, what) in wrong {
        declared.report_to(file, at.start, at.end, Problem::Uncallable(what));
    }
}

/// Notes whether a host that answers in JSON can answer `decl`, a `host fn`
/// of a program: its arguments go out and the answer comes in.
pub(crate) fn host(declared: &mut Declaring<'_>, decl: DeclId, x: &ExternFunc) {
    let of = &declared.program.decls[decl];
    if &*declared.sources[of.file].package == "std" || of.holder.is_some() {
        return;
    }
    let Meaning::Function(of) = declared.program.meaning(decl) else {
        return;
    };
    let Some(ty) = declared.program.types.as_func(of.ty).cloned() else {
        return;
    };
    let params = x.params.iter().zip(&*ty.params).enumerate();
    let mut wrong = None;
    for (i, (param, &ty)) in params {
        let part = part_of(i, param, "host", &x.name);
        wrong = wrong.or_else(|| crosses(declared, ty, Item::ToJson, part));
    }
    if wrong.is_none() && !declared.program.is_item(ty.ret, Item::Unit) {
        let part = format!("the result of host function `{}`", x.name);
        wrong = crosses(declared, ty.ret, Item::FromJson, part);
    }
    let given = Given::Host { crosses: wrong };
    declared.program.given.insert(decl, given);
}

fn part_of(i: usize, param: &Param, kind: &str, function: &str) -> String {
    let named = param.destructure.is_none() && !param.name.is_empty() && !param.type_only;
    match named {
        true => format!("parameter `{}` of {kind} function `{function}`", param.name),
        false => format!("parameter {} of {kind} function `{function}`", i + 1),
    }
}

/// What keeps `part`, a value of `ty`, from crossing as JSON by `how`.
fn crosses(
    declared: &mut Declaring<'_>,
    ty: TypeId,
    how: Item,
    part: String,
) -> Option<Uncallable> {
    let interface = declared.program.known.get(how)?;
    let part = part.into();
    let program = &mut declared.program;
    if !is_one_type(program, ty) {
        return Some(Uncallable::Open { part, ty });
    }
    let inner = stays(program, ty, interface)?;
    let of = program.types.as_named(inner).map(|x| x.0);
    let of = of.map(|x| program.decls[x].file);
    Some(Uncallable::Crosses {
        part,
        ty,
        inner,
        interface: program.decls[interface].name,
        derives: of.is_some_and(|x| *declared.sources[x].package != *"std"),
    })
}

/// Whether `ty` has no type parameter and no interface in it.
fn is_one_type(program: &Program, ty: TypeId) -> bool {
    let mut one = true;
    program.types.walk(ty, &mut |kind| {
        one &= match kind {
            TypeKind::Param(_) | TypeKind::Var(_) | TypeKind::Conjunction(_) => false,
            TypeKind::Named(decl, _) => {
                program.decls[*decl].kind != crate::program::DeclKind::Interface
            }
            _ => true,
        };
    });
    one
}

/// The innermost part of `ty` that does not implement `interface`.
fn stays(program: &mut Program, ty: TypeId, interface: DeclId) -> Option<TypeId> {
    let args = program.types.as_named(ty).map(|x| x.1.to_vec());
    for arg in args.unwrap_or_default() {
        if let Some(found) = stays(program, arg, interface) {
            return Some(found);
        }
    }
    let has = Infer::default().implements(program, ty, interface, &mut Vec::new());
    (!has).then_some(ty)
}

/// Reports the functions that an earlier file exports too.
pub(crate) fn names(declared: &mut Declaring<'_>, sources: &Sources) {
    let mut seen: Vec<(&str, FileId, Pos)> = Vec::new();
    for file in dependencies_first(sources, &declared.program) {
        for node in &sources[file].tree {
            let NodeKind::FuncDef(x) = &node.kind else {
                continue;
            };
            if !x.export {
                continue;
            }
            let decl = declared.program.by_node.get(&(file, node.head.id));
            let pos = decl.map_or(node.head.pos, |x| declared.program.decls[*x].pos);
            let Some(&(_, first, there)) = seen.iter().find(|y| y.0 == &*x.name) else {
                seen.push((&x.name, file, pos));
                continue;
            };
            if first != file {
                let what = Uncallable::Twice {
                    function: x.name.clone(),
                    by: sources[first].file_name().into(),
                };
                let at = |pos| Extent::of_name(pos, &x.name);
                let found = Diagnostic::new(file, at(pos), Problem::Uncallable(what));
                let beside = Beside::Exported((&*x.name).into());
                let found = found.beside(first, at(there), beside);
                declared.program.diagnostics.push(found);
            }
        }
    }
}
