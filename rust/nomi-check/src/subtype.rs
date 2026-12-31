//! What a subtype's values also are, and the types `and` makes.

use crate::arena::{DeclId, ParamId, TypeId};
use crate::known::Item;
use crate::program::{DeclKind, Meaning, Program, Shape};
use crate::table::HashMap;
use crate::types::{each_part, TypeKind};

impl Program {
    /// The types a subtype is written over, with its arguments in them. None
    /// for a type that is no subtype.
    pub fn parents(&mut self, ty: TypeId) -> Vec<TypeId> {
        let (decl, args) = match self.types.kind(ty) {
            TypeKind::Intersection(items) => return items.to_vec(),
            TypeKind::Named(decl, args) => (*decl, args.to_vec()),
            _ => return Vec::new(),
        };
        let Some(of) = self.type_decl(decl) else {
            return Vec::new();
        };
        let Shape::Subtype { parents, .. } = &of.shape else {
            return Vec::new();
        };
        let (params, parents) = (of.params.clone(), parents.clone());
        if args.len() != params.len() {
            return parents;
        }
        let parents = parents.into_iter();
        parents
            .map(|x| self.types.substitute(x, &params, &args))
            .collect()
    }

    /// The first function of `interface` whose impl makes a value of the type
    /// it is for: its result names `self`, and it has no default, or one that
    /// is the host's, that writes `self(x)`, or that may call another of its
    /// kind. A subtype has no impl of such an interface, since its base's
    /// makes a value that no rule of the subtype has checked.
    pub fn maker_of(&mut self, interface: DeclId) -> Option<DeclId> {
        self.maker(interface, &mut Vec::new())
    }

    fn maker(&mut self, interface: DeclId, seen: &mut Vec<DeclId>) -> Option<DeclId> {
        if seen.contains(&interface) {
            return None;
        }
        seen.push(interface);
        let Shape::Interface {
            self_param,
            members,
        } = self.type_decl(interface)?.shape.clone()
        else {
            return None;
        };
        members.into_iter().find(|&of| {
            let Meaning::Member(member) = self.meaning(of).clone() else {
                return false;
            };
            if !member
                .ret
                .is_some_and(|x| self.types.mentions(x, self_param))
            {
                return false;
            }
            !member.has_default
                || member.host
                || member.builds_self
                || member.self_bounds.iter().any(|&x| {
                    let of = self.as_interface(x).map(|x| x.0);
                    of.is_some_and(|x| self.maker(x, seen).is_some())
                })
        })
    }

    /// Whether what `param` stands for is made by an impl: a bound of its
    /// own, or one of `wheres`, is an interface with a maker.
    pub fn is_made(&mut self, param: ParamId, wheres: &[(ParamId, Box<[TypeId]>)]) -> bool {
        let mut bounds = self.types.params[param].bounds.clone();
        let more = wheres.iter().filter(|x| x.0 == param);
        bounds.extend(more.flat_map(|x| x.1.iter().copied()));
        bounds.into_iter().any(|bound| {
            let of = self.as_interface(bound).map(|x| x.0);
            of.is_some_and(|x| self.maker_of(x).is_some())
        })
    }

    /// Whether `ty` is a subtype that its base's impl of `interface` does not
    /// serve. `FromJson` reads the base and checks the subtype's rules.
    pub fn lacks_impl(&mut self, ty: TypeId, interface: DeclId) -> bool {
        self.is_subtype(ty)
            && !self.known.is(interface, Item::FromJson)
            && self.maker_of(interface).is_some()
    }

    pub fn is_subtype(&self, ty: TypeId) -> bool {
        match self.types.kind(ty) {
            TypeKind::Intersection(_) => true,
            TypeKind::Named(decl, _) => self
                .type_decl(*decl)
                .is_some_and(|x| matches!(x.shape, Shape::Subtype { .. })),
            _ => false,
        }
    }

    /// The type at the end of a subtype's first parents, which is no subtype.
    /// Any other type is its own.
    pub fn subtype_base(&mut self, ty: TypeId) -> TypeId {
        let mut seen = vec![ty];
        loop {
            let at = seen[seen.len() - 1];
            match self.parents(at).first() {
                Some(&parent) if !seen.contains(&parent) => seen.push(parent),
                _ => return at,
            }
        }
    }

    /// `ty` with its base in place of each subtype, in every part.
    pub fn erased(&mut self, ty: TypeId) -> TypeId {
        let ty = self.subtype_base(ty);
        let mut parts = Vec::new();
        each_part(self.types.kind(ty), &mut |x| parts.push(x));
        let parts: HashMap<_, _> = parts.into_iter().map(|x| (x, self.erased(x))).collect();
        self.types.map(ty, &mut |_, x| parts.get(&x).copied())
    }

    /// What a value of `ty`, a type with a rule, is made of, which is what its
    /// `option_from` takes and its rules read: a subtype's base, what a
    /// `type` is over, or a struct's fields. None for any other type.
    pub fn made_of(&mut self, ty: TypeId) -> Option<TypeId> {
        let (decl, args) = self.types.as_named(ty)?;
        let args = args.to_vec();
        let of = self.type_decl(decl)?;
        let params = of.params.clone();
        let over = match of.shape.clone() {
            Shape::Subtype { .. } => return Some(self.subtype_base(ty)),
            Shape::Distinct { inner, .. } => inner.map(|x| self.subtype_base(x))?,
            Shape::Struct { fields, .. } => {
                let fields = fields.iter().map(|x| (x.name, x.ty)).collect();
                self.types.intern(TypeKind::Record(fields))
            }
            _ => return None,
        };
        Some(self.types.substitute(over, &params, &args))
    }

    /// Every type a subtype's values also are: its parents, theirs, and so
    /// on.
    pub fn ancestors(&mut self, ty: TypeId) -> Vec<TypeId> {
        let mut out = self.parents(ty);
        let mut next = 0;
        while next < out.len() {
            for parent in self.parents(out[next]) {
                if parent != ty && !out.contains(&parent) {
                    out.push(parent);
                }
            }
            next += 1;
        }
        out
    }

    /// The types whose rules a value of `ty` is held to when it is made of a
    /// `ty` without them: each once, and after those it is over.
    pub fn rules_of(&mut self, ty: TypeId) -> Vec<TypeId> {
        let mut out = Vec::new();
        self.add_rules(ty, &mut Vec::new(), &mut out);
        out
    }

    fn add_rules(&mut self, ty: TypeId, seen: &mut Vec<TypeId>, out: &mut Vec<TypeId>) {
        if seen.contains(&ty) {
            return;
        }
        seen.push(ty);
        for under in self.under(ty).0 {
            self.add_rules(under, seen, out);
        }
        if self.is_ruled(ty) {
            out.push(ty);
        }
    }

    /// The types `ty` is over, and whether it wraps one: a `type` does, and a
    /// subtype has parents.
    fn under(&mut self, ty: TypeId) -> (Vec<TypeId>, bool) {
        let named = self.types.as_named(ty);
        let named = named.map(|(decl, args)| (decl, args.to_vec()));
        let of = named.and_then(|(decl, args)| Some((self.type_decl(decl)?.clone(), args)));
        let Some((of, args)) = of else {
            return (self.parents(ty), false);
        };
        let Shape::Distinct {
            inner: Some(inner), ..
        } = of.shape
        else {
            return (self.parents(ty), false);
        };
        let inner = match args.len() == of.params.len() {
            true => self.types.substitute(inner, &of.params, &args),
            false => inner,
        };
        (vec![inner], true)
    }

    /// The first way down from `ty` to `to`, which it is over: each type
    /// before `to`, `ty` first, and whether it wraps the next or is a subtype
    /// of it. Empty when there is none.
    pub fn way(&mut self, ty: TypeId, to: TypeId) -> Vec<(TypeId, bool)> {
        let mut way = Vec::new();
        self.find_way(ty, to, &mut way);
        way
    }

    fn find_way(&mut self, ty: TypeId, to: TypeId, way: &mut Vec<(TypeId, bool)>) -> bool {
        if ty == to || way.iter().any(|x| x.0 == ty) {
            return ty == to;
        }
        let (under, wraps) = self.under(ty);
        way.push((ty, wraps));
        if under.into_iter().any(|x| self.find_way(x, to, way)) {
            return true;
        }
        way.pop();
        false
    }

    /// Whether `ty`'s declaration has a rule of its own.
    pub fn is_ruled(&self, ty: TypeId) -> bool {
        let decl = self.types.as_named(ty).map(|x| x.0);
        let of = decl.and_then(|x| self.type_decl(x));
        of.is_some_and(|x| x.shape.rule().is_some())
    }

    /// Whether the call form of `ty` takes a literal alone: `ty` is a subtype,
    /// has a rule of its own, or is over a subtype.
    pub(crate) fn takes_literals(&mut self, ty: TypeId) -> bool {
        let over = |x: &Program| {
            let decl = x.types.as_named(ty)?.0;
            match x.type_decl(decl)?.shape {
                Shape::Distinct { inner, .. } => inner,
                _ => None,
            }
        };
        self.is_subtype(ty) || self.is_ruled(ty) || over(self).is_some_and(|x| self.is_subtype(x))
    }

    /// The type whose values those of `a` and `b` both are, when they differ
    /// only in subtypes and in what is not known yet.
    pub(crate) fn join_subtypes(&mut self, a: TypeId, b: TypeId) -> Option<TypeId> {
        if a == b {
            return Some(a);
        }
        let open = |program: &Program, ty| matches!(program.types.kind(ty), TypeKind::Var(_));
        match (open(self, a), open(self, b)) {
            (true, true) => return Some(a),
            (true, false) => return (!self.types.has_vars(b)).then_some(b),
            (false, true) => return (!self.types.has_vars(a)).then_some(a),
            (false, false) => {}
        }
        if self.is_subtype(a) || self.is_subtype(b) {
            let mut of_a = vec![a];
            of_a.extend(self.ancestors(a));
            let mut of_b = vec![b];
            of_b.extend(self.ancestors(b));
            return of_a.into_iter().find_map(|x| {
                let shared = |y: &TypeId| match x == *y {
                    true => Some(x),
                    false if self.is_subtype(x) || self.is_subtype(*y) => None,
                    false => self.join_subtypes(x, *y),
                };
                of_b.iter().find_map(shared)
            });
        }
        let all = |program: &mut Program, xs: &[TypeId], ys: &[TypeId]| {
            let pairs = xs.iter().zip(ys);
            let joined: Option<Box<[TypeId]>> =
                pairs.map(|(&x, &y)| program.join_subtypes(x, y)).collect();
            joined.filter(|_| xs.len() == ys.len())
        };
        let joined = match (self.types.kind(a).clone(), self.types.kind(b).clone()) {
            (TypeKind::Named(x, xs), TypeKind::Named(y, ys)) if x == y => {
                let rule = self.type_decl(x).and_then(|x| x.shape.rule());
                if rule.is_some() {
                    return None;
                }
                TypeKind::Named(x, all(self, &xs, &ys)?)
            }
            (TypeKind::Tuple(xs), TypeKind::Tuple(ys)) => TypeKind::Tuple(all(self, &xs, &ys)?),
            (TypeKind::Record(xs), TypeKind::Record(ys)) if xs.len() == ys.len() => {
                let mut fields = Vec::new();
                for ((name, x), (other, y)) in xs.iter().zip(&ys) {
                    if name != other {
                        return None;
                    }
                    fields.push((*name, self.join_subtypes(*x, *y)?));
                }
                TypeKind::Record(fields.into())
            }
            (TypeKind::Func(x), TypeKind::Func(y))
                if x.params == y.params && x.defaults == y.defaults =>
            {
                let ret = self.join_subtypes(x.ret, y.ret)?;
                TypeKind::Func(crate::types::FuncType { ret, ..x })
            }
            _ => return None,
        };
        Some(self.types.intern(joined))
    }

    /// Whether every value of the subtype `have` is a `want`.
    pub fn subtype_widens(&mut self, have: TypeId, want: TypeId) -> bool {
        self.widens(have, want, &mut Vec::new())
    }

    fn widens(&mut self, have: TypeId, want: TypeId, trying: &mut Vec<TypeId>) -> bool {
        if self.ancestors(have).contains(&want) {
            return true;
        }
        if have == want || trying.contains(&want) {
            return false;
        }
        let Some(parents) = self.ruleless_parents(want) else {
            return false;
        };
        trying.push(want);
        let all = parents
            .into_iter()
            .all(|parent| have == parent || self.widens(have, parent, trying));
        trying.pop();
        all
    }

    /// The parents of a subtype that adds no rule of its own, so that a value
    /// of all of them is a value of it.
    pub fn ruleless_parents(&mut self, ty: TypeId) -> Option<Vec<TypeId>> {
        if let TypeKind::Named(decl, _) = self.types.kind(ty) {
            let rule = self.type_decl(*decl).and_then(|x| x.shape.rule());
            if rule.is_some() {
                return None;
            }
        }
        Some(self.parents(ty)).filter(|x| !x.is_empty())
    }

    /// `A and B` of subtypes of one type. A member another one is already
    /// among is left out, and one that is left alone is the type.
    pub fn intersection(&mut self, members: &[TypeId]) -> TypeId {
        let mut flat = Vec::new();
        for &member in members {
            match self.types.kind(member) {
                TypeKind::Intersection(items) => flat.extend(items.iter().copied()),
                _ => flat.push(member),
            }
        }
        let mut kept: Vec<TypeId> = Vec::new();
        for (i, &member) in flat.iter().enumerate() {
            let repeated = flat[..i].contains(&member);
            let mut others = flat.iter().filter(|&&other| other != member);
            if !repeated && !others.any(|&other| self.subtype_widens(other, member)) {
                kept.push(member);
            }
        }
        if kept.is_empty() {
            kept.extend(flat.first());
        }
        if let [only] = kept[..] {
            return only;
        }
        kept.sort_by_key(|&x| self.display(x));
        self.types.intern(TypeKind::Intersection(kept.into()))
    }

    /// `A and B` of interfaces.
    pub fn conjunction(&mut self, members: &[TypeId]) -> TypeId {
        let mut kept: Vec<TypeId> = Vec::new();
        for &member in members {
            if !kept.contains(&member) {
                kept.push(member);
            }
        }
        if let [only] = kept[..] {
            return only;
        }
        kept.sort_by_key(|&x| {
            let decl = self.types.as_named(x).map(|(decl, _)| &self.decls[decl]);
            decl.map(|x| (self.text(x.name), x.file))
        });
        self.types.intern(TypeKind::Conjunction(kept.into()))
    }

    /// The interfaces an annotation asks for, when that is all it names.
    pub fn interfaces_of(&self, ty: TypeId) -> Option<Vec<TypeId>> {
        match self.types.kind(ty) {
            TypeKind::Conjunction(items) => Some(items.to_vec()),
            TypeKind::Named(decl, _) if self.decls[*decl].kind == DeclKind::Interface => {
                Some(vec![ty])
            }
            _ => None,
        }
    }
}
