//! Type arguments that nothing decides.
//!
//! A type parameter that no argument and no use of the result fixes is of no
//! consequence where no value of its type is made: `Ok(1)` has an error type
//! that nothing says, and `List.first([])` finds nothing. It is an error where
//! the function called makes such a value, which its signature shows
//! ([`Checker::makes_values`]), or where the call's own result is one.
//!
//! A later statement may still fix it, so a body asks when it is whole.

use nomi_syntax::ast::{self, Head, Node, NodeId, NodeKind};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{ParamId, TypeId};
use crate::diagnostic::{Diagnostic, Problem};
use crate::elaborate::{Call, Fill, Step};
use crate::known::Item;
use crate::print::spelled;
use crate::program::{DeclKind, LocalKind, Meaning, Shape};
use crate::types::{each_part, TypeKind};

use super::answers::Mark;
use super::syntax::argument;
use super::waits::Wait;
use super::Checker;
use crate::source::Extent;

/// The types a function takes and gives, as it is declared.
struct Signature {
    params: Vec<TypeId>,
    ret: Option<TypeId>,
}

/// Where a call is written.
struct Site<'a> {
    call: &'a ast::Call,
    /// It, or the stages of its pipe before it.
    whole: Extent,
    /// The value piped into it, or into the call it is a part of.
    piped: Option<&'a Node>,
    span: ast::Span,
    /// Whether it is in the value of a binding whose type is reported.
    reported: bool,
}

/// Where a type mentions a parameter.
#[derive(Clone, Copy, Default)]
struct Places {
    in_function: bool,
    /// Two or more levels down.
    deep: bool,
}

impl<'a> Checker<'_, 'a> {
    /// Reports what the calls of this body leave open, and what still waits
    /// for a type.
    pub(super) fn undetermined(&mut self) {
        let waits = std::mem::take(&mut self.body.waits).into_found();
        let mut unwraps: Vec<TypeId> = Vec::new();
        // What a member gives is open because its object is, and is said there.
        let mut members: Vec<TypeId> = Vec::new();
        for (_, wait) in &waits {
            match wait {
                Wait::Unwrap { gives, .. } => unwraps.push(self.resolved(*gives)),
                Wait::Member(x) => members.push(self.resolved(x.gives)),
                Wait::Operator { .. } => {}
            }
        }
        let mut reported: Vec<TypeId> = Vec::new();
        for key in self.body.steps.since(Mark::default()) {
            let Some(Step::Call(call)) = self.body.steps.get(key) else {
                continue;
            };
            let call = call.clone();
            if call.instance.iter().any(|x| self.left_open(x.1).is_some()) {
                self.undetermined_call(key.0, &call, (&unwraps, &members), &mut reported);
            }
        }
        for (node, wait) in waits {
            let (open, gives) = match &wait {
                Wait::Unwrap { gives, .. } => (*gives, *gives),
                Wait::Member(x) => (x.of, x.gives),
                // Its operands are what is open.
                Wait::Operator { .. } => continue,
            };
            let (open, gives) = (self.resolved(open), self.resolved(gives));
            if !self.is_var(open) {
                continue;
            }
            let is_said = reported.contains(&open);
            reported.extend([open, gives]);
            if is_said {
                continue;
            }
            let found = match wait {
                Wait::Unwrap { op, .. } => self.syntax_of(node).map(|(head, _)| {
                    let problem = Problem::UndecidedPayload { op };
                    Diagnostic::new(self.file(), head, problem)
                }),
                Wait::Member(x) => {
                    let problem = self.no_type(x.object);
                    Some(Diagnostic::new(self.file(), x.node, problem))
                }
                Wait::Operator { .. } => None,
            };
            self.loose.extend(found);
        }
    }

    /// The error of `object`, whose type nothing decides.
    fn no_type(&mut self, object: &'a Node) -> Problem {
        let local = self.local_read(object).map(|x| &self.program().locals[x]);
        match local.filter(|x| x.kind == LocalKind::Param) {
            Some(param) => Problem::UntypedParam {
                name: param.name,
                in_item: false,
            },
            None => Problem::UntypedValue {
                value: self.written(object),
            },
        }
    }

    pub(super) fn is_var(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        matches!(self.kind(ty), TypeKind::Var(_))
    }

    /// The variable that is left of `ty`, a type argument: all of it, or what
    /// a function gives that was called without its result being used.
    fn left_open(&mut self, ty: TypeId) -> Option<TypeId> {
        let ty = self.resolved(ty);
        let of = match self.program().types.as_func(ty) {
            Some(f) => f.ret,
            None => ty,
        };
        self.is_var(of).then(|| self.resolved(of))
    }

    fn undetermined_call(
        &mut self,
        at: NodeId,
        call: &Call,
        (unwraps, members): (&[TypeId], &[TypeId]),
        reported: &mut Vec<TypeId>,
    ) {
        let Some(signature) = self.signature(call) else {
            return;
        };
        // In the order the signature first names them.
        let mut params: Vec<ParamId> = Vec::new();
        for &ty in signature.params.iter().chain(&signature.ret) {
            self.program().types.walk(ty, &mut |kind| {
                if let TypeKind::Param(x) = kind {
                    if !params.contains(x) {
                        params.push(*x);
                    }
                }
            });
        }
        let solved = |x: ParamId| call.instance.iter().find(|y| y.0 == x).map(|x| x.1);
        params.retain(|&x| solved(x).is_some());
        let mut open: Vec<(ParamId, TypeId)> = Vec::new();
        let mut bad: Vec<(ParamId, TypeId)> = Vec::new();
        for &param in &params {
            let Some(var) = solved(param).and_then(|x| self.left_open(x)) else {
                continue;
            };
            if members.contains(&var) || open.iter().any(|x| x.1 == var) {
                continue;
            }
            open.push((param, var));
            let whole = self.program().types.param(param);
            let given = signature.ret == Some(whole) && {
                let ty = self.body.values.get(at).copied();
                ty.is_none_or(|x| self.is_var(x))
            };
            let given = given || unwraps.contains(&var);
            let given = given && signature.params.iter().any(|&x| self.mentions(x, param));
            if given || self.makes_values(call, &signature, param) {
                bad.push((param, var));
            }
        }
        if bad.iter().all(|x| reported.contains(&x.1)) {
            return;
        }
        let Some(site) = self.call_site(at, call) else {
            return;
        };
        let carrier = self.carrier(&site, call, &signature, bad[0].0);
        // What an error in the call left open follows from it.
        if carrier.is_none() || site.reported || self.has_error_in(site.span) {
            return;
        }
        reported.extend(bad.iter().map(|x| x.1));
        let name = |c: &Self, x: ParamId| c.declared.program.types.params[x].name;
        let (at, problem) = match carrier.map(|(node, i)| (node, i, self.empty(node))) {
            Some((node, i, Some(literal))) => {
                let ty = self.body.values.get(node.head.id).copied();
                let ty = self.resolved(ty.unwrap_or(signature.params[i]));
                let ty = self.program().types.map(ty, &mut |types, x| {
                    let of = open.iter().find(|y| y.1 == x)?;
                    Some(types.param(of.0))
                });
                let of = signature.params[i];
                let mut fill = open.clone();
                fill.retain(|x| self.mentions(of, x.0));
                let fill = fill.into_iter().map(|x| name(self, x.0)).collect();
                let problem = Problem::UndecidedItems {
                    of: self.written(&site.call.func),
                    open: bad.iter().map(|x| name(self, x.0)).collect(),
                    literal,
                    ty,
                    fill,
                };
                (Extent::from(node), problem)
            }
            carrier => {
                let at = carrier.map_or(site.whole, |x| Extent::from(x.0));
                let problem = Problem::UndecidedArguments {
                    of: self.written(&site.call.func),
                    open: bad.iter().map(|x| name(self, x.0)).collect(),
                    all: params.iter().map(|&x| name(self, x)).collect(),
                };
                (at, problem)
            }
        };
        let found = Diagnostic::new(self.file(), at, problem);
        self.late.push(found);
    }

    fn signature(&mut self, call: &Call) -> Option<Signature> {
        let program = &self.declared.program;
        match program.meaning(call.decl?) {
            Meaning::Function(x) => {
                let f = program.types.as_func(x.ty)?;
                Some(Signature {
                    params: f.params.to_vec(),
                    ret: Some(f.ret),
                })
            }
            Meaning::Member(x) => Some(Signature {
                params: x.params.clone(),
                ret: x.ret,
            }),
            _ => None,
        }
    }

    fn mentions(&mut self, ty: TypeId, param: ParamId) -> bool {
        self.program().types.mentions(ty, param)
    }

    /// Whether the function that is called makes values of `param`: it calls,
    /// or is given, a function over one; it takes an argument apart and
    /// gathers what it finds in a collection; or a bound declares a function
    /// that makes one from nothing.
    fn makes_values(&mut self, call: &Call, of: &Signature, param: ParamId) -> bool {
        if self.bounds_make(call, param) {
            return true;
        }
        let mut all = Places::default();
        for &ty in &of.params {
            self.places(ty, param, 0, false, &mut all);
        }
        all.in_function || all.deep && of.ret.is_some_and(|x| self.collects(x, param, false))
    }

    /// Whether a bound of `param` declares a function that takes no value of
    /// what implements it.
    fn bounds_make(&mut self, call: &Call, param: ParamId) -> bool {
        self.program()
            .bounds_on(call.decl, param)
            .into_iter()
            .any(|bound| {
                let program = &mut self.declared.program;
                let Some((interface, _)) = program.as_interface(bound) else {
                    return false;
                };
                let of = program.type_decl(interface).map(|x| x.shape.clone());
                let Some(Shape::Interface {
                    self_param,
                    members,
                }) = of
                else {
                    return false;
                };
                let own = program.types.param(self_param);
                members.iter().any(|&x| match program.meaning(x) {
                    Meaning::Member(x) => !x.params.contains(&own),
                    _ => false,
                })
            })
    }

    fn places(&self, ty: TypeId, param: ParamId, depth: u32, within: bool, out: &mut Places) {
        let types = &self.declared.program.types;
        let within = match types.kind(ty) {
            TypeKind::Param(x) if *x == param => {
                out.in_function |= within;
                out.deep |= !within && depth >= 2;
                return;
            }
            TypeKind::Func(_) => true,
            _ => within,
        };
        each_part(types.kind(ty), &mut |x| {
            self.places(x, param, depth + 1, within, out)
        });
    }

    /// Whether `ty` holds `param` in a collection.
    fn collects(&self, ty: TypeId, param: ParamId, within: bool) -> bool {
        let program = &self.declared.program;
        let within = match program.types.kind(ty) {
            TypeKind::Param(x) => return within && *x == param,
            TypeKind::Named(decl, _) => {
                let kind = program.decls[*decl].kind;
                within || matches!(kind, DeclKind::HostType | DeclKind::Distinct)
            }
            _ => within,
        };
        let mut found = false;
        each_part(program.types.kind(ty), &mut |x| {
            found |= self.collects(x, param, within);
        });
        found
    }

    /// The argument whose parameter names `param`, and which parameter that
    /// is. An empty literal is taken before any other.
    fn carrier(
        &mut self,
        site: &Site<'a>,
        call: &Call,
        of: &Signature,
        param: ParamId,
    ) -> Option<(&'a Node, usize)> {
        let mut found = None;
        for (i, &ty) in of.params.iter().enumerate() {
            let arg = match call.slots.get(i) {
                Some(Fill::Argument(x)) => site.call.args.get(*x).map(argument),
                Some(Fill::Piped) => site.piped,
                _ => None,
            };
            let Some(arg) = arg.filter(|_| self.mentions(ty, param)) else {
                continue;
            };
            // One that was refused carries nothing.
            if self.body.values.get(arg.head.id).is_none() {
                continue;
            }
            if self.empty(arg).is_some() {
                return Some((arg, i));
            }
            found = found.or(Some((arg, i)));
        }
        found
    }

    pub(super) fn has_error_in(&mut self, span: ast::Span) -> bool {
        let file = self.file();
        let key = |x: Pos| (x.line, x.col);
        let range = key(span.start)..key(span.end);
        let mut all = self.program().diagnostics.iter();
        all.any(|x| x.file == file && range.contains(&key(x.pos)))
    }

    fn call_site(&mut self, at: NodeId, call: &Call) -> Option<Site<'a>> {
        let sources = self.declared.sources;
        let file = self.file();
        let key = |x: Pos| (x.line, x.col);
        let undecided =
            |x: &&Diagnostic| x.file == file && matches!(x.problem, Problem::Undecided { .. });
        let all = self.declared.program.diagnostics.iter().chain(&self.late);
        let open: Vec<_> = all.filter(undecided).map(|x| key(x.pos)).collect();
        let piped = call.slots.contains(&Fill::Piped);
        let mut found: Option<(&'a Head, &'a ast::Call)> = None;
        // The pipes and the values of open bindings that were come to so far.
        let mut pipes: Vec<(&'a Node, ast::Span)> = Vec::new();
        let mut values: Vec<ast::Span> = Vec::new();
        walk(sources[file].tree.view(), &mut |head, shape| {
            if let Some(head) = head {
                let bound = cast::<ast::Binding>(shape).map(|x| &x.value);
                let by_pattern = cast::<ast::PatternBinding>(shape).map(|x| &x.value);
                if let Some(value) = bound.or(by_pattern) {
                    let names = key(head.span.start)..key(value.head.span.start);
                    if open.iter().any(|x| names.contains(x)) {
                        values.push(value.head.span);
                    }
                }
                if let Some(x) = cast::<ast::Binary>(shape).filter(|x| x.op.0 == "|>") {
                    pipes.push((&x.left, x.right.head.span));
                }
                if head.id == at {
                    found = cast::<ast::Call>(shape).map(|x| (head, x));
                }
            }
            found.is_none()
        });
        let (head, node) = found?;
        let inside = |x: &ast::Span| {
            key(x.start) <= key(head.span.start) && key(head.span.end) <= key(x.end)
        };
        let stage = pipes.iter().rev().find(|x| piped && inside(&x.1));
        Some(Site {
            call: node,
            whole: stage.map_or(Extent::from(head), |x| Extent::from(x.0)),
            piped: stage.map(|x| x.0),
            span: head.span,
            reported: values.iter().any(inside),
        })
    }

    /// How an empty literal that does not say its type is written, when
    /// `node` is one.
    fn empty(&mut self, node: &'a Node) -> Option<Box<str>> {
        match &node.kind {
            NodeKind::ListLit(x) if x.items.is_empty() && x.spreads.is_empty() => {
                let Some(head) = &x.type_name else {
                    return Some("[]".into());
                };
                let kind = self.std_head(head)?;
                let named = matches!(kind, Item::Vector | Item::Set);
                named.then(|| format!("{}[]", spelled(head)).into())
            }
            NodeKind::MapLit(x) if x.entries.is_empty() && x.type_name.is_none() => {
                Some("{}".into())
            }
            _ => None,
        }
    }
}
