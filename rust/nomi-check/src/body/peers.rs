//! The parameters of the lambdas in a literal's items.
//!
//! `[fn a: Day -> a.n, fn b -> b.n]` says what `b` is: the lambdas at one
//! place in the items of a literal take the same things. What an annotation
//! says holds for every item, and what an item was found to be holds for the
//! ones after it.

use nomi_syntax::ast::{Lambda, Node, NodeId, NodeKind};

use crate::arena::TypeId;
use crate::declare::annotation::Bare;
use crate::known::Item;
use crate::types::TypeKind;

use super::block::ungrouped;
use super::{Checker, Ty};

/// A step from an item to a part of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step<'a> {
    Tuple(usize),
    Field(&'a str),
    /// An item of a list, a vector or a set.
    Item,
    Key,
    Value,
}

type Path<'a> = Vec<Step<'a>>;

/// The lambdas in the items of one literal.
pub(super) struct Peers<'a> {
    /// Each place with a lambda, and what the ones there take.
    places: Vec<(Path<'a>, Vec<Ty>)>,
    /// The lambdas with a parameter that says no type, each by its place.
    waiting: Vec<(NodeId, usize)>,
}

fn lambdas<'a>(node: &'a Node, path: &Path<'a>, out: &mut Vec<(Path<'a>, NodeId, &'a Lambda)>) {
    let at = |step| [&path[..], &[step]].concat();
    let node = ungrouped(node);
    match &node.kind {
        NodeKind::Lambda(x) => out.push((path.clone(), node.head.id, x)),
        NodeKind::TupleLit(x) => {
            for (i, item) in x.items.iter().enumerate() {
                lambdas(item, &at(Step::Tuple(i)), out);
            }
        }
        NodeKind::StructLit(x) if x.type_name.is_none() && x.spread.is_none() => {
            for field in &x.fields {
                lambdas(&field.value, &at(Step::Field(&field.name)), out);
            }
        }
        NodeKind::ListLit(x) if x.type_name.is_none() && x.spreads.is_empty() => {
            for item in &x.items {
                lambdas(item, &at(Step::Item), out);
            }
        }
        NodeKind::MapLit(x) if x.type_name.is_none() && x.spreads.is_empty() => {
            for entry in &x.entries {
                lambdas(&entry.key, &at(Step::Key), out);
                lambdas(&entry.value, &at(Step::Value), out);
            }
        }
        _ => {}
    }
}

impl<'a> Checker<'_, 'a> {
    /// The lambdas in `items`, for [`Checker::learn_peers`] and
    /// [`Checker::drop_peers`].
    pub(super) fn peers(&mut self, items: impl Iterator<Item = &'a Node>) -> Peers<'a> {
        let mut found = Vec::new();
        for item in items {
            lambdas(item, &Vec::new(), &mut found);
        }
        let mut peers = Peers {
            places: Vec::new(),
            waiting: Vec::new(),
        };
        for (path, id, lambda) in found {
            let place = peers.places.iter().position(|x| x.0 == path);
            let place = place.unwrap_or_else(|| {
                peers.places.push((path, Vec::new()));
                peers.places.len() - 1
            });
            let slots = &mut peers.places[place].1;
            slots.resize(slots.len().max(lambda.params.len()), None);
            let mut waits = false;
            for (i, param) in lambda.params.iter().enumerate() {
                let Some(written) = &param.type_annotation else {
                    waits |= param.destructure.is_none() && param.default.is_none();
                    continue;
                };
                if param.destructure.is_none() && peers.places[place].1[i].is_none() {
                    let env = self.body.env.clone();
                    let ty = self.quietly(|c| c.declared.resolve(&env, written, Bare::Filled));
                    peers.places[place].1[i] = ty;
                }
            }
            if waits && !self.body.peers.contains_key(&id) {
                peers.waiting.push((id, place));
            }
        }
        self.tell_peers(&peers);
        peers
    }

    fn tell_peers(&mut self, peers: &Peers<'a>) {
        for &(id, place) in &peers.waiting {
            let known = peers.places[place].1.clone();
            self.body.peers.insert(id, known);
        }
    }

    /// Takes what the items so far are for the ones that follow.
    pub(super) fn learn_peers(&mut self, peers: &mut Peers<'a>, item: TypeId) {
        if peers.waiting.is_empty() {
            return;
        }
        for (path, slots) in &mut peers.places {
            let Some(ty) = self.part_at(item, path) else {
                continue;
            };
            let TypeKind::Func(func) = self.kind(ty).clone() else {
                continue;
            };
            for (slot, &param) in slots.iter_mut().zip(func.params.iter()) {
                if slot.is_none() && !self.open(param) {
                    *slot = Some(param);
                }
            }
        }
        self.tell_peers(peers);
    }

    pub(super) fn drop_peers(&mut self, peers: Peers<'a>) {
        for (id, _) in peers.waiting {
            self.body.peers.remove(&id);
        }
    }

    fn part_at(&mut self, ty: TypeId, path: &Path<'a>) -> Ty {
        let mut ty = self.resolved(ty);
        for step in path {
            let part = match (step, self.kind(ty)) {
                (&Step::Tuple(i), TypeKind::Tuple(items)) => *items.get(i)?,
                (Step::Field(name), TypeKind::Record(fields)) => {
                    let names = &self.declared.program.names;
                    fields.iter().find(|x| names.text(x.0) == *name)?.1
                }
                (Step::Item, _) => {
                    let seq = [Item::List, Item::Vector, Item::Set];
                    let args = seq.into_iter().find_map(|x| self.args_of(ty, x))?;
                    *args.first()?
                }
                (Step::Key, _) => *self.args_of(ty, Item::Map)?.first()?,
                (Step::Value, _) => *self.args_of(ty, Item::Map)?.get(1)?,
                _ => return None,
            };
            ty = self.resolved(part);
        }
        Some(ty)
    }
}
