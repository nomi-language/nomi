//! How a value goes into a place that asks for another type.
//!
//! A place for an interface takes a value of any type that implements it, one
//! for an `Iter` whatever can be gone over, and one for a `List<Display>` a
//! `List<Int>`. The rule that accepts such a value is `Mode::Assign`'s. What
//! is here says afterward, of types that are whole, what the value becomes.

use nomi_syntax::ast::NodeId;

use crate::arena::{ImplId, TypeId};
use crate::elaborate::{Enters, Held, Place, Through, Walk, Walks};
use crate::infer::Mode;
use crate::known::Item;
use crate::program::Program;
use crate::types::TypeKind;

use super::Checker;

/// Whether `ty` is one interface or several joined.
fn is_interface(program: &Program, ty: TypeId) -> bool {
    matches!(program.types.kind(ty), TypeKind::Conjunction(_)) || program.as_interface(ty).is_some()
}

impl Checker<'_, '_> {
    /// How the value of the expression `at` goes into `place`.
    pub(super) fn enters(&mut self, at: NodeId, place: &Place) -> Enters {
        let file = self.file();
        let Some(&have) = self.program().values.get(&(file, at)) else {
            return Enters::Same;
        };
        let into = self.resolved(place.ty);
        if self.is(Some(into), Item::Iter) {
            return match self.walk(into, have) {
                Some(walk) => Enters::Walked(walk),
                None => Enters::Same,
            };
        }
        if is_interface(self.program(), into) {
            let is_held = is_interface(self.program(), have);
            if is_held || self.body.receivers.contains(&at) {
                return Enters::Same;
            }
            return Enters::Held(self.held_as(into, have));
        }
        let mut parts = Vec::new();
        match self.converts_to(into, have, false, &mut parts) {
            true => Enters::Parts(parts),
            false => Enters::Same,
        }
    }

    /// `value` as a value of `into`, an interface or several joined.
    fn held_as(&mut self, into: TypeId, value: TypeId) -> Held {
        let all = match self.kind(into) {
            TypeKind::Conjunction(members) => members.to_vec(),
            _ => vec![into],
        };
        let by = all.into_iter().map(|x| self.impl_as(x, value));
        let by = by.collect();
        Held { into, value, by }
    }

    /// The impl by which `value` is a value of `interface`.
    fn impl_as(&mut self, interface: TypeId, value: TypeId) -> Option<ImplId> {
        let (interface, args) = self.program().as_interface(interface)?;
        let receiver = self.base(value);
        let through = Through {
            interface,
            receiver,
            args,
            reach: None,
        };
        let infer = &mut self.body.infer;
        infer.block_for(&mut self.declared.program, &through, receiver)
    }

    /// How a value of `source` is gone over where the `Iter` `into` is asked
    /// for. None for one that is an `Iter` already.
    pub(super) fn walk(&mut self, into: TypeId, source: TypeId) -> Option<Walk> {
        let of = self.base(source);
        let walk = |item, by| Some(Walk { source, item, by });
        match self.kind(of) {
            TypeKind::Param(_) => return walk(None, Walks::Instance),
            TypeKind::Named(..) if !is_interface(&self.declared.program, of) => {}
            _ => return None,
        }
        for item in [Item::List, Item::Vector, Item::Set, Item::Range] {
            if let Some(&[held]) = self.args_of(of, item) {
                return walk(Some(held), Walks::Std(item));
            }
        }
        if let Some(args) = self.args_of(of, Item::Map).map(<[TypeId]>::to_vec) {
            let entry = self.program().types.tuple(&args);
            return walk(Some(entry), Walks::Std(Item::Map));
        }
        if self.is(Some(of), Item::Bytes) {
            let byte = self.std(Item::Byte, &[]);
            return walk(byte, Walks::Std(Item::Bytes));
        }
        let by = self.impl_as(into, of)?;
        let iter = self.known(Item::Iter)?;
        let infer = &mut self.body.infer;
        let mut found = infer
            .candidates(&mut self.declared.program, iter, of)
            .into_iter();
        let found = found.find(|x| x.by == by)?;
        let before = self.body.infer.snapshot();
        self.unify(Mode::Same, found.receiver, of);
        let item = found.args.first().copied().flatten();
        let item = item.map(|x| self.resolved(x));
        self.body.infer.rollback(before);
        walk(item, Walks::Impl(by))
    }

    /// How the items of a value of `source`, each an `item`, are gone over.
    pub(super) fn walk_of(&mut self, item: TypeId, source: TypeId) -> Option<Walk> {
        let into = self.std(Item::Iter, &[item])?;
        self.walk(into, source)
    }

    /// Whether a `have` changes to be a `want`, neither of which is an
    /// interface's: a part of it goes into an interface, into the enum that
    /// embeds it or into an `Iter`. Each part that goes into an interface is
    /// added to `parts`. Where a function takes what `want` gives, `flipped`
    /// is true, and a type parameter there is one nothing has said.
    fn converts_to(
        &mut self,
        want: TypeId,
        have: TypeId,
        flipped: bool,
        parts: &mut Vec<Held>,
    ) -> bool {
        let (want, have) = (self.base(want), self.base(have));
        let is_empty = |c: &Self, x| matches!(c.kind(x), TypeKind::Tuple(x) if x.is_empty());
        if want == have || is_empty(self, want) || is_empty(self, have) {
            return false;
        }
        let iter = self.is(Some(want), Item::Iter);
        if is_interface(self.program(), want) {
            if is_interface(self.program(), have) {
                let (Some(want), Some(have)) = (self.named(want), self.named(have)) else {
                    return false;
                };
                return iter && self.all_convert(&want.1, &have.1, flipped, parts);
            }
            if flipped && matches!(self.kind(have), TypeKind::Param(_)) {
                return false;
            }
            if !iter {
                let held = self.held_as(want, have);
                parts.push(held);
            }
            return true;
        }
        if self.program().embeds(want, have) {
            return true;
        }
        match (self.kind(want).clone(), self.kind(have).clone()) {
            (TypeKind::Tuple(want), TypeKind::Tuple(have)) => {
                self.all_convert(&want, &have, flipped, parts)
            }
            (TypeKind::Record(want), TypeKind::Record(have)) => {
                if want.len() != have.len() {
                    return false;
                }
                let mut changed = false;
                for &(name, want) in want.iter() {
                    if let Some(have) = have.iter().find(|x| x.0 == name) {
                        changed |= self.converts_to(want, have.1, flipped, parts);
                    }
                }
                changed
            }
            (TypeKind::Func(want), TypeKind::Func(have)) => {
                let params = self.all_convert(&have.params, &want.params, !flipped, parts);
                self.converts_to(want.ret, have.ret, flipped, parts) || params
            }
            (TypeKind::Named(decl, want), TypeKind::Named(of, have)) => {
                if decl != of || want.len() != have.len() {
                    return false;
                }
                let mut changed = false;
                for (i, (&want, &have)) in want.iter().zip(have.iter()).enumerate() {
                    let goes = self.program().variance(decl, i);
                    changed |= match goes.into && !goes.out {
                        true => self.converts_to(have, want, !flipped, parts),
                        false => self.converts_to(want, have, flipped, parts),
                    };
                }
                changed
            }
            _ => false,
        }
    }

    fn all_convert(
        &mut self,
        want: &[TypeId],
        have: &[TypeId],
        flipped: bool,
        parts: &mut Vec<Held>,
    ) -> bool {
        let mut changed = false;
        if want.len() == have.len() {
            for (&want, &have) in want.iter().zip(have) {
                changed |= self.converts_to(want, have, flipped, parts);
            }
        }
        changed
    }
}
