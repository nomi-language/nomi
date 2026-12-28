//! Types of which no value can be made, since each would hold another.
//!
//! A struct's value holds its fields that have no default, a `type`'s holds
//! what it is over, and an enum's holds one of its variants, so an enum is
//! such a type only when every variant leads back to it. A list or a function
//! holds nothing it cannot be made without. As in Go, the declaration that
//! closes a cycle, the last of it, has the error.

use std::collections::HashSet;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::Problem;
use crate::names::Name;
use crate::program::{DeclKind, Meaning, Shape};
use crate::types::TypeKind;

use super::Declaring;

/// How far a walk follows a type whose arguments grow.
const DEPTH: usize = 100;

/// A part on the way: a declaration, and its field or variant.
pub type Held = (Name, Option<Name>);

/// What a value of a type holds.
struct Holds {
    parts: Vec<(Option<Held>, TypeId)>,
    /// Whether it holds one of these, and not all.
    one: bool,
}

struct Walk<'t> {
    decl: DeclId,
    /// The declarations after it.
    later: &'t [DeclId],
    inside: Vec<DeclId>,
    /// The types that lead nowhere, whatever the walk was inside.
    none: HashSet<TypeId>,
}

impl Declaring<'_> {
    /// Reports each of `types` whose values would hold one of their own.
    pub(super) fn value_cycles(&mut self, types: &[DeclId]) {
        for (at, &decl) in types.iter().enumerate() {
            let of = &self.program.decls[decl];
            let (file, pos) = (of.file, of.pos);
            let kind = match of.kind {
                DeclKind::Struct => "struct",
                DeclKind::Enum => "enum",
                DeclKind::Distinct => "type",
                _ => continue,
            };
            let mut walk = Walk {
                decl,
                later: &types[at + 1..],
                inside: Vec::new(),
                none: HashSet::new(),
            };
            let holds = self.declared_parts(decl);
            let (Some(path), _) = self.leads(holds, &mut walk, &mut Vec::new()) else {
                continue;
            };
            let name = self.program.decls[decl].name;
            self.report(file, pos, 0, Problem::ValueCycle { kind, name, path });
        }
    }

    /// The path from what `holds` says to the walk's declaration, and whether
    /// having none rests on where the walk was.
    fn leads(
        &mut self,
        holds: Holds,
        walk: &mut Walk<'_>,
        path: &mut Vec<Held>,
    ) -> (Option<Vec<Held>>, bool) {
        let mut found = None;
        let mut open = false;
        for (held, ty) in holds.parts {
            let depth = path.len();
            path.extend(held);
            let (leads, rests) = self.leads_from(ty, walk, path);
            path.truncate(depth);
            open |= rests;
            match (leads, holds.one) {
                (None, true) => return (None, open),
                (leads, true) => found = found.or(leads),
                (Some(leads), false) => return (Some(leads), open),
                (None, false) => {}
            }
        }
        (found, open)
    }

    fn leads_from(
        &mut self,
        ty: TypeId,
        walk: &mut Walk<'_>,
        path: &mut Vec<Held>,
    ) -> (Option<Vec<Held>>, bool) {
        let named = self.program.types.as_named(ty).map(|x| x.0);
        if named == Some(walk.decl) {
            return (Some(path.clone()), false);
        }
        if walk.none.contains(&ty) || named.is_some_and(|x| walk.later.contains(&x)) {
            return (None, false);
        }
        if named.is_some_and(|x| walk.inside.contains(&x)) || path.len() > DEPTH {
            return (None, true);
        }
        walk.inside.extend(named);
        let holds = self.parts_of(ty);
        let (found, open) = self.leads(holds, walk, path);
        if named.is_some() {
            walk.inside.pop();
        }
        if found.is_none() && !open {
            walk.none.insert(ty);
        }
        (found, open)
    }

    fn parts_of(&mut self, ty: TypeId) -> Holds {
        let parts = match self.program.types.kind(ty) {
            TypeKind::Tuple(items) => items.iter().map(|&x| (None, x)).collect(),
            TypeKind::Record(fields) => fields.iter().map(|x| (None, x.1)).collect(),
            TypeKind::Named(decl, args) => {
                let (decl, args) = (*decl, args.clone());
                let mut holds = self.declared_parts(decl);
                let params = self.program.type_decl(decl).map(|x| x.params.clone());
                let params = params.unwrap_or_default();
                for (_, part) in &mut holds.parts {
                    *part = self.program.types.substitute(*part, &params, &args);
                }
                return holds;
            }
            _ => Vec::new(),
        };
        Holds { parts, one: false }
    }

    /// What a value of the type `decl` holds, in its own parameters.
    fn declared_parts(&mut self, decl: DeclId) -> Holds {
        let name = self.program.decls[decl].name;
        let mut parts = Vec::new();
        let mut one = false;
        match self.program.type_decl(decl).map(|x| x.shape.clone()) {
            Some(Shape::Struct { fields, .. }) => {
                let fields = fields.iter().filter(|x| !x.has_default);
                parts.extend(fields.map(|x| (Some((name, Some(x.name))), x.ty)));
            }
            Some(Shape::Distinct { inner, .. }) => {
                parts.extend(inner.map(|x| (Some((name, None)), x)));
            }
            Some(Shape::Subtype { parents, .. }) => {
                let parent = parents.first();
                parts.extend(parent.map(|&x| (Some((name, None)), x)));
            }
            Some(Shape::Enum { variants }) => {
                one = true;
                for variant in variants {
                    let held = Some((name, Some(self.program.decls[variant].name)));
                    let Meaning::Variant(x) = self.program.meaning(variant) else {
                        continue;
                    };
                    let fields: Vec<_> = x.fields.iter().map(|x| (x.name, x.ty)).collect();
                    match x.embedded.or(x.data) {
                        Some(ty) => parts.push((held, ty)),
                        None if fields.is_empty() => {
                            return Holds {
                                parts: Vec::new(),
                                one,
                            }
                        }
                        None => {
                            let ty = self.program.types.intern(TypeKind::Record(fields.into()));
                            parts.push((held, ty));
                        }
                    }
                }
            }
            _ => {}
        }
        Holds { parts, one }
    }
}
