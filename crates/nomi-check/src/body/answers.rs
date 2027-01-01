//! What a body has found so far, by key.

use std::hash::Hash;

use crate::table::HashMap;

/// A table that can be taken back to what it held before. A part of a body
/// that is checked again with more known starts from there.
pub(super) struct Answers<K, V> {
    now: HashMap<K, V>,
    /// Each key that was set or taken, with what it held then.
    log: Vec<(K, Option<V>)>,
}

/// A point to go back to.
#[derive(Clone, Copy, Default)]
pub(super) struct Mark(usize);

impl<K: Copy + Eq + Hash, V> Default for Answers<K, V> {
    fn default() -> Self {
        Answers {
            now: HashMap::default(),
            log: Vec::new(),
        }
    }
}

impl<K: Copy + Eq + Hash, V> Answers<K, V> {
    pub fn get(&self, key: K) -> Option<&V> {
        self.now.get(&key)
    }

    pub fn set(&mut self, key: K, value: V) {
        let before = self.now.insert(key, value);
        self.log.push((key, before));
    }

    /// Removes what `key` has.
    pub fn take(&mut self, key: K) {
        if let Some(before) = self.now.remove(&key) {
            self.log.push((key, Some(before)));
        }
    }

    pub fn mark(&self) -> Mark {
        Mark(self.log.len())
    }

    pub fn back_to(&mut self, mark: Mark) {
        for (key, before) in self.log.drain(mark.0..).rev() {
            match before {
                Some(value) => self.now.insert(key, value),
                None => self.now.remove(&key),
            };
        }
    }

    /// The keys set or taken after `mark`, in order.
    pub fn since(&self, mark: Mark) -> Vec<K> {
        self.log[mark.0..].iter().map(|x| x.0).collect()
    }

    /// Everything found, in the order it was first set.
    pub fn into_found(mut self) -> Vec<(K, V)> {
        let keys = self.log.into_iter().map(|x| x.0);
        keys.filter_map(|key| self.now.remove(&key).map(|x| (key, x)))
            .collect()
    }
}
