//! Functions' types.

use nomi_syntax::ast::{
    Node, NodeKind, Param as WrittenParam, TypeExpr, TypeKind as Written, TypeParam,
    WhereConstraint,
};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::diagnostic::{Case, Diagnostic, Problem};
use crate::known::Item;
use crate::mispattern::Mispattern;
use crate::misshapen::Misshapen;
use crate::names::is_pascal_case;
use crate::program::{DeclKind, Function, Meaning, Untyped};
use crate::types::{FuncType, TypeKind};

use super::annotation::{Bare, Env};
use super::{Declaring, Part, Wheres};

/// A function as written, host or not.
struct WrittenFunction<'a> {
    type_params: &'a [TypeParam],
    params: &'a [WrittenParam],
    ret: Returned<'a>,
    wheres: &'a [WhereConstraint],
    context: String,
}

/// What a function returns.
enum Returned<'a> {
    /// The type written, or `Unit` with none.
    Written(Option<&'a TypeExpr>),
    /// What the keyword that declares it makes.
    Made(Item),
}

fn written(node: &Node) -> Option<WrittenFunction<'_>> {
    match &node.kind {
        NodeKind::FuncDef(x) => Some(WrittenFunction {
            type_params: &x.type_params,
            params: &x.params,
            ret: Returned::Written(x.return_type_expr.as_deref()),
            wheres: &x.where_clauses,
            context: format!("function '{}'", x.name),
        }),
        NodeKind::ExternFunc(x) => Some(WrittenFunction {
            type_params: &x.type_params,
            params: &x.params,
            ret: Returned::Written(x.return_type_expr.as_deref()),
            wheres: &x.where_clauses,
            context: format!("host function '{}'", x.name),
        }),
        NodeKind::KeywordDecl(x) if &*x.keyword == "phrase" => Some(WrittenFunction {
            type_params: &[],
            params: &x.params,
            ret: Returned::Made(Item::Phrase),
            wheres: &[],
            context: String::new(),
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
        let mut free = self.program.new_decls();
        free.retain(|&x| self.program.decls[x].holder.is_none());
        for decl in free {
            let env = self.outer_env(decl);
            self.function(&env, decl, &[]);
        }
    }

    /// The type of one function or `once`. `outer` is its impl's parameters,
    /// which `env` holds too.
    pub(super) fn function(&mut self, env: &Env, decl: DeclId, outer: &[ParamId]) {
        let Some(Part::Node(node)) = self.part(decl) else {
            return;
        };
        let once = match &node.kind {
            NodeKind::OnceBinding(x) => Some(match &x.type_annotation {
                Some(ty) => self.resolve(env, ty, Bare::Filled),
                None => {
                    self.program.untyped.push(Untyped { decl, slot: 0 });
                    None
                }
            }),
            NodeKind::EmbedDecl(_) => Some(self.made(Item::Files)),
            NodeKind::KeywordDecl(x) if &*x.keyword == "noun" => Some(self.made(Item::Noun)),
            _ => None,
        };
        if let Some(ty) = once {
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
            Returned::Written(Some(ret)) => self.resolve(&env, ret, Bare::Filled),
            Returned::Written(None) => Some(self.unit()),
            Returned::Made(item) => self.made(item),
        };
        let wheres = self.where_bounds(&env, x.wheres, &x.context);
        let holder = self.program.decls[decl].holder;
        self.signature_names(
            env.file,
            decl,
            (x.type_params, &own),
            (&params, ret, &wheres),
        );
        // An interface names the functions of its impls.
        if holder.is_none_or(|x| self.program.impls[x].interface.is_none()) {
            self.names_answer(decl, ret);
        }
        let ret = ret.unwrap_or_else(|| self.unknown());
        let ty = self.function_type(FuncType {
            params: params.into(),
            ret,
            defaults: x.params.iter().filter(|x| x.default.is_some()).count() as u32,
            wheres: wheres.into(),
        });
        let outer = outer.iter().copied();
        let (mut params, unnamed): (Vec<ParamId>, _) =
            outer.partition(|&x| self.program.types.mentions(ty, x));
        params.extend(own);
        let of = Function {
            params,
            unnamed,
            ty,
        };
        let meaning = Meaning::Function(of);
        self.program.set_meaning(decl, meaning);
    }

    /// Reports each type parameter a function writes that is named as no type
    /// is, or that its signature does not name, so that no call says what it
    /// is.
    pub(super) fn signature_names(
        &mut self,
        file: FileId,
        decl: DeclId,
        (written, own): (&[TypeParam], &[ParamId]),
        (params, ret, wheres): (&[TypeId], Option<TypeId>, &Wheres),
    ) {
        for x in written.iter().filter(|x| !is_pascal_case(&x.name)) {
            let problem = Problem::NameCase {
                what: "type parameter",
                name: x.name.clone(),
                case: Case::Pascal,
                of_function: true,
            };
            self.report(file, x.pos, 0, problem);
        }
        let Some(ret) = ret else {
            return;
        };
        let types = &self.program.types;
        let mut whole = params.iter().chain([&ret]);
        if own.is_empty() || whole.any(|x| *types.kind(*x) == TypeKind::Unknown) {
            return;
        }
        let mut used: Vec<ParamId> = Vec::new();
        let mut next: Vec<TypeId> = params.iter().copied().chain([ret]).collect();
        // What a bound of a parameter that is known names is known too.
        while let Some(ty) = next.pop() {
            types.walk(ty, &mut |kind| {
                let TypeKind::Param(param) = kind else {
                    return;
                };
                if used.contains(param) {
                    return;
                }
                used.push(*param);
                let more = wheres.iter().filter(|x| x.0 == *param);
                let bounds = more.flat_map(|x| x.1.iter());
                for bound in types.params[*param].bounds.iter().chain(bounds) {
                    let args = types.as_named(*bound).map(|x| x.1);
                    next.extend(args.unwrap_or_default());
                }
            });
        }
        for (x, param) in written.iter().zip(own) {
            if is_pascal_case(&x.name) && !used.contains(param) {
                let problem = Problem::UnusedTypeParam {
                    name: self.program.types.params[*param].name,
                    function: self.program.decls[decl].name,
                };
                self.report(file, x.pos, 0, problem);
            }
        }
    }

    /// Holds a function to a name with a `?` exactly when it returns `Bool`.
    pub(super) fn names_answer(&mut self, decl: DeclId, ret: Option<TypeId>) {
        let Some(ret) = ret else {
            return;
        };
        let of = &self.program.decls[decl];
        let (file, pos) = (of.file, of.pos);
        let name = self.program.text(of.name);
        let named = self.program.types.as_named(ret);
        let answers = named.is_some_and(|x| self.program.known.is(x.0, Item::Bool));
        if name.ends_with('?') == answers {
            return;
        }
        let name = name.into();
        let problem = match answers {
            true => Problem::MissingQuestionMark { name },
            false => Problem::StrayFunctionMark { name, ret },
        };
        self.report(file, pos, 0, problem);
    }

    /// The type of std that a declaration's keyword makes a value of.
    fn made(&mut self, item: Item) -> Option<TypeId> {
        let decl = self.program.known.get(item)?;
        Some(self.program.types.named(decl, &[]))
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

    /// The type a parameter writes. One written as a variant alone, `fn
    /// f(None)`, is an error, also where a type has the name.
    pub(crate) fn param_type(
        &mut self,
        env: &Env,
        param: &WrittenParam,
        ty: &TypeExpr,
    ) -> Option<TypeId> {
        match &ty.kind {
            Written::SimpleType(x) if param.type_only => {
                if self.variant_param(env, ty.head.pos, &x.name) {
                    return None;
                }
            }
            _ => {}
        }
        self.resolve(env, ty, Bare::Filled)
    }

    fn variant_param(&mut self, env: &Env, pos: Pos, text: &str) -> bool {
        let Some(name) = self.program.names.find(text) else {
            return false;
        };
        let found = self.program.lookup(env.scope, name);
        let found = found.and_then(|x| x.target.decl());
        let of = found.map(|x| &self.program.decls[x]);
        // One that an import names, or that every file has, may stand alone.
        let alone = of.is_some_and(|x| x.kind == DeclKind::Variant && x.file != env.file);
        let owners = match alone {
            true => Vec::new(),
            false => self.program.enums_with(env, name),
        };
        let owner = owners.into_iter().next();
        if owner.is_none() && !alone {
            return false;
        }
        let is_type = self.type_named(env, None, text).is_some();
        let (problem, help) = match owner {
            Some(owner) if !is_type => {
                let help =
                    format!("to take the value, write `_: {owner}`, or `name: {owner}` to use it");
                let owner = self.program.names.intern(&owner);
                let what = Mispattern::BareVariant { name, owner };
                (Problem::Pattern(what), Some(help))
            }
            owner => {
                let what = Misshapen::ParamIsVariant {
                    name: text.into(),
                    owner: owner.map(Into::into),
                    is_type,
                };
                (Problem::Misshapen(what), None)
            }
        };
        let found = Diagnostic::new(env.file, pos, problem).helped(help, None);
        self.program.diagnostics.push(found);
        true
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
                self.param_type(env, param, ty)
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
            } else {
                // The error is of what stands before the last name.
                self.program.diagnostics.truncate(before);
                let (name, width) = (x.module.clone(), x.module.len());
                self.report(
                    env.file,
                    head.head.pos,
                    width,
                    Problem::UnknownType { name },
                );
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
