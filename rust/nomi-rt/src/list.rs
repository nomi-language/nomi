//! Nomi's `List`: cons cells, each holding its list's length.

use crate::value::{release, Value};
use crate::Shared;

/// An immutable list. Prepending shares the rest.
#[derive(Clone, Default)]
pub struct List(Option<Shared<Cell>>);

struct Cell {
    head: Value,
    tail: List,
    len: usize,
}

impl List {
    pub const EMPTY: List = List(None);

    pub fn cons(head: Value, tail: List) -> List {
        let len = tail.len() + 1;
        List(Some(Shared::new(Cell { head, tail, len })))
    }

    /// `items` in order, then `tail`.
    pub fn onto<I>(items: I, tail: List) -> List
    where
        I: IntoIterator<Item = Value>,
        I::IntoIter: DoubleEndedIterator,
    {
        items
            .into_iter()
            .rev()
            .fold(tail, |rest, item| List::cons(item, rest))
    }

    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |cell| cell.len)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn first(&self) -> Option<&Value> {
        self.0.as_ref().map(|cell| &cell.head)
    }

    /// The list after its first element.
    pub fn rest(&self) -> Option<&List> {
        self.0.as_ref().map(|cell| &cell.tail)
    }

    /// The list from position `n` on, shared.
    pub fn skip(&self, n: usize) -> Option<&List> {
        let mut at = self;
        for _ in 0..n {
            at = at.rest()?;
        }
        Some(at)
    }

    /// The last `n` elements, shared.
    pub fn last(&self, n: usize) -> Option<&List> {
        self.skip(self.len().checked_sub(n)?)
    }

    /// The elements from position `from` up to `drop` before the end.
    pub fn slice(&self, from: usize, drop: usize) -> Option<List> {
        let start = self.skip(from)?;
        if drop == 0 {
            return Some(start.clone());
        }
        let kept = start.len().checked_sub(drop)?;
        Some(start.copied(kept, List::EMPTY))
    }

    /// This list, then `other`, which is shared.
    pub fn concat(&self, other: &List) -> List {
        if other.is_empty() {
            return self.clone();
        }
        self.copied(self.len(), other.clone())
    }

    /// The first `n` elements, then `tail`. A list is built from its end, so
    /// the elements are found first, and a few need no allocation for that.
    fn copied(&self, n: usize, tail: List) -> List {
        let mut few = [&Value::Unit; 16];
        let mut many = Vec::new();
        let found = match few.get_mut(..n) {
            Some(few) => few,
            None => {
                many.resize(n, &Value::Unit);
                &mut many[..]
            }
        };
        for (slot, item) in found.iter_mut().zip(self.iter()) {
            *slot = item;
        }
        List::onto(found.iter().map(|&item| item.clone()), tail)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Value> {
        let mut at = self;
        std::iter::from_fn(move || {
            let cell = at.0.as_ref()?;
            at = &cell.tail;
            Some(&cell.head)
        })
    }

    /// Takes the first element off. It is moved out of a cell that nothing
    /// else holds, and the cell is freed.
    pub(crate) fn pop(&mut self) -> Option<Value> {
        let (first, rest) = match Shared::try_unwrap(self.0.take()?) {
            Ok(cell) => cell.into_parts(),
            Err(cell) => (cell.head.another(), cell.tail.clone()),
        };
        *self = rest;
        Some(first)
    }

    pub(crate) fn is_last_holder(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|c| Shared::strong_count(c) == 1)
    }

    /// The first cell's parts when nothing else holds the cell.
    pub(crate) fn into_last_cell(self) -> Option<(Value, List)> {
        Shared::into_inner(self.0?).map(Cell::into_parts)
    }
}

impl Cell {
    fn into_parts(mut self) -> (Value, List) {
        (
            std::mem::take(&mut self.head),
            std::mem::take(&mut self.tail),
        )
    }
}

impl Drop for Cell {
    fn drop(&mut self) {
        if self.head.owns_more() || self.tail.is_last_holder() {
            release([
                std::mem::take(&mut self.head),
                Value::List(std::mem::take(&mut self.tail)),
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[i64]) -> List {
        List::onto(items.iter().map(|&n| Value::Int(n.into())), List::EMPTY)
    }

    fn show(xs: &List) -> String {
        format!("{:?}", xs.iter().collect::<Vec<_>>())
    }

    #[test]
    fn parts_of_a_list() {
        let xs = list(&[1, 2, 3, 4]);
        assert_eq!(xs.len(), 4);
        assert_eq!(xs.skip(2).map(show).as_deref(), Some("[3, 4]"));
        assert_eq!(xs.skip(4).map(show).as_deref(), Some("[]"));
        assert!(xs.skip(5).is_none());
        assert_eq!(xs.last(1).map(show).as_deref(), Some("[4]"));
        assert!(xs.last(5).is_none());
        assert_eq!(xs.slice(1, 1).as_ref().map(show).as_deref(), Some("[2, 3]"));
        assert_eq!(xs.slice(4, 0).as_ref().map(show).as_deref(), Some("[]"));
        assert!(xs.slice(3, 2).is_none());
        assert_eq!(show(&xs.concat(&list(&[9]))), "[1, 2, 3, 4, 9]");
        assert_eq!(xs.concat(&list(&[9])).len(), 5);
        assert_eq!(show(&xs.concat(&List::EMPTY)), show(&xs));
        assert_eq!(show(&List::EMPTY.concat(&xs)), show(&xs));
        for len in [15, 16, 17, 40] {
            let items: Vec<i64> = (0..len).collect();
            let xs = list(&items);
            let all = xs.concat(&list(&[len, len + 1]));
            assert_eq!(show(&all), show(&list(&(0..len + 2).collect::<Vec<_>>())));
            assert_eq!(all.slice(0, 2).as_ref().map(show), Some(show(&xs)));
        }
        assert!(List::EMPTY.first().is_none() && List::EMPTY.rest().is_none());
    }

    #[test]
    fn a_long_list_is_freed_without_deep_calls() {
        let mut xs = List::EMPTY;
        for _ in 0..1_000_000 {
            xs = List::cons(Value::Unit, xs);
        }
        // A holder of the middle keeps it.
        let middle = xs.skip(500_000).cloned();
        drop(xs);
        assert_eq!(middle.map(|m| m.len()), Some(500_000));
    }
}
