//! Functions' types.

use nomi_syntax::ast::{
    Node, NodeKind, Param as WrittenParam, TypeExpr, TypeKind as Written, TypeParam,
    WhereConstraint,
};

use crate::arena::{DeclId, ParamId, TypeId};
use crate::diagnostic::Problem;
use crate::program::{Function, Meaning, Untyped};
use crate::types::FuncType;

use super::annotation::{Bare, Env};
use super::{Declaring, Part};

/// A function as written, host or not.
struct WrittenFunction<'a> {
    type_params: &'a [TypeParam],
    params: &'a [WrittenParam],
    ret: Option<&'a TypeExpr>,
    wheres: &'a [WhereConstraint],
    context: String,
}

fn written(node: &Node) -> Option<WrittenFunction<'_>> {
    match &node.kind {
        NodeKind::FuncDef(x) => Some(WrittenFunction {
            type_params: &x.type_params,
            params: &x.params,
            ret: x.return_type_expr.as_deref(),
            wheres: &x.where_clauses,
            context: format!("function '{}'", x.name),
        }),
        NodeKind::ExternFunc(x) => Some(WrittenFunction {
            type_params: &x.type_params,
            params: &x.params,
            ret: x.return_type_expr.as_deref(),
            wheres: &x.where_clauses,
            context: format!("host function '{}'", x.name),
        }),
        _ => None,
    }
}

/// The pattern inside any `as`.
fn without_as(pattern: &Node) -> &Node {
    match &pattern.kind {
        NodeKind::AsPattern(x) => without_as(&x.pattern),
        _ => pattern,
    }
}

fn pattern_shape(pattern: &Node) -> &'static str {
    match &pattern.kind {
        NodeKind::TuplePattern(_) => "tuple",
        NodeKind::StructPattern(_) => "struct",
        NodeKind::EnumPattern(_) => "variant",
        NodeKind::MapPattern(_) => "map",
        NodeKind::ListPattern(_) => "list",
        _ => "destructuring",
    }
}

impl Declaring<'_> {
    /// The types of the functions and the `once`s outside impls.
    pub(super) fn functions(&mut self) {
        let decls = self.program.decls.iter();
        let free = decls.filter(|(_, x)| x.holder.is_none());
        for decl in free.map(|(id, _)| id).collect::<Vec<_>>() {
            let env = self.outer_env(decl);
            self.function(&env, decl, &[]);
        }
    }

    /// The type of one function or `once`. `outer` is its impl's parameters,
    /// which `env` holds too.
    pub(super) fn function(&mut self, env: &Env, decl: DeclId, outer: &[ParamId]) {
        let Some(&Part::Node(node)) = self.parts.get(&decl) else {
            return;
        };
        if let NodeKind::OnceBinding(x) = &node.kind {
            let ty = match &x.type_annotation {
                Some(ty) => self.resolve(env, ty, Bare::Filled),
                None => {
                    self.program.untyped.push(Untyped { decl, slot: 0 });
                    None
                }
            };
            let ty = ty.unwrap_or_else(|| self.unknown());
            self.program.set_meaning(decl, Meaning::Once(ty));
            return;
        }
        let Some(x) = written(node) else {
            return;
        };
        let mut env = env.clone();
        let own = self.function_params(&mut env, x.type_params);
        let params = self.param_types(&env, decl, x.params);
        let ret = match x.ret {
            Some(ret) => self.resolve(&env, ret, Bare::Filled),
            None => Some(self.unit()),
        };
        let ret = ret.unwrap_or_else(|| self.unknown());
        let wheres = self.where_bounds(&env, x.wheres, &x.context);
        let ty = self.function_type(FuncType {
            params: params.into(),
            ret,
            defaults: x.params.iter().filter(|x| x.default.is_some()).count() as u32,
            wheres: wheres.into(),
        });
        let mut params = outer.to_vec();
        params.extend(own);
        let meaning = Meaning::Function(Function { params, ty });
        self.program.set_meaning(decl, meaning);
    }

    /// Makes a function's own type parameters and adds them to `env`.
    pub(super) fn function_params(&mut self, env: &mut Env, written: &[TypeParam]) -> Vec<ParamId> {
        for param in written.iter().filter(|x| x.default.is_some()) {
            let name = self.program.names.intern(&param.name);
            let problem = Problem::FunctionParamDefault { name };
            self.report(env.file, param.pos, 0, problem);
        }
        let params = written.iter();
        let params: Vec<ParamId> = params
            .map(|x| self.make_param(env.file, &x.name, x.pos))
            .collect();
        self.add_params(env, &params);
        self.bounds(env, written, &params);
        params
    }

    pub(super) fn param_types(
        &mut self,
        env: &Env,
        decl: DeclId,
        written: &[WrittenParam],
    ) -> Vec<TypeId> {
        let mut out = Vec::new();
        for (slot, param) in written.iter().enumerate() {
            let ty = if let Some(pattern) = param.destructure.as_deref() {
                match &param.type_annotation {
                    Some(ty) => self.resolve(env, ty, Bare::Allowed),
                    None => self.pattern_type(env, pattern),
                }
            } else if let Some(ty) = &param.type_annotation {
                self.resolve(env, ty, Bare::Filled)
            } else if param.default.is_some() {
                self.program.untyped.push(Untyped { decl, slot });
                None
            } else {
                let name = self.program.names.intern(&param.name);
                self.report(env.file, param.pos, 0, Problem::ParamNeedsType { name });
                None
            };
            out.push(ty.unwrap_or_else(|| self.unknown()));
        }
        out
    }

    /// The type a parameter's pattern names at its head.
    pub(crate) fn pattern_type(&mut self, env: &Env, pattern: &Node) -> Option<TypeId> {
        let pattern = without_as(pattern);
        let pos = pattern.head.pos;
        let shape = pattern_shape(pattern);
        let head = match &pattern.kind {
            NodeKind::EnumPattern(x) => Some(&*x.variant),
            NodeKind::StructPattern(x) => x.type_name.as_deref(),
            _ => None,
        };
        let Some(head) = head.filter(|x| !matches!(x.kind, Written::DotVariantType(_))) else {
            self.report(env.file, pos, 0, Problem::PatternNeedsType { shape });
            return None;
        };
        let before = self.program.diagnostics.len();
        let mut ty = self.resolve(env, head, Bare::Allowed);
        if let (None, Written::QualifiedType(x)) = (ty, &head.kind) {
            // `Shape.Circle(r)` names the variant's enum.
            if let Some(owner) = self.type_named(env, None, &x.module) {
                self.program.diagnostics.truncate(before);
                ty = Some(self.program.types.named(owner, &[]));
            }
        }
        let ty = ty?;
        let needs_args = self.program.types.as_named(ty).is_some_and(|(decl, args)| {
            let params = self.program.type_decl(decl).map_or(0, |x| x.params.len());
            args.len() != params
        });
        if needs_args {
            self.report(env.file, pos, 0, Problem::PatternNeedsArgs { shape });
            return None;
        }
        Some(ty)
    }
}
