//! How a type's parameter may vary: whether `Box<Port>` is a `Box<Int>` when
//! a `Port` is an `Int`.

use crate::arena::{DeclId, ParamId, TypeId};
use crate::known::Item;
use crate::program::{DeclKind, Meaning, Program, Shape};
use crate::source::Sources;
use crate::table::HashMap;
use crate::types::TypeKind;

/// The places a parameter has in what its type holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Variance {
    /// Where a value comes out.
    pub out: bool,
    /// Where one goes in.
    pub into: bool,
}

impl Variance {
    const OUT: Variance = Variance {
        out: true,
        into: false,
    };
    pub(crate) const BOTH: Variance = Variance {
        out: true,
        into: true,
    };

    fn flip(self) -> Variance {
        Variance {
            out: self.into,
            into: self.out,
        }
    }

    fn or(self, other: Variance) -> Variance {
        Variance {
            out: self.out || other.out,
            into: self.into || other.into,
        }
    }

    /// The variance of a part that is `inner` in a type that is `self`.
    fn around(self, inner: Variance) -> Variance {
        let straight = if inner.out { self } else { Variance::default() };
        let turned = if inner.into {
            self.flip()
        } else {
            Variance::default()
        };
        straight.or(turned)
    }
}

/// The collections of std whose parameters vary with what they hold. Any
/// other struct or host type of std keeps its own.
const HOLDERS: &[Item] = &[Item::List, Item::Map, Item::Set, Item::Vector, Item::Iter];

/// Works out the variance of every generic type's parameters.
pub fn run(sources: &Sources, program: &mut Program) {
    let mut table = std::mem::take(&mut program.variances);
    let mut open: Vec<(DeclId, Vec<ParamId>, Vec<TypeId>)> = Vec::new();
    for decl in program.new_decls() {
        let Some(ty) = program.type_decl(decl).filter(|x| !x.params.is_empty()) else {
            continue;
        };
        let item = program.known.item(decl);
        if item.is_some_and(|x| HOLDERS.contains(&x)) {
            table.insert(decl, vec![Variance::OUT; ty.params.len()]);
            continue;
        }
        let std = &*sources[program.decls[decl].file].package == "std";
        let fixed = match &ty.shape {
            Shape::Enum { .. } | Shape::Subtype { .. } => false,
            Shape::Struct { .. } | Shape::Distinct { .. } => std,
            _ => true,
        };
        // One that is not in the table converts at none of its arguments, for
        // no reason that its parts show.
        if !fixed {
            table.insert(decl, vec![Variance::default(); ty.params.len()]);
            open.push((decl, ty.params.clone(), program.held(decl)));
        }
    }
    // Each round can only add places, so this ends.
    let mut changed = true;
    while changed {
        changed = false;
        for (decl, params, held) in &open {
            let mut next = vec![Variance::default(); params.len()];
            for &ty in held {
                places(program, &table, ty, Variance::OUT, params, &mut next);
            }
            if table.get(decl) != Some(&next) {
                table.insert(*decl, next);
                changed = true;
            }
        }
    }
    program.variances = table;
}

fn places(
    program: &Program,
    table: &HashMap<DeclId, Vec<Variance>>,
    ty: TypeId,
    at: Variance,
    params: &[ParamId],
    out: &mut [Variance],
) {
    if at == Variance::default() {
        return;
    }
    let mut part = |ty, at| places(program, table, ty, at, params, out);
    match program.types.kind(ty) {
        TypeKind::Param(param) => {
            if let Some(i) = params.iter().position(|x| x == param) {
                out[i] = out[i].or(at);
            }
        }
        TypeKind::Tuple(items) => items.iter().for_each(|&x| part(x, at)),
        TypeKind::Record(fields) => fields.iter().for_each(|x| part(x.1, at)),
        TypeKind::Func(f) => {
            f.params.iter().for_each(|&x| part(x, at.flip()));
            part(f.ret, at);
        }
        TypeKind::Partial(inner) => part(*inner, Variance::BOTH),
        TypeKind::Named(decl, args) => {
            let of = table.get(decl);
            for (i, &arg) in args.iter().enumerate() {
                let own = of.and_then(|x| x.get(i)).copied();
                part(arg, at.around(own.unwrap_or(Variance::BOTH)));
            }
        }
        TypeKind::Conjunction(items) | TypeKind::Intersection(items) => {
            items.iter().for_each(|&x| part(x, Variance::BOTH));
        }
        TypeKind::Unknown | TypeKind::Var(_) => {}
    }
}

impl Program {
    /// The types of what a value of `decl` holds.
    fn held(&self, decl: DeclId) -> Vec<TypeId> {
        match self.type_decl(decl).map(|x| &x.shape) {
            Some(Shape::Struct { fields, .. }) => fields.iter().map(|x| x.ty).collect(),
            Some(Shape::Distinct { inner, .. }) => inner.iter().copied().collect(),
            Some(Shape::Subtype { parents, .. }) => parents.clone(),
            Some(Shape::Enum { variants }) => {
                let mut held = Vec::new();
                for &variant in variants {
                    if let Meaning::Variant(x) = self.meaning(variant) {
                        held.extend(x.data);
                        held.extend(x.fields.iter().map(|x| x.ty));
                        held.extend(x.embedded);
                    }
                }
                held
            }
            _ => Vec::new(),
        }
    }

    /// How the `i`th parameter of `decl` varies.
    pub fn variance(&self, decl: DeclId, i: usize) -> Variance {
        if self.decls[decl].kind == DeclKind::Interface && !self.known.is(decl, Item::Iter) {
            return Variance::BOTH;
        }
        let of = self.variances.get(&decl).and_then(|x| x.get(i));
        of.copied().unwrap_or(Variance::BOTH)
    }
}
