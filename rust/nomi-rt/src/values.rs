//! A few values in order, kept where their holder is.

use std::fmt;
use std::ops::{Deref, DerefMut};

use crate::Value;

/// The captures of a function, the operands of a sequence or an intrinsic, or
/// the values that a record is made from. Most have four values or fewer, and
/// those take no memory of their own.
#[derive(Clone, Default)]
pub enum Values {
    #[default]
    None,
    One([Value; 1]),
    Two([Value; 2]),
    Three([Value; 3]),
    Four([Value; 4]),
    /// More than four.
    Many(Vec<Value>),
}

impl Values {
    /// The `len` values that `next` answers, asked for in order.
    #[inline(always)]
    pub fn build<E>(
        len: usize,
        mut next: impl FnMut(usize) -> Result<Value, E>,
    ) -> Result<Values, E> {
        Ok(match len {
            0 => Values::None,
            1 => Values::One([next(0)?]),
            2 => Values::Two([next(0)?, next(1)?]),
            3 => Values::Three([next(0)?, next(1)?, next(2)?]),
            4 => Values::Four([next(0)?, next(1)?, next(2)?, next(3)?]),
            _ => Values::Many((0..len).map(next).collect::<Result<_, E>>()?),
        })
    }

    /// Gives `take` each value, in order.
    #[inline(always)]
    pub fn each(self, mut take: impl FnMut(Value)) {
        match self {
            Values::None => {}
            Values::One(values) => values.into_iter().for_each(take),
            Values::Two([a, b]) => {
                take(a);
                take(b);
            }
            Values::Three([a, b, c]) => {
                take(a);
                take(b);
                take(c);
            }
            Values::Four([a, b, c, d]) => {
                take(a);
                take(b);
                take(c);
                take(d);
            }
            Values::Many(values) => values.into_iter().for_each(take),
        }
    }

    pub fn into_vec(self) -> Vec<Value> {
        match self {
            Values::Many(values) => values,
            few => few.into_iter().collect(),
        }
    }
}

impl Deref for Values {
    type Target = [Value];

    #[inline(always)]
    fn deref(&self) -> &[Value] {
        match self {
            Values::None => &[],
            Values::One(values) => values,
            Values::Two(values) => values,
            Values::Three(values) => values,
            Values::Four(values) => values,
            Values::Many(values) => values,
        }
    }
}

impl DerefMut for Values {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [Value] {
        match self {
            Values::None => &mut [],
            Values::One(values) => values,
            Values::Two(values) => values,
            Values::Three(values) => values,
            Values::Four(values) => values,
            Values::Many(values) => values,
        }
    }
}

impl fmt::Debug for Values {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.deref().fmt(f)
    }
}

impl From<Vec<Value>> for Values {
    fn from(values: Vec<Value>) -> Values {
        match values.len() {
            0..=4 => gathered(values.len(), values),
            _ => Values::Many(values),
        }
    }
}

impl<const N: usize> From<[Value; N]> for Values {
    #[inline(always)]
    fn from(values: [Value; N]) -> Values {
        gathered(N, values)
    }
}

impl FromIterator<Value> for Values {
    fn from_iter<I: IntoIterator<Item = Value>>(values: I) -> Values {
        values.into_iter().collect::<Vec<_>>().into()
    }
}

#[inline(always)]
fn gathered(len: usize, values: impl IntoIterator<Item = Value>) -> Values {
    let mut values = values.into_iter();
    let next = |_| Ok::<_, std::convert::Infallible>(values.next().unwrap_or_default());
    match Values::build(len, next) {
        Ok(values) => values,
        Err(never) => match never {},
    }
}

/// The values, when there are `N`, and else all of them back.
impl<const N: usize> TryFrom<Values> for [Value; N] {
    type Error = Values;

    #[inline(always)]
    fn try_from(mut values: Values) -> Result<[Value; N], Values> {
        match <&mut [Value; N]>::try_from(&mut *values) {
            Ok(all) => Ok(all.each_mut().map(std::mem::take)),
            Err(_) => Err(values),
        }
    }
}

impl IntoIterator for Values {
    type Item = Value;
    type IntoIter = ValuesIter;

    #[inline(always)]
    fn into_iter(self) -> ValuesIter {
        let left = 0..self.len();
        ValuesIter { values: self, left }
    }
}

/// Moves the values out, one at a time.
pub struct ValuesIter {
    values: Values,
    /// The places of those it still has.
    left: std::ops::Range<usize>,
}

impl ValuesIter {
    #[inline(always)]
    fn take(&mut self, at: usize) -> Option<Value> {
        self.values.get_mut(at).map(std::mem::take)
    }
}

impl Iterator for ValuesIter {
    type Item = Value;

    #[inline(always)]
    fn next(&mut self) -> Option<Value> {
        let at = self.left.next()?;
        self.take(at)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.left.size_hint()
    }
}

impl DoubleEndedIterator for ValuesIter {
    #[inline(always)]
    fn next_back(&mut self) -> Option<Value> {
        let at = self.left.next_back()?;
        self.take(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(n: i64) -> Vec<Value> {
        (0..n).map(|i| Value::Int(i.into())).collect()
    }

    fn shown(values: impl IntoIterator<Item = Value>) -> String {
        format!("{:?}", values.into_iter().collect::<Vec<_>>())
    }

    #[test]
    fn any_number_of_values_stays_in_order() {
        for n in 0..7 {
            let values = Values::from(ints(n));
            assert_eq!(matches!(values, Values::Many(_)), n > 4);
            assert_eq!(format!("{:?}", &*values), shown(ints(n)));
            assert_eq!(shown(values.clone()), shown(ints(n)));
            assert_eq!(shown(values.clone().into_vec()), shown(ints(n)));
            let mut each = Vec::new();
            values.clone().each(|value| each.push(value));
            assert_eq!(shown(each), shown(ints(n)));
            let back = shown(values.into_iter().rev());
            assert_eq!(back, shown(ints(n).into_iter().rev()));
        }
        let [a, b, c] = [1i64, 2, 3].map(|n| Value::Int(n.into()));
        assert_eq!(shown(Values::from([a, b, c])), "[1, 2, 3]");
    }

    #[test]
    fn an_array_takes_only_as_many_values_as_it_has() {
        for n in 0..6 {
            match <[Value; 2]>::try_from(Values::from(ints(n))) {
                Ok(pair) => assert_eq!((n, shown(pair)), (2, "[0, 1]".to_owned())),
                Err(values) => assert_eq!(shown(values), shown(ints(n))),
            }
        }
    }

    #[test]
    fn a_failure_while_building_is_the_answer() {
        for len in 1..6 {
            let next = |at| match at + 1 == len {
                true => Err(at),
                false => Ok(Value::Unit),
            };
            assert_eq!(Values::build(len, next).err(), Some(len - 1));
        }
    }

    #[test]
    fn four_values_take_no_word_more() {
        assert_eq!(size_of::<Values>(), 4 * size_of::<Value>());
    }
}
