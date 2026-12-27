//! A stable sort whose comparator is the program's.

use std::ops::Range;

use nomi_rt::{Halt, Step, Value};

use crate::collections::ordering;
use crate::function;
use crate::scope::Callee;

/// How two elements are compared.
pub(crate) struct Order {
    /// Answers what is compared of an element, or `None` for the element.
    pub(crate) key: Option<Value>,
    pub(crate) compare: Value,
    /// Asks about each pair the other way round.
    pub(crate) descending: bool,
}

/// One sort in progress: merges runs of one element into runs of two, those
/// into runs of four, and so on. Of two equal elements the earlier goes
/// first.
pub(crate) struct Sorting {
    order: Order,
    items: Vec<Value>,
    /// The positions of the elements, each `width` of them in order.
    runs: Vec<usize>,
    width: usize,
    /// The runs this pass has merged.
    merged: Vec<usize>,
    /// What is left of the two runs being merged, as positions in `runs`.
    left: Range<usize>,
    right: Range<usize>,
    /// The elements being compared, whose keys are still to ask for, and the
    /// keys, the first pair member first.
    unkeyed: Vec<Value>,
    keys: Vec<Value>,
}

impl Sorting {
    pub(crate) fn new(items: Vec<Value>, order: Order) -> Sorting {
        Sorting {
            order,
            runs: (0..items.len()).collect(),
            items,
            width: 1,
            merged: Vec::new(),
            left: 0..0,
            right: 0..0,
            unkeyed: Vec::new(),
            keys: Vec::new(),
        }
    }

    /// Goes on until the elements are in order or a function must run.
    /// `answer` is what the function it asked for answered.
    pub(crate) fn step(&mut self, answer: Option<Value>) -> Result<Step<Vec<Value>, Callee>, Halt> {
        if let Some(answer) = answer {
            if self.keys.len() < 2 {
                self.keys.push(answer);
                return self.compare();
            }
            self.keys.clear();
            let run = match ordering(&answer)?.is_lt() {
                true => &mut self.right,
                false => &mut self.left,
            };
            let first = run.next().and_then(|at| self.runs.get(at));
            self.merged.extend(first);
        }
        let len = self.items.len();
        while self.width < len {
            if !self.left.is_empty() && !self.right.is_empty() {
                let first = |run: &Range<usize>| {
                    let at = self.runs.get(run.start)?;
                    self.items.get(*at).cloned()
                };
                // The later one is asked whether it goes before the earlier.
                let pair = [first(&self.right), first(&self.left)];
                let mut pair: Vec<Value> = pair.into_iter().flatten().collect();
                if self.order.descending {
                    pair.reverse();
                }
                match self.order.key {
                    Some(_) => {
                        pair.reverse();
                        self.unkeyed = pair;
                    }
                    None => self.keys = pair,
                }
                return self.compare();
            }
            for run in [&self.left, &self.right] {
                let rest = self.runs.get(run.clone()).unwrap_or_default();
                self.merged.extend(rest);
            }
            let mut at = self.merged.len();
            if at == len {
                self.runs = std::mem::take(&mut self.merged);
                self.width *= 2;
                at = 0;
            }
            let middle = len.min(at + self.width);
            self.left = at..middle;
            self.right = middle..len.min(middle + self.width);
        }
        let sorted = self.runs.iter().map(|&at| self.items[at].clone());
        Ok(Step::Done(sorted.collect()))
    }

    /// Asks for the next key, or for the comparison of the two.
    fn compare(&mut self) -> Result<Step<Vec<Value>, Callee>, Halt> {
        let (callee, args) = match (self.unkeyed.pop(), &self.order.key) {
            (Some(item), Some(key)) => function::call(key, vec![item])?,
            _ => function::call(&self.order.compare, self.keys.clone())?,
        };
        Ok(Step::Call(callee, args))
    }
}
