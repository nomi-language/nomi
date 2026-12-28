//! What a subtype's values also are, and the types `and` makes.

use crate::arena::TypeId;
use crate::program::{DeclKind, Program, Shape};
use crate::types::TypeKind;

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
