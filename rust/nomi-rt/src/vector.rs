//! Nomi's `Vector`.

use crate::value::{release, Value};
use crate::Shared;

/// An immutable vector: a window onto shared elements. Reading an element
/// and taking a slice cost the same at any length. A change copies the
/// window, unless nothing else holds the elements.
#[derive(Clone, Default)]
pub struct Vector {
    items: Shared<Items>,
    from: usize,
    to: usize,
}

#[derive(Clone, Default)]
struct Items(Vec<Value>);

impl From<Vec<Value>> for Vector {
    fn from(items: Vec<Value>) -> Vector {
        Vector {
            from: 0,
            to: items.len(),
            items: Shared::new(Items(items)),
        }
    }
}

impl Vector {
    pub fn as_slice(&self) -> &[Value] {
        self.items.0.get(self.from..self.to).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.as_slice().len()
    }

    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Value> {
        self.as_slice().get(index)
    }

    /// The elements from position `from` up to `to`, shared. A position past
    /// the end is the end.
    pub fn slice(&self, from: usize, to: usize) -> Vector {
        let to = to.min(self.len());
        Vector {
            items: self.items.clone(),
            from: self.from + from.min(to),
            to: self.from + to,
        }
    }

    /// This vector with `item` after its last.
    pub fn push(mut self, item: Value) -> Vector {
        self.items_mut().push(item);
        self.to += 1;
        self
    }

    /// This vector with another element at `index`, or `None` when it has no
    /// such position.
    pub fn with(mut self, index: usize, item: Value) -> Option<Vector> {
        *self.items_mut().get_mut(index)? = item;
        Some(self)
    }

    /// This vector, then `other`.
    pub fn concat(mut self, other: &Vector) -> Vector {
        self.items_mut().extend_from_slice(other.as_slice());
        self.to += other.len();
        self
    }

    /// The elements as this vector's alone, which it then holds from the
    /// first to the last.
    fn items_mut(&mut self) -> &mut Vec<Value> {
        if self.from != 0 || self.to != self.items.0.len() {
            *self = Vector::from(self.as_slice().to_vec());
        }
        &mut Shared::make_mut(&mut self.items).0
    }

    pub(crate) fn is_last_holder(&self) -> bool {
        Shared::strong_count(&self.items) == 1 && !self.items.0.is_empty()
    }

    /// The elements when nothing else holds them, those outside the window
    /// too.
    pub(crate) fn into_last_items(self) -> Option<Vec<Value>> {
        let mut items = Shared::into_inner(self.items)?;
        Some(std::mem::take(&mut items.0))
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        if self.0.iter().any(Value::owns_more) {
            release(std::mem::take(&mut self.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector(items: &[i64]) -> Vector {
        let items: Vec<Value> = items.iter().map(|&n| Value::Int(n.into())).collect();
        items.into()
    }

    fn show(xs: &Vector) -> String {
        format!("{:?}", xs.as_slice())
    }

    #[test]
    fn a_change_leaves_every_other_holder_alone() {
        let xs = vector(&[1, 2, 3, 4]);
        let middle = xs.slice(1, 3);
        let nine = || Value::Int(9i64.into());
        assert_eq!(show(&middle), "[2, 3]");
        assert_eq!(show(&middle.clone().push(nine())), "[2, 3, 9]");
        assert_eq!(show(&middle.clone().concat(&xs)), "[2, 3, 1, 2, 3, 4]");
        let changed = middle.clone().with(1, nine());
        assert_eq!(changed.as_ref().map(show).as_deref(), Some("[2, 9]"));
        assert!(middle.clone().with(2, nine()).is_none());
        assert_eq!(
            (show(&xs), show(&middle)),
            ("[1, 2, 3, 4]".into(), "[2, 3]".into())
        );
    }

    #[test]
    fn a_slice_stops_at_the_end() {
        let xs = vector(&[1, 2, 3]);
        assert_eq!(show(&xs.slice(2, 9)), "[3]");
        assert_eq!(show(&xs.slice(7, 9)), "[]");
        assert_eq!(show(&xs.slice(1, 3).slice(1, 2)), "[3]");
        assert!(xs.slice(1, 1).is_empty() && Vector::default().is_empty());
        assert!(xs.slice(0, 2).get(2).is_none());
    }

    #[test]
    fn a_deep_vector_is_freed_without_deep_calls() {
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            value = Value::Vector(vec![value].into());
        }
        drop(value);
    }
}
