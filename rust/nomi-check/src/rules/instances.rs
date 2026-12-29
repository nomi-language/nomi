//! A generic declaration that needs an instance of itself at a type made of
//! its own type parameter, and so one at each type made of that.
//!
//! A type parameter leads to another where the first is in what the second
//! is given: by a call in the body of the first's function, by a type that a
//! part of the first's type names, or by an impl's function that answers for
//! an interface's. A cycle of such steps on which some argument is more than
//! the parameter alone never ends.

use nomi_syntax::ast::{Block, FuncDef, NodeKind, StructField, Syntax, TypeExpr, VariantKind};
use nomi_syntax::shape::{cast, walk, Field};

use crate::arena::{DeclId, ParamId, TypeId};
use crate::declare::Part;
use crate::diagnostic::Problem;
use crate::program::{Meaning, Program, Shape};
use crate::source::Extent;
use crate::table::{HashMap, HashSet};
use crate::types::TypeKind;

use super::{At, Rules, Site};

/// A step that makes its argument larger each time around.
#[derive(Clone, Debug)]
pub struct Growth {
    from: DeclId,
    to: DeclId,
    param: ParamId,
    arg: TypeId,
    /// The part of `from`'s type that holds `to`. None for a call.
    part: Option<Box<str>>,
    /// The declarations on the way from `from` and back to it.
    path: Vec<DeclId>,
}

impl Growth {
    pub(crate) fn message(&self, program: &Program) -> String {
        let name = |x: DeclId| {
            let of = &program.decls[x];
            match (program.meaning(x), of.parent) {
                (Meaning::Member(_), Some(owner)) => {
                    let owner = program.text(program.decls[owner].name);
                    format!("{owner}.{}", program.text(of.name))
                }
                _ => program.text(of.name).to_string(),
            }
        };
        let (from, to) = (name(self.from), name(self.to));
        let param = program.text(program.types.params[self.param].name);
        let arg = program.display(self.arg);
        let Some(part) = &self.part else {
            return format!(
                "`{from}` instantiates `{to}` at `{param} = {arg}`, a type that grows on every \
                 recursive call, so it needs infinitely many instances (polymorphic recursion); \
                 each generic function is instantiated per type, so this is rejected: recurse at \
                 the same type parameters, or through a non-generic helper or an \
                 interface-typed parameter"
            );
        };
        let held = match self.from == self.to {
            true => "itself".to_string(),
            false => format!("`{to}`"),
        };
        let back = match self.path.len() > 2 {
            true => {
                let path: Vec<String> = self.path.iter().map(|&x| name(x)).collect();
                format!(", and `{to}` holds `{from}` again ({})", path.join(" → "))
            }
            false => String::new(),
        };
        format!(
            "`{from}` holds {held} at `{param} = {arg}` in `{part}`{back}, so the argument grows \
             at every level and `{from}` needs infinitely many instances (polymorphic \
             recursion); each generic type is laid out per type argument, so this is rejected: \
             hold it at its own type parameters, or at arguments that do not grow"
        )
    }
}

/// `from`, of the declaration `of`, is in what `to` is given.
struct Lead {
    from: (DeclId, ParamId),
    to: (DeclId, ParamId),
    /// What `to` is given. None where it is `from` alone.
    arg: Option<TypeId>,
    /// Where, for what the file itself writes.
    at: Option<Extent>,
    part: Option<Box<str>>,
}

/// A part of a type as its declaration writes it.
type Written<'a> = (Box<str>, &'a TypeExpr);

impl<'a> Rules<'_, 'a> {
    pub(super) fn instances(&mut self) {
        let mut leads = Vec::new();
        let mut types = Vec::new();
        self.every(&mut |at| {
            let decl = at.head.and_then(|x| {
                let of = self.declared.by_node.get(&(self.file, x.id));
                of.copied()
            });
            let Some(decl) = decl else {
                return;
            };
            if let Some(x) = cast::<FuncDef>(at.shape) {
                if let Some(body) = &x.body {
                    self.calls(decl, &body.kind, &mut leads);
                }
                self.answers_for(decl, at, &mut leads);
            } else if self.program().type_decl(decl).is_some() {
                types.push(decl);
            }
        });
        let mut seen: HashSet<DeclId> = types.iter().copied().collect();
        while let Some(decl) = types.pop() {
            self.parts(decl, &mut leads);
            for lead in &leads {
                let of = lead.to.0;
                if lead.part.is_some() && seen.insert(of) {
                    types.push(of);
                }
            }
        }
        for (pos, growth) in growths(&leads) {
            self.report(pos, Problem::Grows(Box::new(growth)));
        }
    }

    fn own_params(&self, decl: DeclId) -> &[ParamId] {
        match self.program().meaning(decl) {
            Meaning::Function(x) => &x.params,
            Meaning::Type(x) => &x.params,
            Meaning::Member(x) => &x.type_params,
            _ => &[],
        }
    }

    /// Adds what the calls in the body of `decl` lead to.
    fn calls(&self, decl: DeclId, body: &'a Block, leads: &mut Vec<Lead>) {
        let program = self.program();
        let own = self.own_params(decl);
        if own.is_empty() {
            return;
        }
        walk(body.stmts.view(), &mut |head, shape| {
            let at = At { head, shape };
            let site = Site::of(at);
            let call = site.and_then(|x| Some((x, self.call_at(x)?)));
            let to = call.and_then(|x| Some((x.0, x.1, x.1.decl?)));
            if let Some((site, call, to)) = to {
                // An interface's function runs one impl, whose type the
                // call says, except for a value that is only known to have
                // one.
                let held = call.through.as_ref().is_none_or(|x| {
                    let receiver = program.as_interface(x.receiver);
                    matches!(program.meaning(to), Meaning::Member(_)) && receiver.is_some()
                });
                let params = self.own_params(to);
                for &(param, arg) in &call.instance {
                    if held && params.contains(&param) {
                        let to = (to, param);
                        let at = Some(site.call.func.head.pos.into());
                        self.lead((decl, own), to, arg, (at, None), leads);
                    }
                }
            }
            // A function inside this one has calls of its own.
            cast::<FuncDef>(shape).is_none()
        });
    }

    fn lead(
        &self,
        (decl, own): (DeclId, &[ParamId]),
        to: (DeclId, ParamId),
        arg: TypeId,
        (at, part): (Option<Extent>, Option<&str>),
        leads: &mut Vec<Lead>,
    ) {
        let types = &self.program().types;
        let mut held = Vec::new();
        types.walk(arg, &mut |x| {
            if let TypeKind::Param(x) = x {
                held.push(*x);
            }
        });
        let alone = matches!(types.kind(arg), TypeKind::Param(_));
        for &param in own.iter().filter(|x| held.contains(x)) {
            leads.push(Lead {
                from: (decl, param),
                to,
                arg: (!alone).then_some(arg),
                at,
                part: part.map(Box::from),
            });
        }
    }

    /// Adds that a call of the interface's function may run this impl's.
    fn answers_for(&self, decl: DeclId, at: At<'a>, leads: &mut Vec<Lead>) {
        let program = self.program();
        let id = at.head.map(|x| (self.file, x.id));
        let of = id.and_then(|x| program.elaboration.implements.get(&x));
        let block = program.decls[decl].holder.map(|x| &program.impls[x]);
        let interface = block.and_then(|x| x.interface);
        let name = program.decls[decl].name;
        let member = interface.and_then(|x| program.members.get(&(x, name)));
        if let (Some(of), Some(&member)) = (of, member) {
            leads.extend(of.params.iter().map(|&(asked, own)| Lead {
                from: (member, asked),
                to: (decl, own),
                arg: None,
                at: None,
                part: None,
            }));
        }
    }

    /// Adds what the types of `decl`'s parts lead to.
    fn parts(&self, decl: DeclId, leads: &mut Vec<Lead>) {
        let program = self.program();
        let own = self.own_params(decl);
        let file = program.decls[decl].file;
        let known = program.type_decl(decl);
        let known = known.is_some_and(|x| !matches!(x.shape, Shape::Unknown));
        if own.is_empty() || !known {
            return;
        }
        for (name, written) in self.written_parts(decl) {
            let at = (file == self.file).then(|| (&written.head).into());
            let ty = program.elaboration.types.get(&(file, written.head.id));
            let Some(&ty) = ty else {
                continue;
            };
            program.types.walk(ty, &mut |x| {
                let TypeKind::Named(to, args) = x else {
                    return;
                };
                for (&param, &arg) in self.own_params(*to).iter().zip(args) {
                    let place = (at, Some(&*name));
                    self.lead((decl, own), (*to, param), arg, place, leads);
                }
            });
        }
    }

    /// The parts of a type with the type that its declaration writes for
    /// each: a tuple of parts is one for each.
    fn written_parts(&self, decl: DeclId) -> Vec<Written<'a>> {
        let Some(Part::Node(node)) = self.declared.parts.get(&decl) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let field = |of: &str, x: &'a Syntax<StructField>| {
            let ty = x.kind.type_annotation.as_deref()?;
            Some((format!("{of}{}", x.kind.name).into(), ty))
        };
        match &node.kind {
            NodeKind::StructDef(x) => out.extend(x.fields.iter().filter_map(|x| field("", x))),
            NodeKind::TypeDef(x) => {
                if let Some(x) = &x.inner_type_expr {
                    add_parts("inner", x, &mut out);
                }
            }
            NodeKind::EnumDef(x) => {
                for x in x.variants.iter().map(|x| &x.kind) {
                    match x.kind {
                        VariantKind::Bare => {}
                        VariantKind::Positional => {
                            if let Some(data) = &x.data_type_expr {
                                add_parts(&x.name, data, &mut out);
                            }
                        }
                        VariantKind::Struct => {
                            let of = format!("{}.", x.name);
                            out.extend(x.fields.iter().filter_map(|x| field(&of, x)));
                        }
                        VariantKind::Embedded => {
                            if let Some(embedded) = &x.embedded_type_expr {
                                out.push((x.name.as_ref().into(), embedded));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }
}

/// Adds `written`, or each part of one that writes several.
fn add_parts<'a>(of: &str, written: &'a TypeExpr, out: &mut Vec<Written<'a>>) {
    match &written.kind {
        nomi_syntax::ast::TypeKind::FuncType(x) if x.ret.is_none() && x.params.len() > 1 => {
            let parts = x.params.iter().enumerate();
            out.extend(parts.map(|(i, x)| (format!("{of}[{i}]").into(), x)));
        }
        _ => out.push((of.into(), written)),
    }
}

type Step = (DeclId, ParamId);

/// The leads that grow and come back, the first at each place.
fn growths(leads: &[Lead]) -> Vec<(Extent, Growth)> {
    let mut next: HashMap<Step, Vec<Step>> = HashMap::default();
    for lead in leads {
        next.entry(lead.from).or_default().push(lead.to);
    }
    let mut found: Vec<(Extent, Growth)> = Vec::new();
    for lead in leads {
        let (Some(arg), Some(pos)) = (lead.arg, lead.at) else {
            continue;
        };
        if found.iter().any(|x| x.0 == pos) {
            continue;
        }
        let Some(back) = way(&next, lead.to, lead.from) else {
            continue;
        };
        let mut path = vec![lead.from.0];
        for (decl, _) in back {
            if path.last() != Some(&decl) {
                path.push(decl);
            }
        }
        let growth = Growth {
            from: lead.from.0,
            to: lead.to.0,
            param: lead.to.1,
            arg,
            part: lead.part.clone(),
            path,
        };
        found.push((pos, growth));
    }
    found
}

/// A shortest way from `from` to `to`, with both.
fn way(next: &HashMap<Step, Vec<Step>>, from: Step, to: Step) -> Option<Vec<Step>> {
    let mut before = HashMap::from_iter([(from, from)]);
    let mut queue = std::collections::VecDeque::from([from]);
    while let Some(at) = queue.pop_front() {
        if at == to {
            let mut way = vec![to];
            let mut at = to;
            while at != from {
                at = before[&at];
                way.push(at);
            }
            way.reverse();
            return Some(way);
        }
        for &x in next.get(&at).into_iter().flatten() {
            before.entry(x).or_insert_with(|| {
                queue.push_back(x);
                at
            });
        }
    }
    None
}
