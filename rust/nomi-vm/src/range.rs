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

    /// The Ints from `start` on.
    pub(crate) fn from(start: Value) -> Range {
        Range {
            start,
            stop: None,
            inclusive: false,
        }
    }

    /// How many elements a range over Codepoint has, which are the scalar
    /// values between its ends (rt/codepointrange.go).
    pub(crate) fn codepoints(&self) -> Option<Int> {
        let (start, stop) = (codepoint(&self.start)?, codepoint(self.stop.as_ref()?)?);
        if start > stop {
            return Some(Int::ZERO);
        }
        let surrogates = match start < 0xD800 && stop >= 0xE000 {
            true => 0x800,
            false => 0,
        };
        Some(self.with_stop((stop - start - surrogates).into()))
    }

    /// How many elements a range over Int has.
    pub(crate) fn ints(&self) -> Option<Int> {
        let (Value::Int(start), Some(Value::Int(stop))) = (&self.start, &self.stop) else {
            return None;
        };
        if start > stop {
            return Some(Int::ZERO);
        }
        Some(self.with_stop(stop - start))
    }

    /// The count of a range whose ends are `distance` steps apart.
    fn with_stop(&self, distance: Int) -> Int {
        match self.inclusive {
            true => &distance + &Int::ONE,
            false => distance,
        }
    }

    /// Whether a value that stands so to the end is inside.
    pub(crate) fn before_stop(&self, order: Ordering) -> bool {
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

/// The scalar value of a Codepoint.
pub(crate) fn codepoint(value: &Value) -> Option<i64> {
    match value.as_record()?.fields() {
        [Value::Int(code)] => code.as_i64(),
        _ => None,
    }
}

/// What an Option holds, or `None` for a value that is no Option.
pub(crate) fn option(value: &Value) -> Option<Option<Value>> {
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
                Some(Some(Value::Int(n))) => Some(self.range.with_stop(n)),
                _ => {
                    let what = format!("a range's distance answered {answer:?}");
                    return Err(Halt::malformed(what));
                }
            },
        };
        Ok(Step::Done(prelude.option(count.map(Value::Int))))
    }
}

/// What a walk along a range comes to.
pub(crate) enum Along {
    /// This function answers these arguments first.
    Ask(Value, Vec<Value>),
    Element(Value),
    /// The last element there is.
    Last(Value),
    Over,
}

/// The walk from a range's start to its end by its element's `next`.
pub(crate) struct Walk {
    /// What is left of the range.
    range: Range,
    compare: Value,
    next: Value,
    /// The element is inside the range.
    inside: bool,
}

impl Walk {
    pub(crate) fn new(range: Range, compare: Value, next: Value) -> Walk {
        Walk {
            range,
            compare,
            next,
            inside: false,
        }
    }

    /// Goes on to the next element. `answer` is what the function it asked
    /// for answered. The element after is asked for before the element is
    /// given.
    pub(crate) fn step(&mut self, answer: Option<Value>) -> Result<Along, Halt> {
        let current = self.range.start.clone();
        let next = |walk: &Walk| Ok(Along::Ask(walk.next.clone(), vec![current.clone()]));
        let Some(answer) = answer else {
            self.inside = self.range.stop.is_none();
            return match &self.range.stop {
                Some(stop) => {
                    let ends = vec![current, stop.clone()];
                    Ok(Along::Ask(self.compare.clone(), ends))
                }
                None => next(self),
            };
        };
        if !self.inside {
            self.inside = self.range.before_stop(ordering(&answer)?);
            return match self.inside {
                true => next(self),
                false => Ok(Along::Over),
            };
        }
        Ok(match successor(&answer)? {
            Some(after) => {
                self.range.start = after;
                Along::Element(current)
            }
            None => Along::Last(current),
        })
    }
}

/// What a function that goes from an element to the next answered, which is
/// `None` after the last there can be.
fn successor(answer: &Value) -> Result<Option<Value>, Halt> {
    let wrong = || Halt::malformed(format!("a range's successor answered {answer:?}"));
    option(answer).ok_or_else(wrong)
}

/// The walk of `Range.step_by`, which goes the way its first step goes.
pub(crate) struct Steps {
    range: Range,
    by: Value,
    compare: Value,
    step: Value,
    /// It goes down. `None` before the first step has said.
    down: Option<bool>,
    /// The element after the current one, or its absence, once the step has
    /// answered.
    after: Option<Option<Value>>,
    asked: Asked,
}

/// What [`Steps`] waits for.
#[derive(Clone, Copy)]
enum Asked {
    Nothing,
    /// How the first step moves.
    Way,
    /// How the element stands to the end.
    End,
    Step,
    /// Whether the step moves.
    Moves,
}

impl Steps {
    pub(crate) fn new(range: Range, by: Value, compare: Value, step: Value) -> Steps {
        Steps {
            range,
            by,
            compare,
            step,
            down: None,
            after: None,
            asked: Asked::Nothing,
        }
    }

    fn compare(&mut self, asked: Asked, other: Value, first: bool) -> Along {
        self.asked = asked;
        let current = self.range.start.clone();
        let ends = match first {
            true => vec![current, other],
            false => vec![other, current],
        };
        Along::Ask(self.compare.clone(), ends)
    }

    fn take_step(&mut self) -> Along {
        self.asked = Asked::Step;
        let current = self.range.start.clone();
        Along::Ask(self.step.clone(), vec![current, self.by.clone()])
    }

    /// Goes on to the next element, as [`Walk::step`] does.
    pub(crate) fn step(&mut self, answer: Option<Value>) -> Result<Along, Halt> {
        let Some(answer) = answer else {
            return Ok(match self.down {
                None => self.take_step(),
                Some(_) => self.end(),
            });
        };
        Ok(match self.asked {
            Asked::Nothing => return Err(Halt::malformed("an answer no step waits for")),
            Asked::Step => {
                let after = successor(&answer)?;
                self.after = Some(after.clone());
                match (after, self.down) {
                    (Some(after), None) => self.compare(Asked::Way, after, false),
                    (None, None) => {
                        self.down = Some(false);
                        self.end()
                    }
                    (_, Some(_)) => self.stepped(),
                }
            }
            Asked::Way => {
                self.down = Some(ordering(&answer)?.is_lt());
                self.end()
            }
            Asked::End => {
                let order = ordering(&answer)?;
                let order = match self.down {
                    Some(true) => order.reverse(),
                    _ => order,
                };
                match self.range.before_stop(order) {
                    true => self.stepped(),
                    false => Along::Over,
                }
            }
            Asked::Moves if ordering(&answer)?.is_eq() => Along::Over,
            Asked::Moves => match self.after.take().flatten() {
                Some(after) => Along::Element(std::mem::replace(&mut self.range.start, after)),
                None => Along::Over,
            },
        })
    }

    /// Asks how the element stands to the end, where there is one.
    fn end(&mut self) -> Along {
        match self.range.stop.clone() {
            Some(stop) => self.compare(Asked::End, stop, true),
            None => self.stepped(),
        }
    }

    /// Takes the step from an element that is inside the range, once.
    fn stepped(&mut self) -> Along {
        match self.after.clone() {
            None => self.take_step(),
            Some(None) => Along::Last(self.range.start.clone()),
            Some(Some(after)) => self.compare(Asked::Moves, after, false),
        }
    }
}

/// Whether one step from `start` moves, so that steps without an end never
/// end.
pub(crate) struct Moves {
    pub(crate) start: Value,
    pub(crate) by: Value,
    pub(crate) compare: Value,
    pub(crate) step: Value,
    /// The step has answered.
    pub(crate) stepped: bool,
}

impl Native for Moves {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let Some(answer) = answer else {
            return ask(&self.step, vec![self.start.clone(), self.by.clone()]);
        };
        let moves = match self.stepped {
            true => !ordering(&answer)?.is_eq(),
            false => match successor(&answer)? {
                Some(after) => {
                    self.stepped = true;
                    return ask(&self.compare, vec![after, self.start.clone()]);
                }
                None => false,
            },
        };
        Ok(Step::Done(Value::Bool(moves)))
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
