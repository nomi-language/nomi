//! Nomi's `Map`.
//!
//! A Map finds a key by its hash and an equality that can be the program's
//! own, so it does neither itself. [`Find`](crate::Find) runs both, and what
//! it answers says where a change goes.

use std::collections::HashMap;

use crate::hash::Remix;
use crate::value::{release, Value};
use crate::Shared;

/// An immutable map that keeps its entries in the order their keys were
/// first put. A change copies the entries, unless nothing else holds them.
#[derive(Clone, Default)]
pub struct Map(Shared<Window>);

#[derive(Clone, Default)]
struct Window {
    table: Shared<Table>,
    /// How many of the table's first entries are not this map's.
    from: usize,
}

#[derive(Clone, Default)]
struct Table {
    entries: Vec<Entry>,
    /// The last entry of each hash.
    last: HashMap<u64, usize, Remix>,
}

#[derive(Clone)]
struct Entry {
    hash: u64,
    key: Value,
    value: Value,
    /// The entry before this one in the table whose hash is the same.
    before: Option<usize>,
}

impl Map {
    fn entries(&self) -> &[Entry] {
        self.0.table.entries.get(self.0.from..).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.entries().len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    /// The key and value at a position.
    pub fn entry(&self, at: usize) -> Option<(&Value, &Value)> {
        self.entries().get(at).map(|e| (&e.key, &e.value))
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&Value, &Value)> {
        self.entries().iter().map(|e| (&e.key, &e.value))
    }

    /// The hash of the key at a position.
    pub(crate) fn hash_at(&self, at: usize) -> Option<u64> {
        self.entries().get(at).map(|e| e.hash)
    }

    /// The position of one key with this hash. [`Map::before`] gives the
    /// rest of them.
    pub(crate) fn last_of(&self, hash: u64) -> Option<usize> {
        self.0.table.last.get(&hash)?.checked_sub(self.0.from)
    }

    pub(crate) fn before(&self, at: usize) -> Option<usize> {
        self.entries().get(at)?.before?.checked_sub(self.0.from)
    }

    /// Puts an entry at the position of the one it replaces, or last when
    /// it replaces none. The key put is the one the map then holds.
    pub(crate) fn put(&mut self, at: Option<usize>, hash: u64, key: Value, value: Value) {
        if self.0.from > 0 {
            *self = self.filter(|_| true);
        }
        let table = Shared::make_mut(&mut Shared::make_mut(&mut self.0).table);
        if let Some(entry) = at.and_then(|at| table.entries.get_mut(at)) {
            entry.key = key;
            entry.value = value;
            return;
        }
        let before = table.last.insert(hash, table.entries.len());
        table.entries.push(Entry {
            hash,
            key,
            value,
            before,
        });
    }

    /// This map with another value for each key.
    pub fn with_values(&self, values: Vec<Value>) -> Map {
        let mut map = match self.0.from {
            0 => self.clone(),
            _ => self.filter(|_| true),
        };
        let table = Shared::make_mut(&mut Shared::make_mut(&mut map.0).table);
        for (entry, value) in table.entries.iter_mut().zip(values) {
            entry.value = value;
        }
        map
    }

    /// This map without its first entry, sharing the rest.
    pub fn rest(&self) -> Map {
        Map(Shared::new(Window {
            table: self.0.table.clone(),
            from: self.0.table.entries.len().min(self.0.from + 1),
        }))
    }

    /// The entries whose positions `keep` answers for.
    pub fn filter(&self, mut keep: impl FnMut(usize) -> bool) -> Map {
        let mut kept = Map::default();
        for (at, entry) in self.entries().iter().enumerate() {
            if keep(at) {
                kept.put(None, entry.hash, entry.key.clone(), entry.value.clone());
            }
        }
        kept
    }

    pub(crate) fn is_last_holder(&self) -> bool {
        Shared::strong_count(&self.0) == 1
            && Shared::strong_count(&self.0.table) == 1
            && !self.0.table.entries.is_empty()
    }

    /// Every key and value when nothing else holds them.
    pub(crate) fn into_last_parts(self) -> Option<Vec<Value>> {
        Some(Shared::into_inner(Shared::into_inner(self.0)?.table)?.take_parts())
    }
}

impl Table {
    fn take_parts(&mut self) -> Vec<Value> {
        let entries = std::mem::take(&mut self.entries).into_iter();
        entries.flat_map(|e| [e.key, e.value]).collect()
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        let deep = |e: &Entry| e.key.owns_more() || e.value.owns_more();
        if self.entries.iter().any(deep) {
            release(self.take_parts());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(n: i64) -> Value {
        Value::Int(n.into())
    }

    fn show(map: &Map) -> String {
        format!("{:?}", map.iter().collect::<Vec<_>>())
    }

    #[test]
    fn a_replaced_entry_keeps_its_position() {
        let mut map = Map::default();
        for (hash, key) in [(7, 1), (8, 2), (7, 3)] {
            map.put(None, hash, int(key), int(key * 10));
        }
        let before = map.clone();
        assert_eq!(map.last_of(7).and_then(|at| map.before(at)), Some(0));
        map.put(Some(0), 7, int(1), int(0));
        assert_eq!(show(&map), "[(1, 0), (2, 20), (3, 30)]");
        assert_eq!(show(&before), "[(1, 10), (2, 20), (3, 30)]");
        let rest = map.filter(|at| at != 0);
        assert_eq!(show(&rest), "[(2, 20), (3, 30)]");
        assert_eq!((rest.last_of(7), rest.before(1)), (Some(1), None));
        let changed = rest.with_values(vec![int(5), int(6)]);
        assert_eq!(show(&changed), "[(2, 5), (3, 6)]");
    }

    #[test]
    fn a_map_without_its_first_entry_shares_the_rest() {
        let mut map = Map::default();
        for key in 0..4 {
            map.put(None, u64::from(key == 3), int(key), int(key * 10));
        }
        let rest = map.rest().rest();
        assert!(Shared::ptr_eq(&map.0.table, &rest.0.table));
        assert_eq!(show(&rest), "[(2, 20), (3, 30)]");
        // The entries left out have the hash of the first that is not.
        assert_eq!((rest.last_of(0), rest.before(0)), (Some(0), None));
        assert_eq!(rest.rest().last_of(0), None);
        let mut put = rest.clone();
        put.put(rest.last_of(0), 0, int(2), int(5));
        assert_eq!(show(&put), "[(2, 5), (3, 30)]");
        assert_eq!(show(&rest), "[(2, 20), (3, 30)]");
        let changed = rest.with_values(vec![int(7), int(8)]);
        assert_eq!(show(&changed), "[(2, 7), (3, 8)]");
        assert_eq!(rest.rest().rest().rest().len(), 0);
    }

    #[test]
    fn a_deep_map_is_freed_without_deep_calls() {
        let mut value = Value::Unit;
        for _ in 0..200_000 {
            let mut map = Map::default();
            map.put(None, 1, Value::Unit, value);
            value = Value::Map(map);
        }
        drop(value);
    }
}
