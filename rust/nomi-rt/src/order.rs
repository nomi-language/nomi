//! Ordering of the values the language orders itself.

use std::cmp::Ordering;

use crate::prelude::ORDERING;
use crate::Value;

/// How `a` stands to `b`, for two Ints, two Floats or two Bools, where False
/// is before True. `None` for a pair with no order, a NaN's among them, and
/// for any other values.
///
/// Every other type is ordered by its `Comparable` impl, whose answer
/// [`rank`] reads.
#[inline]
pub fn order(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
        (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

/// The order a value of std's `Ordering` names.
pub fn rank(value: &Value) -> Option<Ordering> {
    match value.as_variant()?.variant_of(ORDERING)? {
        "Less" => Some(Ordering::Less),
        "Equal" => Some(Ordering::Equal),
        "Greater" => Some(Ordering::Greater),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_has_no_order() {
        let nan = Value::Float(f64::NAN);
        assert_eq!(order(&nan, &nan), None);
        assert_eq!(
            order(&Value::Float(-0.0), &Value::Float(0.0)),
            Some(Ordering::Equal)
        );
        assert_eq!(
            order(&Value::Bool(false), &Value::Bool(true)),
            Some(Ordering::Less)
        );
        assert_eq!(order(&Value::Unit, &Value::Unit), None);
    }
}
