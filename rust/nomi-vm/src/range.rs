//! The operations of std's Range (internal/vm/rangehosts.go).

use std::cmp::Ordering;

use nomi_num::Int;
use nomi_rt::{Halt, Step, Value, OPTION, RANGE};

use crate::collections::ordering;
use crate::function::ask;
use crate::native::{Cx, Native, Next};
use crate::parts::whole_payload;

pub(crate) struct Range {
    pub(crate) start: Value,
    pub(crate) stop: Option<Value>,
    inclusive: bool,
}

impl Range {
    pub(crate) fn of(value: &Value) -> Result<Range, Halt> {
        let read = || {
            let record = value.as_struct(RANGE)?;
            Some(Range {
                start: record.field_named("start")?.clone(),
                stop: option(record.field_named("stop")?)?,
                inclusive: record.field_named("inclusive")?.as_bool()?,
            })
        };
        read().ok_or_else(|| Halt::malformed(format!("{value:?} where a Range belongs")))
    }

    /// Whether it holds the end it has.
    pub(crate) fn holds_stop(&self) -> bool {
        self.stop.is_some() && self.inclusive
    }

    /// Whether a value that stands so to the end is inside.
    fn before_stop(&self, order: Ordering) -> bool {
        order.is_lt() || self.inclusive && order.is_eq()
    }

    /// `Range.containsFloat`, by Float's own comparisons, where a NaN is
    /// inside no range.
    pub(crate) fn holds_float(&self, n: f64) -> Option<bool> {
        let Value::Float(start) = self.start else {
            return None;
        };
        let below = match self.stop {
            None => true,
            Some(Value::Float(stop)) => {
                let order = n.partial_cmp(&stop);
                order.is_some_and(|order| self.before_stop(order))
            }
            Some(_) => return None,
        };
        Some(n >= start && below)
    }
}

/// What an Option holds, or `None` for a value that is no Option.
fn option(value: &Value) -> Option<Option<Value>> {
    let record = value.as_variant()?;
    match record.variant_of(OPTION)? {
        "Some" => Some(Some(whole_payload(record)?)),
        _ => Some(None),
    }
}

/// `Range.contains?` by a comparator.
pub(crate) struct Holds {
    pub(crate) range: Range,
    pub(crate) sought: Value,
    pub(crate) comparator: Value,
    /// The start has answered.
    pub(crate) started: bool,
}

impl Native for Holds {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let against = |end: &Value| ask(&self.comparator, vec![self.sought.clone(), end.clone()]);
        let Some(answer) = answer else {
            return against(&self.range.start);
        };
        let order = ordering(&answer)?;
        if self.started {
            let inside = self.range.before_stop(order);
            return Ok(Step::Done(Value::Bool(inside)));
        }
        match &self.range.stop {
            _ if order.is_lt() => Ok(Step::Done(Value::Bool(false))),
            None => Ok(Step::Done(Value::Bool(true))),
            Some(stop) => {
                let next = against(stop);
                self.started = true;
                next
            }
        }
    }
}

/// `Range.known_count`: how many elements it has, as an Option.
pub(crate) struct Count {
    pub(crate) range: Range,
    pub(crate) comparator: Value,
    /// Answers how many steps are between two elements, as an Option.
    pub(crate) distance: Value,
    /// The comparator has answered.
    pub(crate) compared: bool,
}

impl Native for Count {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let prelude = &cx.program.prelude;
        let Some(stop) = &self.range.stop else {
            return Ok(Step::Done(prelude.option(None)));
        };
        let ends = vec![self.range.start.clone(), stop.clone()];
        let count = match answer {
            None => return ask(&self.comparator, ends),
            Some(answer) if !self.compared => {
                if !ordering(&answer)?.is_gt() {
                    self.compared = true;
                    return ask(&self.distance, ends);
                }
                Some(Int::ZERO)
            }
            Some(answer) => match option(&answer) {
                Some(None) => None,
                Some(Some(Value::Int(n))) if self.range.inclusive => Some(&n + &Int::ONE),
                Some(Some(Value::Int(n))) => Some(n),
                _ => {
                    let what = format!("a range's distance answered {answer:?}");
                    return Err(Halt::malformed(what));
                }
            },
        };
        Ok(Step::Done(prelude.option(count.map(Value::Int))))
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, SymbolId, Temp};

    use super::*;
    use crate::testing::{Body, Build};

    /// A program with a function that orders two Ints.
    fn comparing() -> (Build, SymbolId) {
        let mut b = Build::new();
        let compare = b.symbol("compare");
        b.func(compare, 2, false, |f| {
            let order = f.order(Temp(1), Temp(2));
            f.ret(order);
        });
        (b, compare)
    }

    /// `2..5`, `2..=5` and `2..`.
    fn ranges(f: &mut Body<'_>) -> [Temp; 3] {
        let (two, five) = (f.int(2), f.int(5));
        [
            f.range(two, five, false),
            f.range(two, five, true),
            f.range(two, Temp::NONE, false),
        ]
    }

    #[test]
    fn a_range_holds_what_its_ends_say() {
        let (b, compare) = comparing();
        let out = b.printed(|f| {
            let compare = f.function(compare, false, &[]);
            for range in ranges(f) {
                let held = [1, 2, 4, 5, 6].map(|n| {
                    let n = f.int(n);
                    f.intrinsic("Range.contains?", &[range, n, compare])
                });
                let held = f.list(&held);
                f.show(held);
                for name in ["start", "stop", "inclusive?", "bounded?"] {
                    let part = f.intrinsic(&format!("Range.{name}"), &[range]);
                    f.show(part);
                }
            }
        });
        let want = [
            "[False, True, True, False, False]",
            "2",
            "Some(5)",
            "False",
            "True",
            "[False, True, True, True, False]",
            "2",
            "Some(5)",
            "True",
            "True",
            "[False, True, True, True, True]",
            "2",
            "None",
            "False",
            "False",
        ];
        assert_eq!(out.lines().collect::<Vec<_>>(), want);
    }

    #[test]
    fn a_range_counts_the_steps_between_its_ends() {
        let (mut b, compare) = comparing();
        let [between, unknown] = ["between", "unknown"].map(|n| b.symbol(n));
        b.func(between, 2, false, |f| {
            let steps = f.arith(ArithOp::Sub, Temp(2), Temp(1));
            let one = f.list(&[steps]);
            let some = f.intrinsic("List.first", &[one]);
            f.ret(some);
        });
        b.func(unknown, 2, false, |f| {
            let none = f.list(&[]);
            let none = f.intrinsic("List.first", &[none]);
            f.ret(none);
        });
        let out = b.printed(|f| {
            let compare = f.function(compare, false, &[]);
            let distances = [between, unknown].map(|sym| f.function(sym, false, &[]));
            let (five, two) = (f.int(5), f.int(2));
            let [half_open, inclusive, endless] = ranges(f);
            let backward = f.range(five, two, true);
            for range in [half_open, inclusive, endless, backward] {
                let counts = distances
                    .map(|steps| f.intrinsic("Range.known_count", &[range, compare, steps]));
                let counts = f.list(&counts);
                f.show(counts);
            }
        });
        let want = [
            "[Some(3), None]",
            "[Some(4), None]",
            "[None, None]",
            "[Some(0), Some(0)]",
        ];
        assert_eq!(out.lines().collect::<Vec<_>>(), want);
    }

    #[test]
    fn a_float_range_holds_no_nan() {
        let range = |stop: Option<f64>, inclusive| Range {
            start: Value::Float(1.0),
            stop: stop.map(Value::Float),
            inclusive,
        };
        assert_eq!(range(Some(2.0), true).holds_float(2.0), Some(true));
        assert_eq!(range(Some(2.0), false).holds_float(2.0), Some(false));
        assert_eq!(range(None, false).holds_float(f64::INFINITY), Some(true));
        assert_eq!(range(None, false).holds_float(f64::NAN), Some(false));
        assert_eq!(range(Some(f64::NAN), true).holds_float(1.5), Some(false));
    }
}
