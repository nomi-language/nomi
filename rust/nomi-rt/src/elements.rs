//! The elements of a List or a Vector, one at a time.

use crate::{List, Value, Vector};

/// What is left of a List or a Vector that is being walked. A resumable walk
/// holds one between two steps.
#[derive(Clone)]
pub enum Elements {
    List(List),
    Vector(Vector),
}

impl Elements {
    /// `None` for a value that is neither.
    pub fn of(value: &Value) -> Option<Elements> {
        match value {
            Value::List(xs) => Some(Elements::List(xs.clone())),
            Value::Vector(xs) => Some(Elements::Vector(xs.clone())),
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Elements::List(xs) => xs.len(),
            Elements::Vector(xs) => xs.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Iterator for Elements {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        match self {
            Elements::List(xs) => {
                let (first, rest) = (xs.first()?.clone(), xs.rest()?.clone());
                *xs = rest;
                Some(first)
            }
            Elements::Vector(xs) => {
                let first = xs.get(0)?.clone();
                *xs = xs.slice(1, xs.len());
                Some(first)
            }
        }
    }
}
