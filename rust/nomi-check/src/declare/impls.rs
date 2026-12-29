//! Impls: what each is for, its functions' types, and the interface's
//! arguments it answers with.

use nomi_syntax::ast::{ImplConformance, Node, NodeKind, TypeExpr, TypeKind as Written};

use crate::arena::{DeclId, Id, ImplId, ParamId, TypeId};
use crate::body::pattern::last_name;
use crate::diagnostic::Problem;
use crate::infer::{Infer, Mode};
use crate::known::Item;
use crate::print::spelled;
use crate::program::{DeclKind, Function, Impl, ImplHead, ImplOrigin, Meaning, Means};
use crate::scope::head_name;
use crate::types::FuncType;

use super::annotation::{Bare, Env};
use super::Declaring;

/// The arguments a type or an interface is written with, `T` in `List<T>`.
fn written_args(ty: &TypeExpr) -> &[TypeExpr] {
    match &ty.kind {
        Written::GenericType(x) => &x.params,
        Written::QualifiedType(x) => written_args(&x.member),
        _ => &[],
    }
}

impl<'a> Declaring<'a> {
    /// Every impl's own types, and its functions'.
    pub(super) fn impls(&mut self) {
        let ids: Vec<ImplId> = self.program.impls.ids().collect();
        self.program.heads = vec![None; ids.len()];
        for id in ids {
            let env = self.file_env(self.program.impls[id].file);
            match self.program.impls[id].origin {
                ImplOrigin::Block => self.block(env, id),
                ImplOrigin::TypeBody => self.own_body(id),
                ImplOrigin::Derive | ImplOrigin::NameOnlyDebug => self.derived(env, id),
                ImplOrigin::OwnOptionFrom | ImplOrigin::OptionFrom => self.option_from(id),
            }
        }
    }

    fn set_head(&mut self, id: ImplId, head: ImplHead) {
        self.program.heads[id.index()] = Some(head);
    }

    fn block(&mut self, mut env: Env, id: ImplId) {
        let of = self.program.impls[id].clone();
        let sources = self.sources;
        let tree: &'a [Node] = &sources[of.file].tree;
        let node = tree.iter().find(|x| x.head.id == of.node);
        let Some(NodeKind::ImplBlock(x)) = node.map(|x| &x.kind) else {
            return;
        };
        let Some(written) = x.receiver.as_deref() else {
            return;
        };
        let generics = x.generics.iter();
        let mut params: Vec<ParamId> = generics
            .map(|x| self.make_param(of.file, &x.name, x.pos))
            .collect();
        self.add_params(&mut env, &params);
        self.bounds(&env, &x.generics, &params);
        self.receiver_params(&mut env, &mut params, written);
        let wheres = self.where_bounds(&env, &x.where_clauses, "impl block");
        self.apply_wheres(&wheres);

        for &item in &of.items {
            self.function(&env, item, &params);
        }
        let before = self.program.diagnostics.len();
        let interface = x.interface.as_deref();
        let receiver = match self.bare_receiver(&env, written, interface) {
            true => None,
            false => self.resolve(&env, written, Bare::Filled),
        };
        let mut args = Vec::new();
        if of.interface.is_none() {
            // The scope stage has reported the interface.
            self.all_name_types(&env, interface.map_or(&[][..], written_args), Bare::Filled);
        } else if let Some(interface) = interface {
            let named = self.all_name_types(&env, written_args(interface), Bare::Filled);
            let told = self.program.diagnostics.len();
            let ty = self.resolve(&env, interface, Bare::Allowed);
            let ty = ty.and_then(|ty| self.program.types.as_named(ty));
            args = match (ty, of.interface) {
                (Some((_, args)), _) => args.iter().map(|&x| Some(x)).collect(),
                (None, Some(of)) => self.for_any(&env, of, written_args(interface), &mut params),
                (None, None) => Vec::new(),
            };
            if !named {
                self.program.diagnostics.truncate(told);
            }
        }
        let wrong = self.program.diagnostics.split_off(before);
        if !wrong.is_empty() {
            self.headers.insert((of.file, of.node), wrong);
        }
        if let Some(receiver) = receiver {
            self.set_head(
                id,
                ImplHead {
                    params,
                    receiver,
                    written: interface.is_some_and(|x| !written_args(x).is_empty()),
                    args,
                },
            );
        }
    }

    /// The arguments `written` of an impl of `interface`, one of which names
    /// no type. As in Go, the impl is for any type there, as one of a type
    /// parameter is: the interface's own, which joins `params`.
    fn for_any(
        &mut self,
        env: &Env,
        interface: DeclId,
        written: &[TypeExpr],
        params: &mut Vec<ParamId>,
    ) -> Vec<Option<TypeId>> {
        let own = self.program.type_decl(interface).map(|x| x.params.clone());
        let own = own.filter(|x| x.len() == written.len()).unwrap_or_default();
        let args = own.into_iter().zip(written).map(|(own, written)| {
            let ty = self.resolve(env, written, Bare::Filled);
            Some(ty.unwrap_or_else(|| {
                params.push(own);
                self.program.types.param(own)
            }))
        });
        args.collect()
    }

    /// Reports `impl Display for Box` of a `Box<T>`.
    fn bare_receiver(
        &mut self,
        env: &Env,
        written: &TypeExpr,
        interface: Option<&TypeExpr>,
    ) -> bool {
        let Written::SimpleType(x) = &written.kind else {
            return false;
        };
        let Some(decl) = self.type_named(env, None, &x.name) else {
            return false;
        };
        let params = self.own_params(decl).iter();
        let params: Vec<_> = params.map(|&x| &self.program.types.params[x]).collect();
        let is_alias = self.program.decls[decl].kind == DeclKind::Alias;
        if params.is_empty() || is_alias || params.iter().any(|x| x.default.is_some()) {
            return false;
        }
        let problem = Problem::BareReceiver {
            name: x.name.clone(),
            params: params.iter().map(|x| x.name).collect(),
            interface: interface.map(|x| spelled(x).into()),
        };
        self.report(env.file, written.head.pos, x.name.len(), problem);
        true
    }

    /// The type parameters a block's type brings in: `T` of `impl Iter for
    /// Tree<T>`, which has the bounds `Tree` asks of it.
    fn receiver_params(&mut self, env: &mut Env, params: &mut Vec<ParamId>, written: &TypeExpr) {
        let Some((module, name)) = head_name(written) else {
            return;
        };
        let Some(decl) = self.type_named(env, module, &name) else {
            return;
        };
        let declared = self.own_params(decl).to_vec();
        if declared.is_empty() {
            return;
        }
        let mut targets = Vec::new();
        for arg in written_args(written) {
            let Written::SimpleType(x) = &arg.kind else {
                targets.push(None);
                continue;
            };
            if self.type_named(env, None, &x.name).is_some() {
                targets.push(None);
                continue;
            }
            let name = self.program.names.intern(&x.name);
            let param = env.param(name).unwrap_or_else(|| {
                let param = self.make_param(env.file, &x.name, arg.head.pos);
                self.add_params(env, &[param]);
                params.push(param);
                param
            });
            targets.push(Some(param));
        }
        let pairs = declared.iter().zip(targets);
        let pairs: Vec<(ParamId, ParamId)> = pairs.filter_map(|(&x, y)| Some((x, y?))).collect();
        self.copy_bounds(&pairs);
    }

    /// Gives each second parameter the bounds of the first, about the second
    /// parameters.
    fn copy_bounds(&mut self, pairs: &[(ParamId, ParamId)]) {
        let from: Vec<ParamId> = pairs.iter().map(|x| x.0).collect();
        let to: Vec<ParamId> = pairs.iter().map(|x| x.1).collect();
        let to = self.program.types.params_of(&to);
        for &(source, target) in pairs {
            let source = self.program.types.params[source].clone();
            for bound in source.bounds {
                let bound = self.program.types.substitute(bound, &from, &to);
                let target = &mut self.program.types.params[target];
                if !target.bounds.contains(&bound) {
                    target.bounds.push(bound);
                }
            }
            for text in source.written {
                let target = &mut self.program.types.params[target];
                if !target.written.contains(&text) {
                    target.written.push(text);
                }
            }
        }
    }

    /// The functions in a type's own declaration, which share its type
    /// parameters.
    fn own_body(&mut self, id: ImplId) {
        let of = self.program.impls[id].clone();
        let Some(decl) = of.receiver else {
            return;
        };
        let env = self.env(decl);
        let params = self.own_params(decl).to_vec();
        for &item in &of.items {
            self.function(&env, item, &params);
        }
        let args = self.program.types.params_of(&params);
        let receiver = self.program.types.named(decl, &args);
        self.set_head(
            id,
            ImplHead {
                params,
                receiver,
                args: Vec::new(),
                written: false,
            },
        );
    }

    /// A `derive`, and the `Debug` that prints a type's name. Each type
    /// parameter implements the interface too.
    fn derived(&mut self, mut env: Env, id: ImplId) {
        let of = self.program.impls[id].clone();
        let (Some(decl), Some(interface)) = (of.receiver, of.interface) else {
            return;
        };
        let name = self.program.decls[interface].name;
        let bound = self.program.types.named(interface, &[]);
        // Go looks the bound up by its name in the file, so a file that does
        // not import the interface gets a parameter without it
        // (rust/go-defects.md). It imports std/json for itself.
        let text = self.program.text(name).to_string();
        let known = &self.program.known;
        let named = known.is(interface, Item::ToJson)
            || known.is(interface, Item::FromJson)
            || self.type_named(&env, None, &text) == Some(interface);
        let written = self.derive_of(&of);
        let receiver = written.and_then(|x| x.receiver.as_deref());
        let named_args = receiver.map_or(&[][..], written_args);
        let mut params = Vec::new();
        for (i, declared) in self.own_params(decl).to_vec().into_iter().enumerate() {
            let of_type = &self.program.types.params[declared];
            let name = match named_args.get(i).map(|x| &x.kind) {
                Some(Written::SimpleType(x)) => x.name.to_string(),
                _ => self.program.text(of_type.name).to_string(),
            };
            let param = self.make_param(of.file, &name, of.pos);
            let made = &mut self.program.types.params[param];
            made.written.push(text.clone().into());
            if named {
                made.bounds.push(bound);
            }
            params.push(param);
        }
        if let Some(x) = written {
            self.derive_uses(&env, x, (decl, interface), &params);
            self.add_params(&mut env, &params);
            let wheres = self.where_bounds(&env, &x.where_clauses, "impl block");
            self.apply_wheres(&wheres);
        }
        let args = self.program.types.params_of(&params);
        let receiver = self.program.types.named(decl, &args);
        let head = ImplHead {
            params,
            receiver,
            args: Vec::new(),
            written: false,
        };
        self.made_functions(id, interface, &head);
        self.set_head(id, head);
    }

    /// The `derive` that asks for this impl.
    pub(crate) fn derive_of(&self, of: &Impl) -> Option<&'a ImplConformance> {
        let sources = self.sources;
        let tree: &'a [Node] = &sources[of.file].tree;
        let node = tree.iter().find(|x| x.head.id == of.node);
        match node.map(|x| &x.kind) {
            Some(NodeKind::ImplConformance(x)) => Some(x),
            _ => None,
        }
    }

    /// Notes what the names in a `derive` stand for.
    fn derive_uses(
        &mut self,
        env: &Env,
        x: &ImplConformance,
        (decl, interface): (DeclId, DeclId),
        params: &[ParamId],
    ) {
        let file = env.file;
        let known = |x: &TypeExpr| head_name(x).map(|x| x.1);
        let name = self.program.decls[interface].name;
        let name = Some(self.program.text(name));
        let written = x.interfaces.iter().find(|x| known(x).as_deref() == name);
        if let Some(written) = written {
            let ty = self.program.types.named(interface, &[]);
            self.names_type(file, written, ty);
            self.derive_use(env, written, interface);
        }
        if let Some(receiver) = x.receiver.as_deref() {
            self.derive_use(env, receiver, decl);
            for (arg, &param) in written_args(receiver).iter().zip(params) {
                self.used(file, arg.head.pos, Means::Param(param));
            }
        }
    }

    /// Notes the type `decl` that a `derive` writes, and a module before it.
    fn derive_use(&mut self, env: &Env, written: &TypeExpr, decl: DeclId) {
        let mut pos = written.head.pos;
        if let Written::QualifiedType(x) = &written.kind {
            match x.module.starts_with(char::is_uppercase) {
                // `Json.Error` is one name, noted at both of its parts.
                true => self.used(env.file, pos, Means::Decl(decl)),
                false => self.note_module(env, pos, (&x.module, last_name(written))),
            }
            pos = x.member.head.pos;
        }
        self.used(env.file, pos, Means::Decl(decl));
    }

    /// Types the functions the checker writes for an interface: each has the
    /// type the interface asks of this type.
    fn made_functions(&mut self, id: ImplId, interface: DeclId, head: &ImplHead) {
        let args: Vec<TypeId> = head.args.iter().copied().flatten().collect();
        for item in self.program.impls[id].items.clone() {
            let name = self.program.decls[item].name;
            let member = self.program.members.get(&(interface, name)).copied();
            let Some(Meaning::Member(member)) = member.map(|x| self.program.meaning(x).clone())
            else {
                continue;
            };
            if let Some(ty) = self.member_type(interface, &member, head.receiver, &args) {
                let params = head.params.clone();
                let meaning = Meaning::Function(Function {
                    params,
                    unnamed: Vec::new(),
                    ty,
                });
                self.program.set_meaning(item, meaning);
            }
        }
    }

    /// The conversion into a type from what its values are made of, `None`
    /// for a value its rule refuses.
    fn option_from(&mut self, id: ImplId) {
        let of = self.program.impls[id].clone();
        let Some(decl) = of.receiver else {
            return;
        };
        let params = self.own_params(decl).to_vec();
        let args = self.program.types.params_of(&params);
        let receiver = self.program.types.named(decl, &args);
        let Some(base) = self.program.made_of(receiver) else {
            return;
        };
        let own = of.origin == ImplOrigin::OwnOptionFrom;
        let head = ImplHead {
            params: params.clone(),
            receiver,
            args: if own { Vec::new() } else { vec![Some(base)] },
            written: !own,
        };
        if let Some(interface) = of.interface {
            self.made_functions(id, interface, &head);
        } else if let Some(option) = self.program.known.get(Item::Option) {
            let ret = self.program.types.named(option, &[receiver]);
            let wheres = self.wheres.get(&decl).cloned().unwrap_or_default();
            let ty = self.function_type(FuncType {
                params: [base].into(),
                ret,
                defaults: 0,
                wheres: wheres.into(),
            });
            for item in of.items {
                let params = params.clone();
                let meaning = Meaning::Function(Function {
                    params,
                    unnamed: Vec::new(),
                    ty,
                });
                self.program.set_meaning(item, meaning);
            }
        }
        self.set_head(id, head);
    }

    /// Works out the interface's arguments for each impl that does not write
    /// them, from the types of the functions it writes.
    pub(super) fn impl_args(&mut self) {
        for id in self.program.impls.ids().collect::<Vec<_>>() {
            let Some(interface) = self.program.impls[id].interface else {
                continue;
            };
            let params = self.own_params(interface).to_vec();
            let open = self.program.head(id).is_some_and(|x| x.args.is_empty());
            if params.is_empty() || !open {
                continue;
            }
            let args = self.solve_args(id, interface, &params);
            if let Some(head) = &mut self.program.heads[id.index()] {
                head.args = args;
            }
        }
    }

    fn solve_args(
        &mut self,
        id: ImplId,
        interface: DeclId,
        params: &[ParamId],
    ) -> Vec<Option<TypeId>> {
        let mut infer = Infer::default();
        let args: Vec<TypeId> = params
            .iter()
            .map(|_| infer.argument(self.program))
            .collect();
        let receiver = infer.argument(self.program);
        for item in self.program.impls[id].items.clone() {
            let name = self.program.decls[item].name;
            let member = self.program.members.get(&(interface, name)).copied();
            let Some(Meaning::Member(member)) = member.map(|x| self.program.meaning(x).clone())
            else {
                continue;
            };
            let Meaning::Function(function) = self.program.meaning(item).clone() else {
                continue;
            };
            let Some(asked) = self.member_type(interface, &member, receiver, &args) else {
                continue;
            };
            let asked = infer.instantiate(self.program, asked, &member.type_params);
            let types = &self.program.types;
            let (Some(asked), Some(has)) = (
                types.as_func(asked).cloned(),
                types.as_func(function.ty).cloned(),
            ) else {
                continue;
            };
            // What does not fit is reported where the impl is checked.
            for (&want, &have) in asked.params.iter().zip(&has.params) {
                let _ = infer.unify(self.program, Mode::Same, want, have);
            }
            if member.ret.is_some() {
                let _ = infer.unify(self.program, Mode::Same, asked.ret, has.ret);
            }
        }
        args.into_iter()
            .map(|arg| {
                let ty = infer.resolved(self.program, arg);
                (!self.program.types.has_vars(ty)).then_some(ty)
            })
            .collect()
    }
}
