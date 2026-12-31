//! The syntax of what a program declares.

use nomi_check::arena::DeclId;
use nomi_check::program::Program;
use nomi_check::source::{Source, Sources};
use nomi_query::{nodes_at, Around};
use nomi_syntax::ast::{
    Binding, EnumDef, EnumVariant, ExternFunc, ExternType, FuncDef, InterfaceDef, InterfaceMethod,
    KeywordDecl, Lambda, NodeKind, Param, StructDef, StructField, Syntax, TypeAlias, TypeDef,
    TypeExpr, TypeParam, WhereConstraint,
};
use nomi_syntax::shape::{cast, Shape, View};
use nomi_syntax::token::Pos;

/// The nodes that `decl` is written in, from the one of the file to its own.
/// None for one that no text writes.
pub fn declaration<'a>(
    program: &Program,
    sources: &'a Sources,
    decl: DeclId,
) -> Option<Vec<Around<'a>>> {
    let of = &program.decls[decl];
    let node = of.node?;
    let mut path = nodes_at(&sources[of.file], of.pos);
    let own = path.iter().position(|x| x.head.id == node)?;
    path.truncate(own + 1);
    Some(path)
}

/// Each name, with its own annotation and its default.
#[derive(Clone, Copy)]
pub struct Function<'a> {
    pub name: &'a str,
    pub type_params: &'a [TypeParam],
    pub params: &'a [Param],
    pub ret: Option<&'a TypeExpr>,
    /// What it answers when no annotation says it: a `phrase` is written with
    /// none. Nothing for a signature that is to show no more than is written.
    pub answers: &'static str,
    pub wheres: &'a [WhereConstraint],
    pub export: bool,
    /// Whether an interface declares it.
    pub is_member: bool,
}

impl<'a> Function<'a> {
    pub fn of(shape: &'a dyn Shape) -> Option<Function<'a>> {
        if let Some(x) = cast::<FuncDef>(shape) {
            return Some(Function {
                name: &x.name,
                type_params: &x.type_params,
                params: &x.params,
                ret: x.return_type_expr.as_deref(),
                answers: "Unit",
                wheres: &x.where_clauses,
                export: x.export,
                is_member: false,
            });
        }
        if let Some(x) = cast::<ExternFunc>(shape) {
            return Some(Function {
                name: &x.name,
                type_params: &x.type_params,
                params: &x.params,
                ret: x.return_type_expr.as_deref(),
                answers: "Unit",
                wheres: &x.where_clauses,
                export: false,
                is_member: false,
            });
        }
        if let Some(x) = cast::<KeywordDecl>(shape) {
            return Some(Function {
                name: &x.name,
                type_params: &[],
                params: &x.params,
                ret: x.return_type_expr.as_deref(),
                answers: "Phrase",
                wheres: &[],
                export: false,
                is_member: false,
            });
        }
        let x = cast::<InterfaceMethod>(shape)?;
        Some(Function {
            name: &x.name,
            type_params: &x.type_params,
            params: &x.params,
            ret: x.return_type_expr.as_deref(),
            answers: "Unit",
            wheres: &x.where_clauses,
            export: false,
            is_member: true,
        })
    }
}

/// The lambda that the name at `pos` is bound to.
pub fn bound_lambda(source: &Source, pos: Pos) -> Option<&Lambda> {
    let path = nodes_at(source, pos);
    let binding = path.iter().rev().find(|x| x.head.pos == pos)?;
    match &cast::<Binding>(binding.shape)?.value.kind {
        NodeKind::Lambda(x) => Some(x),
        _ => None,
    }
}

/// The type parameters and the `where` clauses of a declaration.
pub fn generics(shape: &dyn Shape) -> (&[TypeParam], &[WhereConstraint]) {
    if let Some(x) = Function::of(shape) {
        return (x.type_params, x.wheres);
    }
    macro_rules! either {
        ($($kind:ty: $params:ident),*) => {
            $(if let Some(x) = cast::<$kind>(shape) {
                return (&x.$params, &x.where_clauses);
            })*
        };
    }
    either! {
        StructDef: type_params, EnumDef: type_params, TypeDef: type_params,
        TypeAlias: type_params, InterfaceDef: type_params, ExternType: type_params,
        nomi_syntax::ast::ImplBlock: generics, nomi_syntax::ast::ImplConformance: generics
    }
    (&[], &[])
}

/// The innermost record of a kind around `pos` that `is_it` is true of, as a
/// parameter of a function or of a lambda, and the node that has it.
pub fn record_at<'a, T: Shape>(
    source: &'a Source,
    pos: Pos,
    is_it: impl Fn(&T) -> bool,
) -> Option<(Around<'a>, &'a T)> {
    let mut path = nodes_at(source, pos);
    while let Some(around) = path.pop() {
        let mut found = None;
        around.shape.fields(&mut |_, view| {
            records(view, &mut |x: &'a T| {
                if found.is_none() && is_it(x) {
                    found = Some(x);
                }
            })
        });
        if let Some(found) = found {
            return Some((around, found));
        }
    }
    None
}

/// The records of a kind that a field holds, and nothing below another node.
fn records<'a, T: Shape>(view: View<'a>, visit: &mut dyn FnMut(&'a T)) {
    match view {
        View::Record(shape) => {
            if let Some(x) = cast::<T>(shape) {
                visit(x);
            }
        }
        View::List(list) => list.each(&mut |view| records(view, visit)),
        _ => {}
    }
}

/// The field of a struct, of a variant or of a record that is written at
/// `pos`.
pub fn field_at(source: &Source, pos: Pos) -> Option<&StructField> {
    let path = nodes_at(source, pos);
    let mut fields = path.iter().rev().filter(|x| x.head.pos == pos);
    fields.find_map(|x| cast::<StructField>(x.shape))
}

/// The variant `name` of `of`.
pub fn variant<'a>(of: &'a EnumDef, name: &str) -> Option<&'a Syntax<EnumVariant>> {
    of.variants.iter().find(|x| &*x.kind.name == name)
}
