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
