//! Whether an impl is what its interface asks for.
//!
//! An impl's own type parameters are fixed inside it, so where the interface
//! asks for `T` its function takes `T` and nothing else. The type parameters
//! of the interface's function are for each call to choose, so each is one of
//! the impl's function, and no two are the same one; which one it is goes
//! into [`Implements`]. An interface's own parameter that the header gives no
//! argument for is whatever the functions write, the same in all of them.

use nomi_syntax::ast::{ImplBlock, Node, NodeKind, Param};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ParamId, TypeId};
use crate::conformance::{Nonconforming, Nonconformity};
use crate::declare::annotation::Env;
use crate::diagnostic::{Diagnostic, Problem};
use crate::elaborate::{Implements, Step};
use crate::infer::Mode;
use crate::program::DeclKind;
use crate::program::{Function, ImplHead, Meaning, Member, Shape};
use crate::scope::head_name;
use crate::types::TypeKind;

use super::Checker;
use crate::related::Beside;
use crate::source::Extent;

/// The impl that is checked.
struct Conforming<'c> {
    interface: DeclId,
    self_param: ParamId,
    /// The interface's type parameters.
    params: Vec<ParamId>,
    /// What the header gives each, or a variable for what the functions
    /// write.
    args: Vec<TypeId>,
    /// `args`, as a message shows them.
    shown: Vec<TypeId>,
    head: &'c ImplHead,
    /// The type as the header writes it.
    written: Box<str>,
}

impl<'a> Checker<'_, 'a> {
    pub(super) fn conforms(&mut self, env: Env, node: &'a Node, x: &'a ImplBlock) {
        let Some(id) = self.impl_at(env.file, node.head.id) else {
            return;
        };
        let program = self.program();
        let Some(interface) = program.impls[id].interface else {
            return;
        };
        // Of a type that nothing declares, only the functions' names count.
        let head = program.head(id).cloned().unwrap_or_else(|| ImplHead {
            params: Vec::new(),
            receiver: program.types.unknown(),
            args: Vec::new(),
            written: false,
        });
        let Some(of) = program.type_decl(interface) else {
            return;
        };
        let Shape::Interface {
            self_param,
            members,
        } = &of.shape
        else {
            return;
        };
        let (self_param, members, params) = (*self_param, members.clone(), of.params.clone());
        let written = x.receiver.as_deref().and_then(head_name);
        let written = written.map_or(String::new(), |x| x.1).into();
        self.in_body(env, |c| {
            let own = c.program().types.params_of(&params);
            let holes = c.body.infer.arguments(&mut c.declared.program, &params);
            let given = head.args.iter().filter(|_| head.written);
            let given: Vec<Option<TypeId>> = given.copied().collect();
            let or = |others: &[TypeId]| -> Vec<TypeId> {
                let given = given.iter().copied().chain(std::iter::repeat(None));
                let both = given.zip(others);
                both.map(|(x, &other)| x.unwrap_or(other)).collect()
            };
            let of = Conforming {
                interface,
                self_param,
                args: or(&holes),
                shown: or(&own),
                params,
                head: &head,
                written,
            };
            let functions = x.items.iter().filter_map(|item| match &item.kind {
                NodeKind::FuncDef(x) => Some((item, &x.params)),
                NodeKind::ExternFunc(x) => Some((item, &x.params)),
                _ => None,
            });
            let mut supplied = Vec::new();
            for (item, params) in functions {
                let file = c.file();
                let decl = c
                    .declared
                    .program
                    .by_node
                    .get(&(file, item.head.id))
                    .copied();
                if let Some(decl) = decl {
                    supplied.push(c.program().decls[decl].name);
                    c.conforming_function(&of, decl, item, params);
                }
            }
            // `impl Interface for Type`
            let to = x.receiver.as_deref().map(|x| x.head.span.end);
            let header = Extent {
                start: node.head.pos,
                end: to.unwrap_or_default(),
            };
            if !c.program().is_subtype(head.receiver) {
                for member in members {
                    let name = c.program().decls[member].name;
                    if !supplied.contains(&name) {
                        c.not_supplied(&of, header, member);
                    }
                }
            }
        });
    }

    fn nonconforming(
        &mut self,
        of: &Conforming<'_>,
        at: impl Into<Extent>,
        decl: DeclId,
        how: Nonconformity,
    ) {
        let what = Nonconforming {
            interface: of.interface,
            ty: of.written.clone(),
            function: self.program().decls[decl].name,
            how,
        };
        let beside = match what.how {
            Nonconformity::Renamed { .. } => Some(Beside::Asked(what.function)),
            Nonconformity::Missing | Nonconformity::Unmet { .. } | Nonconformity::Closed { .. } => {
                Some(Beside::LeftOut(what.function))
            }
            _ => None,
        };
        let program = &self.declared.program;
        let member = program.members.get(&(of.interface, what.function));
        let member = member.map(|&x| &program.decls[x]);
        let member =
            member.filter(|x| x.file == self.file() || !self.declared.sources.is_std(x.file));
        let place = member.map(|x| (x.file, x.pos));
        let name = self.text(what.function).to_string();
        let mut found = Diagnostic::new(self.file(), at, Problem::Nonconforming(Box::new(what)));
        if let (Some(beside), Some((file, pos))) = (beside, place) {
            found = found.beside(file, Extent::of_name(pos, &name), beside);
        }
        self.program().diagnostics.push(found);
    }

    /// The same, with the function that the interface asks for.
    fn unlike_asked(
        &mut self,
        of: &Conforming<'_>,
        (pos, decl): (Pos, DeclId),
        member: &Member,
        how: Nonconformity,
    ) {
        let declared = &mut *self.declared;
        let shown = declared.member_type(of.interface, member, of.head.receiver, &of.shown);
        let program = &self.declared.program;
        let mut help = None;
        if let Some(has) = shown.and_then(|x| program.types.as_func(x)) {
            let args: Vec<String> = of.shown.iter().map(|&x| program.display(x)).collect();
            let args = match args.is_empty() || !of.head.written {
                true => String::new(),
                false => format!("<{}>", args.join(", ")),
            };
            help = Some(format!(
                "interface '{}{args}' requires `{}`",
                program.text(program.decls[of.interface].name),
                program.signature(decl, member, has, |x| program.display(x))
            ));
        }
        let what = Nonconforming {
            interface: of.interface,
            ty: of.written.clone(),
            function: program.decls[decl].name,
            how,
        };
        self.problem_helped(pos, Problem::Nonconforming(Box::new(what)), help, None);
    }

    fn conforming_function(
        &mut self,
        of: &Conforming<'_>,
        decl: DeclId,
        item: &'a Node,
        written: &'a [Param],
    ) {
        let pos = item.head.pos;
        let name = self.program().decls[decl].name;
        let member = self.program().members.get(&(of.interface, name)).copied();
        let member = member.map(|x| self.program().meaning(x).clone());
        let Some(Meaning::Member(member)) = member else {
            return self.nonconforming(of, pos, decl, Nonconformity::Extra);
        };
        let defaulted = member.has_default || member.host;
        if defaulted && !member.open && self.withheld(of, &member).is_none() {
            return self.nonconforming(of, pos, decl, Nonconformity::Final);
        }
        let Meaning::Function(function) = self.program().meaning(decl).clone() else {
            return;
        };
        let Some(has) = self.program().types.as_func(function.ty).cloned() else {
            return;
        };
        if has.params.len() != member.params.len() {
            let (have, want) = (has.params.len(), member.params.len());
            let how = Nonconformity::Count { have, want };
            return self.unlike_asked(of, (pos, decl), &member, how);
        }
        let is_self = |c: &mut Self, x: TypeId| matches!(c.program().types.kind(x), TypeKind::Param(x) if *x == of.self_param);
        let mut receiver = of.head.receiver;
        if let Some(i) = member.params.iter().position(|&x| is_self(self, x)) {
            receiver = has.params[i];
        }
        let declared = &mut *self.declared;
        // A type that nothing declares has no name to show.
        let named = match declared.program.types.kind(receiver) {
            TypeKind::Unknown => declared.program.types.param(of.self_param),
            _ => receiver,
        };
        let shown = declared.member_type(of.interface, &member, named, &of.shown);
        let asked = declared.member_type(of.interface, &member, receiver, &of.args);
        let (Some(shown), Some(asked)) = (shown, asked) else {
            return;
        };
        let program = &mut self.declared.program;
        let vars = self.body.infer.arguments(program, &member.type_params);
        let asked = program.types.substitute(asked, &member.type_params, &vars);
        let types = &program.types;
        let (Some(shown), Some(asked)) =
            (types.as_func(shown).cloned(), types.as_func(asked).cloned())
        else {
            return;
        };
        let own: Vec<ParamId> = {
            let own = function.params.iter().chain(&function.unnamed);
            let own = own.filter(|x| !of.head.params.contains(x));
            own.copied().collect()
        };
        for (i, (&have, &want)) in has.params.iter().zip(&asked.params).enumerate() {
            let at = i + 1;
            let on_self = is_self(self, member.params[i]);
            if !on_self {
                self.named_alike(of, decl, &member, i, &written[i]);
                let differs = !self.matches(want, have, &vars, &own);
                // What the interface's caller gives goes in as a `have`.
                let narrows = self.narrower(have, want).filter(|_| !differs);
                if differs || narrows.is_some() {
                    let want = shown.params[i];
                    let how = Nonconformity::Param {
                        at,
                        have,
                        want,
                        narrows,
                    };
                    self.unlike_asked(of, (pos, decl), &member, how);
                }
            } else if !self.attempt(Mode::Strict, of.head.receiver, have) {
                let want = of.head.receiver;
                let how = Nonconformity::SelfParam { at, have, want };
                self.unlike_asked(of, (pos, decl), &member, how);
            }
        }
        // A return type that nothing declares is read as Unit, so that error
        // is beside the unknown type's.
        let have = match self.is_refused(has.ret) {
            true => self.unit(),
            false => has.ret,
        };
        let differs = !self.matches(asked.ret, have, &vars, &own);
        let narrows = self.narrower(asked.ret, have).filter(|_| !differs);
        if differs || narrows.is_some() {
            let want = shown.ret;
            let how = Nonconformity::Return {
                have,
                want,
                narrows,
            };
            self.unlike_asked(of, (pos, decl), &member, how);
        }
        let stands = member.type_params.iter().zip(&vars);
        let stands = stands.filter_map(|(&x, &var)| Some((x, self.stands_for(var, &own)?)));
        let stands: Vec<(ParamId, ParamId)> = stands.collect();
        self.asks_more(of, pos, decl, (&member, &function), &stands);
        if !member.type_params.is_empty() && matches!(item.kind, NodeKind::FuncDef(_)) {
            self.note(
                item.head.id,
                Step::Implements(Implements { params: stands }),
            );
        }
    }

    /// Reports a parameter that a call by name could not name as the
    /// interface does. `_name` says that the body does not read it.
    fn named_alike(
        &mut self,
        of: &Conforming<'_>,
        decl: DeclId,
        member: &Member,
        i: usize,
        written: &Param,
    ) {
        let Some(want) = member.param_names[i] else {
            return;
        };
        let have = written.name.strip_prefix('_').unwrap_or(&written.name);
        let named = written.destructure.is_none() && !written.type_only;
        if named && *written.name != *self.text(want) && *have != *self.text(want) {
            let have = written.name.as_ref().into();
            let how = Nonconformity::Renamed { have, want };
            self.nonconforming(of, written.pos, decl, how);
        }
    }

    /// Whether `have` is what `want` asks for, with `vars` for the type
    /// parameters of the interface's function and `own` those of the impl's.
    fn matches(&mut self, want: TypeId, have: TypeId, vars: &[TypeId], own: &[ParamId]) -> bool {
        let before = self.body.infer.snapshot();
        let fits = self.unify(Mode::Same, want, have) && {
            let mut seen = Vec::new();
            vars.iter().all(|&var| {
                if self.open(var) {
                    return true;
                }
                let of = self.stands_for(var, own);
                let one = of.is_some_and(|x| !seen.contains(&x));
                seen.extend(of);
                one
            })
        };
        if !fits {
            self.body.infer.rollback(before);
        }
        fits
    }

    /// The one of `own` that `var` is.
    fn stands_for(&mut self, var: TypeId, own: &[ParamId]) -> Option<ParamId> {
        let ty = self.resolved(var);
        match self.program().types.kind(ty) {
            TypeKind::Param(x) if own.contains(x) => Some(*x),
            _ => None,
        }
    }

    /// Reports what the function's `where` asks beyond the interface's.
    fn asks_more(
        &mut self,
        of: &Conforming<'_>,
        pos: Pos,
        decl: DeclId,
        (member, function): (&Member, &Function),
        stands: &[(ParamId, ParamId)],
    ) {
        let types = &self.program().types;
        let wheres = types.as_func(function.ty).map(|x| x.wheres.clone());
        for (param, bounds) in wheres.unwrap_or_default() {
            let of_impl = of.head.params.contains(&param);
            // What the caller has checked, of the impl's own parameter and
            // of each that it stands for.
            let mut asked = Vec::new();
            if of_impl {
                asked.push(param);
                let ty = self.program().types.param(param);
                let given = of.params.iter().zip(&of.shown);
                asked.extend(given.filter(|x| *x.1 == ty).map(|x| *x.0));
            } else if let Some(x) = stands.iter().find(|x| x.1 == param) {
                asked.push(x.0);
            } else {
                continue;
            }
            let wheres = member.wheres.iter().filter(|x| asked.contains(&x.0));
            let mut has: Vec<TypeId> = wheres.flat_map(|x| x.1.iter().copied()).collect();
            for param in asked {
                has.extend(&self.program().types.params[param].bounds);
            }
            let has: Vec<DeclId> = {
                let has = has
                    .into_iter()
                    .filter_map(|x| self.program().as_interface(x));
                has.map(|x| x.0).collect()
            };
            for bound in bounds {
                let Some((bound, _)) = self.program().as_interface(bound) else {
                    continue;
                };
                if !has.contains(&bound) {
                    let param = self.program().types.params[param].name;
                    let how = Nonconformity::Asks {
                        param,
                        bound,
                        of_impl,
                    };
                    self.nonconforming(of, pos, decl, how);
                }
            }
        }
    }

    /// Why a default is not one that the type gets, if it is not.
    fn withheld(&mut self, of: &Conforming<'_>, member: &Member) -> Option<Nonconformity> {
        let receiver = of.head.receiver;
        let mut asked = member.self_bounds.clone();
        for bound in &mut asked {
            let types = &mut self.program().types;
            *bound = types.substitute(*bound, &of.params, &of.shown);
        }
        let mut missing = asked.clone();
        missing.retain(|&x| {
            let types = &mut self.program().types;
            let about = types.substitute(x, &[of.self_param], &[receiver]);
            !self.meets(receiver, about)
        });
        if !missing.is_empty() {
            let decl = self.named(receiver).map(|x| x.0);
            let decl = decl.filter(|&x| self.program().decls[x].kind == DeclKind::Distinct);
            let over = decl.map(|x| self.over(x));
            return Some(Nonconformity::Unmet {
                missing,
                asked,
                over,
            });
        }
        let (builds, takes_apart) = (member.builds_self, member.takes_self_apart);
        let decl = self.named(receiver).map(|x| x.0);
        let opaque = decl.is_some_and(|x| self.opaque_outside(x).is_some());
        let closed = match opaque {
            true => builds || takes_apart,
            false => builds && self.program().is_ruled(receiver),
        };
        closed.then_some(Nonconformity::Closed {
            builds,
            takes_apart,
            opaque,
        })
    }

    /// Reports the interface's function `decl`, which the impl leaves out,
    /// unless its default answers.
    fn not_supplied(&mut self, of: &Conforming<'_>, at: Extent, decl: DeclId) {
        let Meaning::Member(member) = self.program().meaning(decl).clone() else {
            return;
        };
        let how = if member.has_default {
            self.withheld(of, &member)
        } else if member.host {
            None
        } else {
            let program = self.program();
            let name = program.decls[decl].name;
            let receiver = program.types.as_named(of.head.receiver).map(|x| x.0);
            let own = receiver.and_then(|x| program.members.get(&(x, name)));
            let own = own.and_then(|&x| program.decls[x].holder);
            Some(
                match own.is_some_and(|x| program.impls[x].interface.is_none()) {
                    true => Nonconformity::Owned,
                    false => Nonconformity::Missing,
                },
            )
        };
        if let Some(how) = how {
            self.nonconforming(of, at, decl, how);
        }
    }
}
