//! What is known of the elements an iterator goes over.
//!
//! `Iter.each(1..=10, fn n -> 100 / n)` divides by a `NonZeroInt`: the range
//! says that no element is zero, and `each` passes its callback the elements.
//! [`Fact`] is what a source says of its elements, and the callback's
//! parameter is known to be that.

use nomi_syntax::ast::{Break, Call, Lambda, Node, NodeId, NodeKind, RangeLit, Return};
use nomi_syntax::shape::{cast, walk, Field};

use crate::arena::{LocalId, TypeId};
use crate::known::Item;
use crate::range::{End, Family, Range};
use crate::rational::Rational;
use crate::types::{FuncType, TypeKind};

use super::block::{tail, ungrouped};
use super::ranges::{arguments, Proof};
use super::{Checker, Ty};

/// What every element is known to be.
#[derive(Clone, Debug)]
pub(super) enum Fact {
    In(Family, Range),
    /// A tuple, with what is known of each part.
    Parts(Vec<Option<Fact>>),
}

/// A callback of an `Iter` function: what it goes over, and which of its
/// parameters are elements.
#[derive(Clone, Copy)]
pub(super) struct Callback<'a> {
    source: &'a Node,
    params: &'static [usize],
}

/// The parameters of an `Iter` function's callback that are elements.
fn element_params(name: &str) -> Option<&'static [usize]> {
    Some(match name {
        "map" | "filter" | "reject" | "each" | "find" | "find_map" | "find_index"
        | "any_match?" | "all_match?" | "flat_map" | "filter_map" | "take_while" | "drop_while"
        | "partition" | "group_by" | "count_by" | "min_by" | "max_by" | "sum_by" | "mean_by"
        | "product_by" | "chunk_by" | "sort_by" => &[0],
        "sort_with" => &[0, 1],
        "reduce" | "scan" | "reduce_ok" | "map_reduce" => &[1],
        _ => return None,
    })
}

/// Whether the elements an `Iter` function gives are ones it was given.
fn passes_through(name: &str) -> bool {
    matches!(
        name,
        "filter"
            | "reject"
            | "take"
            | "drop"
            | "take_while"
            | "drop_while"
            | "sort"
            | "sort_by"
            | "sort_with"
            | "reverse"
            | "to_list"
            | "to_vector"
            | "to_set"
            | "cycle"
    )
}

/// How many calls deep a source is followed.
const MOST_DEPTH: usize = 32;

/// Whether `lambda` can end before its last expression.
fn leaves_early(lambda: &Lambda) -> bool {
    let mut found = false;
    for stmt in &lambda.body.kind.stmts {
        walk(stmt.view(), &mut |_, shape| {
            found |= cast::<Return>(shape).is_some() || cast::<Break>(shape).is_some();
            !found
        });
    }
    found
}

fn either(a: Fact, b: Fact) -> Option<Fact> {
    match (a, b) {
        (Fact::In(family, a), Fact::In(of, b)) if family == of => {
            let range = a.union(&b);
            range.known.then_some(Fact::In(family, range))
        }
        (Fact::Parts(a), Fact::Parts(b)) if a.len() == b.len() => {
            let parts = a.into_iter().zip(b);
            parts_of(parts.map(|(a, b)| either(a?, b?)).collect())
        }
        _ => None,
    }
}

fn parts_of(parts: Vec<Option<Fact>>) -> Option<Fact> {
    parts
        .iter()
        .any(Option::is_some)
        .then_some(Fact::Parts(parts))
}

/// The whole numbers from `low` to `high`.
fn whole(low: Option<End>, high: Option<End>) -> Option<Fact> {
    if low.is_none() && high.is_none() {
        return None;
    }
    let range = Range::between(low, high).normal(Family::Int);
    (!range.is_empty()).then_some(Fact::In(Family::Int, range))
}

impl<'a> Checker<'_, 'a> {
    /// Notes the callbacks of a call of an `Iter` function, before its
    /// arguments are checked.
    pub(super) fn note_callbacks(&mut self, name: &str, args: &[&'a Node]) {
        let (Some(params), [source, rest @ ..]) = (element_params(name), args) else {
            return;
        };
        for arg in rest {
            let callback = Callback { source, params };
            self.body.callbacks.insert(ungrouped(arg).head.id, callback);
        }
    }

    /// Whether the elements that a callback's parameter takes are each a
    /// `want`, though what gives them says only that they are a `have`.
    fn proves_element(
        &mut self,
        callback: Callback<'a>,
        at: usize,
        have: TypeId,
        want: TypeId,
    ) -> bool {
        if !callback.params.contains(&at) || !self.program().is_subtype(want) {
            return false;
        }
        let Some(Fact::In(family, range)) = self.elements(callback.source, 0) else {
            return false;
        };
        let have = self.resolved(have);
        self.family_of(Some(want)) == Some(family)
            && self.base(want) == have
            && self.is_provable(want, family)
            && range.within(&self.type_range(Some(want), family).0)
    }

    /// The type of a callback as it is passed: one that asks for a subtype
    /// takes each element, when each is known to be one.
    pub(super) fn callback_passed(&mut self, node: &'a Node, have: Ty, want: TypeId) -> Ty {
        let callback = *self.body.callbacks.get(&ungrouped(node).head.id)?;
        let have = self.func_of(have)?;
        let want = self.func_of(Some(want))?;
        let mut params = have.params.to_vec();
        for (i, param) in params.iter_mut().enumerate() {
            let Some(&asked) = want.params.get(i) else {
                break;
            };
            if self.proves_element(callback, i, asked, *param) {
                *param = self.resolved(asked);
            }
        }
        (params[..] != have.params[..]).then(|| {
            let params = params.into();
            let passed = TypeKind::Func(FuncType { params, ..have });
            self.program().types.intern(passed)
        })
    }

    /// Gives a callback's parameters what is known of the elements.
    pub(super) fn bind_elements(
        &mut self,
        lambda: NodeId,
        x: &'a Lambda,
        params: &mut [TypeId],
        want: &FuncType,
    ) {
        let Some(&callback) = self.body.callbacks.get(&lambda) else {
            return;
        };
        let Some(fact) = self.elements(callback.source, 0) else {
            return;
        };
        for &i in callback.params {
            let (Some(param), true) = (x.params.get(i), i < params.len()) else {
                continue;
            };
            if let Some(pattern) = &param.destructure {
                self.bind_parts(pattern, &fact);
                continue;
            }
            if let Some(&local) = self.kept.locals.get(&(self.file(), param.pos)) {
                self.bind_fact(local, &fact);
            }
            if let (Some(_), Some(&asked)) = (&param.type_annotation, want.params.get(i)) {
                if self.proves_element(callback, i, asked, params[i]) {
                    params[i] = self.resolved(asked);
                }
            }
        }
    }

    fn bind_fact(&mut self, local: LocalId, fact: &Fact) {
        let Fact::In(family, range) = fact else {
            return;
        };
        let ty = self.local_type(local);
        if self.family_of(ty) != Some(*family) {
            return;
        }
        let declared = self.type_range(ty, *family).0;
        let range = declared.meet(range, *family);
        if range.known {
            self.prove(local, Proof::In(*family, range));
        }
    }

    fn bind_parts(&mut self, pattern: &'a Node, fact: &Fact) {
        match (&pattern.kind, fact) {
            (NodeKind::IdentPattern(_), fact) => {
                let at = (self.file(), pattern.head.pos);
                if let Some(&local) = self.kept.locals.get(&at) {
                    self.bind_fact(local, fact);
                }
            }
            (NodeKind::TuplePattern(x), Fact::Parts(parts))
                if !x.flat && x.patterns.len() == parts.len() =>
            {
                for (pattern, part) in x.patterns.iter().zip(parts) {
                    if let Some(part) = part {
                        self.bind_parts(pattern, part);
                    }
                }
            }
            _ => {}
        }
    }

    /// What is known of each element of `node`.
    fn elements(&mut self, node: &'a Node, depth: usize) -> Option<Fact> {
        if depth > MOST_DEPTH {
            return None;
        }
        match &ungrouped(node).kind {
            NodeKind::RangeLit(x) => self.range_elements(x),
            NodeKind::ListLit(x) if x.spreads.is_empty() => {
                let mut items = x.items.iter();
                let first = self.fact_of(items.next()?)?;
                items.try_fold(first, |all, item| either(all, self.fact_of(item)?))
            }
            NodeKind::Call(x) => self.call_elements(x, None, depth),
            NodeKind::Binary(x) if x.op.0 == "|>" => match &ungrouped(&x.right).kind {
                NodeKind::Call(call) => self.call_elements(call, Some(&x.left), depth),
                _ => None,
            },
            _ => None,
        }
    }

    fn call_elements(
        &mut self,
        call: &'a Call,
        piped: Option<&'a Node>,
        depth: usize,
    ) -> Option<Fact> {
        let (owner, name) = self.std_callee(&call.func)?;
        let name = name.to_string();
        let args = arguments(call, piped);
        match (owner, &*name, &args[..]) {
            (Item::Range | Item::Iter, "from", &[start]) => self.starting_at(start),
            (Item::Range, "naturals", &[]) => whole(Some(End::closed(Rational::from(0))), None),
            (Item::Range, "step_by", &[range, _]) => {
                let NodeKind::RangeLit(x) = &ungrouped(range).kind else {
                    return None;
                };
                let (start, end) = (x.start.as_deref()?, x.end.as_deref()?);
                if !self.is_whole(start) {
                    return None;
                }
                let end = self.known_range(end, Family::Int);
                let all = self.known_range(start, Family::Int).union(&end);
                whole(all.low, all.high)
            }
            (Item::Iter, _, &[source, ..]) if passes_through(&name) => {
                self.elements(source, depth + 1)
            }
            (Item::Iter, "concat", &[a, b]) => {
                let a = self.elements(a, depth + 1)?;
                either(a, self.elements(b, depth + 1)?)
            }
            (Item::Iter, "with_index", &[source]) => {
                let source = self.elements(source, depth + 1)?;
                Some(Fact::Parts(vec![None, Some(source)]))
            }
            (Item::Iter, "zip", &[a, b]) => {
                let a = self.elements(a, depth + 1);
                parts_of(vec![a, self.elements(b, depth + 1)])
            }
            (Item::Iter, "map", &[_, callback]) | (Item::Iter, "scan", &[_, _, callback]) => {
                let NodeKind::Lambda(x) = &ungrouped(callback).kind else {
                    return None;
                };
                if leaves_early(x) {
                    return None;
                }
                self.fact_of(tail(&x.body.kind)?)
            }
            _ => None,
        }
    }

    fn starting_at(&mut self, start: &'a Node) -> Option<Fact> {
        if !self.is_whole(start) {
            return None;
        }
        let start = self.known_range(start, Family::Int);
        whole(Some(start.low?), None)
    }

    fn range_elements(&mut self, x: &'a RangeLit) -> Option<Fact> {
        let start = x.start.as_deref()?;
        if !self.is_whole(start) {
            return None;
        }
        let low = self.known_range(start, Family::Int).low;
        let mut high = None;
        if let Some(end) = x.end.as_deref() {
            high = self.known_range(end, Family::Int).high.map(|end| End {
                open: end.open || !x.inclusive,
                ..end
            });
        }
        whole(low, high)
    }

    fn is_whole(&mut self, node: &'a Node) -> bool {
        self.value_family(node) == Some(Family::Int)
    }

    /// The range of a value, or of the local it reads.
    fn known_range(&mut self, node: &'a Node, family: Family) -> Range {
        let range = self.value_range(node, family);
        if range.known {
            return range;
        }
        match self.local_read(node) {
            Some(local) => self.local_range(local, family),
            None => range,
        }
    }

    fn fact_of(&mut self, node: &'a Node) -> Option<Fact> {
        if let NodeKind::TupleLit(x) = &ungrouped(node).kind {
            let parts = x.items.iter().map(|x| self.fact_of(x));
            return parts_of(parts.collect());
        }
        let family = self.value_family(node)?;
        let range = self.known_range(node, family);
        range.known.then(|| {
            let typed = false;
            Fact::In(family, Range { typed, ..range })
        })
    }
}
