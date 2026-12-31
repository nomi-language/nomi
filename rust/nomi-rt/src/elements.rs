//! The elements of a List or a Vector, one at a time.

use crate::{List, Value, Vector};

/// What is left of a List or a Vector that is being walked, a Vector from a
/// position on. A resumable walk holds one between two steps.
#[derive(Clone)]
pub enum Elements {
    List(List),
    Vector(Vector, usize),
}

impl Elements {
    /// `None` for a value that is neither.
    pub fn of(value: &Value) -> Option<Elements> {
        match value {
            Value::List(xs) => Some(Elements::List(xs.clone())),
            Value::Vector(xs) => Some(Elements::Vector(xs.clone(), 0)),
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Elements::List(xs) => xs.len(),
            Elements::Vector(xs, at) => xs.len() - at,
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
            Elements::Vector(xs, at) => {
                let first = xs.get(*at)?.clone();
                *at += 1;
                Some(first)
            }
        }
    }
}
