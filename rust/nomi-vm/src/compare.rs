//! Comparison (`compareInstr` in internal/vm/assert.go) and the program's
//! own `Equatable` impls (internal/vm/keys.go).

use std::cmp::Ordering;

use nomi_image::{Compare, CompareOp, FuncId, ValShape};
use nomi_rt::{order, rank, EqualHooks, Equality, Halt, List, Record, RecordKind, Step, Value};

use crate::frame::Temps;
use crate::native::{Answer, Cx, Native};
use crate::program::{impl_of, Program};

pub(crate) fn run(cx: &mut Cx<'_>, c: &Compare, temps: Temps<'_>) -> Result<Answer, Halt> {
    let a = temps.get(c.lhs)?;
    if c.rank {
        let rank = rank(a).ok_or_else(|| Halt::malformed(format!("{a:?} is no Ordering")))?;
        return Ok(Answer::Value(Value::Bool(holds(c.op, Some(rank)))));
    }
    let b = temps.get(c.rhs)?;
    if !(fits(c.shape, a) && fits(c.shape, b)) {
        let shape = c.shape;
        return Err(Halt::malformed(format!(
            "{shape:?} compare of {a:?} and {b:?}"
        )));
    }
    match (c.op, c.shape) {
        (CompareOp::Eq | CompareOp::Ne, _) => cx.start(Comparing {
            walk: Equality::new(a.clone(), b.clone()),
            negated: c.op == CompareOp::Ne,
        }),
        (_, ValShape::Int | ValShape::Float | ValShape::Bool) => {
            Ok(Answer::Value(Value::Bool(holds(c.op, order(a, b)))))
        }
        (op, shape) => Err(Halt::malformed(format!("{op:?} of two {shape:?}s"))),
    }
}

/// Whether a value can be an operand of a comparison of this shape.
fn fits(shape: ValShape, value: &Value) -> bool {
    match shape {
        ValShape::Iface => true,
        ValShape::Container => {
            matches!(value, Value::List(_) | Value::Byte(_) | Value::Bytes(_))
        }
        ValShape::Decimal => matches!(value, Value::Decimal(_)),
        ValShape::Int => matches!(value, Value::Int(_)),
        ValShape::Float => matches!(value, Value::Float(_)),
        ValShape::Bool => matches!(value, Value::Bool(_)),
        ValShape::String => matches!(value, Value::String(_)),
        ValShape::Variant => matches!(value, Value::Record(_)),
        ValShape::Struct => value
            .as_record()
            .is_some_and(|r| matches!(r.desc().kind, RecordKind::Struct | RecordKind::Anon)),
        ValShape::Unknown
        | ValShape::Unit
        | ValShape::Tuple
        | ValShape::Distinct
        | ValShape::Func => false,
    }
}

/// Whether `op` holds of two values that stand so, or have no order.
fn holds(op: CompareOp, order: Option<Ordering>) -> bool {
    match op {
        CompareOp::Eq => order == Some(Ordering::Equal),
        CompareOp::Ne => order != Some(Ordering::Equal),
        CompareOp::Lt => order.is_some_and(Ordering::is_lt),
        CompareOp::Le => order.is_some_and(Ordering::is_le),
        CompareOp::Gt => order.is_some_and(Ordering::is_gt),
        CompareOp::Ge => order.is_some_and(Ordering::is_ge),
    }
}

impl EqualHooks for Program {
    type Body = FuncId;

    fn equal_body(&self, record: &Record) -> Result<Option<FuncId>, Halt> {
        let sym = impl_of(&self.equates, record);
        sym.map(|sym| self.resolve(sym)).transpose()
    }
}

/// What an `Equatable` impl answered.
fn verdict(answer: Option<Value>) -> Result<Option<bool>, Halt> {
    let bool = |value: Value| {
        let wrong = || Halt::malformed(format!("an Equatable impl answered {value:?}"));
        value.as_bool().ok_or_else(wrong)
    };
    answer.map(bool).transpose()
}

/// `==` and `!=`.
struct Comparing {
    walk: Equality,
    negated: bool,
}

impl Native for Comparing {
    fn resume(
        &mut self,
        cx: &mut Cx<'_>,
        answer: Option<Value>,
    ) -> Result<Step<Value, FuncId>, Halt> {
        Ok(match self.walk.step(cx.program, verdict(answer)?)? {
            Step::Done(equal) => Step::Done(Value::Bool(equal != self.negated)),
            Step::Call(func, args) => Step::Call(func, args),
        })
    }
}

/// `List.contains?`: whether an element equals `sought`.
pub(crate) struct Contains {
    /// The elements after the one being compared.
    rest: List,
    sought: Value,
    walk: Option<Equality>,
}

impl Contains {
    pub(crate) fn new(list: List, sought: Value) -> Contains {
        Contains {
            rest: list,
            sought,
            walk: None,
        }
    }
}

impl Native for Contains {
    fn resume(
        &mut self,
        cx: &mut Cx<'_>,
        answer: Option<Value>,
    ) -> Result<Step<Value, FuncId>, Halt> {
        let mut answer = verdict(answer)?;
        loop {
            if let Some(walk) = &mut self.walk {
                match walk.step(cx.program, answer.take())? {
                    Step::Done(true) => return Ok(Step::Done(Value::Bool(true))),
                    Step::Done(false) => self.walk = None,
                    Step::Call(func, args) => return Ok(Step::Call(func, args)),
                }
            }
            let (Some(next), Some(rest)) = (self.rest.first(), self.rest.rest()) else {
                return Ok(Step::Done(Value::Bool(false)));
            };
            self.walk = Some(Equality::new(next.clone(), self.sought.clone()));
            self.rest = rest.clone();
        }
    }
}
