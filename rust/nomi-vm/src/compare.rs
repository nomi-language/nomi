//! Comparison (`compareInstr` in internal/vm/assert.go) and the program's
//! own `Equatable` and `Hashable` impls (internal/vm/keys.go).

use std::cmp::Ordering;

use nomi_image::{Compare, CompareOp, FuncId, ValShape};
use nomi_rt::{
    equal_scalars, order, rank, Equality, Halt, KeyHooks, Record, RecordKind, Step, Value, RANGE,
    SET,
};

use crate::frame::Temps;
use crate::native::{Answer, Cx, Native, Next};
use crate::program::{impl_of, Impls, Program};

#[inline]
pub(crate) fn run(cx: &mut Cx<'_>, c: &Compare, temps: &Temps<'_>) -> Result<Answer, Halt> {
    if let Some(holds) = decide(c, temps)? {
        return Ok(Answer::Value(Value::Bool(holds)));
    }
    let (a, b) = (temps.get(c.lhs)?.clone(), temps.get(c.rhs)?.clone());
    cx.start(Comparing::new(a, b, c.op == CompareOp::Ne))
}

/// Whether [`decide`] always has the answer, by the shape of what is
/// compared.
pub(crate) fn is_settled(c: &Compare) -> bool {
    let scalar = matches!(
        c.shape,
        ValShape::Int | ValShape::Float | ValShape::Bool | ValShape::String
    );
    c.rank || scalar
}

/// Whether the comparison holds, or `None` when only a walk of the two
/// values can tell.
#[inline(always)]
pub(crate) fn decide(c: &Compare, temps: &Temps<'_>) -> Result<Option<bool>, Halt> {
    let a = temps.get(c.lhs)?;
    if c.rank {
        let rank = rank(a).ok_or_else(|| Halt::malformed(format!("{a:?} is no Ordering")))?;
        return Ok(Some(holds(c.op, Some(rank))));
    }
    let b = temps.get(c.rhs)?;
    if let (Value::Int(a), Value::Int(b), ValShape::Int) = (a, b, c.shape) {
        if let (Some(a), Some(b)) = (a.as_i64(), b.as_i64()) {
            return Ok(Some(holds(c.op, Some(a.cmp(&b)))));
        }
    }
    if !(fits(c.shape, a) && fits(c.shape, b)) {
        let shape = c.shape;
        return Err(Halt::malformed(format!(
            "{shape:?} compare of {a:?} and {b:?}"
        )));
    }
    match (c.op, c.shape) {
        (CompareOp::Eq, _) => Ok(equal_scalars(a, b)),
        (CompareOp::Ne, _) => Ok(equal_scalars(a, b).map(|equal| !equal)),
        (_, ValShape::Int | ValShape::Float | ValShape::Bool) => Ok(Some(holds(c.op, order(a, b)))),
        (op, shape) => Err(Halt::malformed(format!("{op:?} of two {shape:?}s"))),
    }
}

/// Whether a value can be an operand of a comparison of this shape.
#[inline(always)]
fn fits(shape: ValShape, value: &Value) -> bool {
    match shape {
        ValShape::Iface => true,
        ValShape::Container => is_container(value),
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

fn is_container(value: &Value) -> bool {
    let std = |name| value.as_struct(name).is_some();
    // A handle that is a value: a Regex, a Dynamic.
    let keyed = matches!(value, Value::Handle(handle) if handle.key().is_some());
    matches!(
        value,
        Value::List(_) | Value::Vector(_) | Value::Map(_) | Value::Byte(_) | Value::Bytes(_)
    ) || keyed
        || std(SET)
        || std(RANGE)
}

/// Whether `op` holds of two values that stand so, or have no order.
#[inline(always)]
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

impl KeyHooks for Program {
    type Body = FuncId;

    fn equal_body(&self, record: &Record) -> Result<Option<FuncId>, Halt> {
        body(self, &self.equates, record)
    }

    fn hash_body(&self, record: &Record) -> Result<Option<FuncId>, Halt> {
        body(self, &self.hashes, record)
    }
}

fn body(program: &Program, impls: &Impls, record: &Record) -> Result<Option<FuncId>, Halt> {
    let sym = impl_of(impls, record);
    sym.map(|sym| program.resolve(sym)).transpose()
}

/// `==` and `!=`.
pub(crate) struct Comparing {
    walk: Equality,
    negated: bool,
}

impl Comparing {
    pub(crate) fn new(a: Value, b: Value, negated: bool) -> Comparing {
        let walk = Equality::new(a, b);
        Comparing { walk, negated }
    }
}

impl Native for Comparing {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        Ok(match self.walk.step(cx.program, answer)? {
            Step::Done(equal) => Step::Done(Value::Bool(equal != self.negated)),
            Step::Call(func, args) => Step::Call(func.into(), args),
        })
    }
}
