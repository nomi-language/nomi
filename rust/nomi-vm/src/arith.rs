//! Arithmetic (`arith` in internal/vm/vm.go).
//!
//! A fault here names no line. It takes the line of the instruction it arose
//! at as it leaves the frame.

use nomi_image::{Arith, ArithOp, Domain, Overflow, Temp};
use nomi_num::{float, Decimal, Int};
use nomi_rt::{Halt, Shared, Value};

use crate::frame::Temps;

/// The operation, when it is one that two operands in their cells answer.
#[derive(Clone, Copy)]
pub(crate) enum Quick {
    IntAdd,
    IntSub,
    IntMul,
    IntDiv,
    IntRem,
    FloatAdd,
    FloatSub,
    FloatMul,
    FloatDiv,
    /// It is another, which [`run`] does.
    None,
}

impl Quick {
    pub(crate) fn of(arith: &Arith) -> Quick {
        match (arith.dom, arith.op) {
            (Domain::Int, ArithOp::Add) => Quick::IntAdd,
            (Domain::Int, ArithOp::Sub) => Quick::IntSub,
            (Domain::Int, ArithOp::Mul) => Quick::IntMul,
            (Domain::Int, ArithOp::Div) => Quick::IntDiv,
            (Domain::Int, ArithOp::Rem) => Quick::IntRem,
            (Domain::Float, ArithOp::Add) => Quick::FloatAdd,
            (Domain::Float, ArithOp::Sub) => Quick::FloatSub,
            (Domain::Float, ArithOp::Mul) => Quick::FloatMul,
            (Domain::Float, ArithOp::Div) => Quick::FloatDiv,
            _ => Quick::None,
        }
    }

    /// The answer of two Floats, or of two Ints that fit a word when the
    /// answer does too. `None` leaves it to [`run`].
    #[inline(always)]
    pub(crate) fn run(self, arith: &Arith, temps: &Temps<'_>) -> Option<Value> {
        let (a, b) = (temps.peek(arith.lhs)?, temps.peek(arith.rhs)?);
        if let (Value::Int(a), Value::Int(b)) = (a, b) {
            let (a, b) = (a.as_i64()?, b.as_i64()?);
            let answer = match self {
                Quick::IntAdd => a.checked_add(b),
                Quick::IntSub => a.checked_sub(b),
                Quick::IntMul => a.checked_mul(b),
                Quick::IntDiv => a.checked_div(b),
                Quick::IntRem => a.checked_rem(b),
                _ => None,
            };
            return Some(Value::Int(answer?.into()));
        }
        let (Value::Float(a), Value::Float(b)) = (a, b) else {
            return None;
        };
        Some(Value::Float(match self {
            Quick::FloatAdd => a + b,
            Quick::FloatSub => a - b,
            Quick::FloatMul => a * b,
            Quick::FloatDiv => a / b,
            _ => return None,
        }))
    }
}

pub(crate) fn run(arith: &Arith, temps: &Temps<'_>) -> Result<Value, Halt> {
    let a = temps.get(arith.lhs)?;
    let b = match arith.rhs {
        Temp::NONE => None,
        rhs => Some(temps.get(rhs)?),
    };
    let refuse = || {
        let (dom, op) = (arith.dom, arith.op);
        Halt::malformed(format!("{dom:?} {op:?} of {a:?} and {b:?}"))
    };
    match arith.dom {
        Domain::Int => match (a, b) {
            (Value::Int(a), None) => match arith.op {
                ArithOp::Neg if wraps(arith) => Some(Int::from(0i64).wrapping_sub(a).into()),
                ArithOp::Neg => Some(-a),
                ArithOp::Not => Some(!a),
                _ => None,
            },
            (Value::Int(a), Some(Value::Int(b))) => match arith.op {
                ArithOp::Add if wraps(arith) => Some(a.wrapping_add(b).into()),
                ArithOp::Sub if wraps(arith) => Some(a.wrapping_sub(b).into()),
                ArithOp::Mul if wraps(arith) => Some(a.wrapping_mul(b).into()),
                ArithOp::Add => Some(a + b),
                ArithOp::Sub => Some(a - b),
                ArithOp::Mul => Some(a * b),
                ArithOp::Div => Some(a.quo(b)?),
                ArithOp::Rem => Some(a.rem(b)?),
                ArithOp::And => Some(a & b),
                ArithOp::Or => Some(a | b),
                ArithOp::Xor => Some(a ^ b),
                ArithOp::Shl => Some(a.shl(b)?),
                ArithOp::Shr => Some(a.shr(b)?),
                ArithOp::Neg | ArithOp::Not => None,
            },
            _ => None,
        }
        .map(Value::Int)
        .ok_or_else(refuse),
        Domain::Float => match (a, b, arith.op) {
            (Value::Float(a), None, ArithOp::Neg) => Some(-a),
            (Value::Float(a), Some(Value::Float(b)), op) => match op {
                ArithOp::Add => Some(a + b),
                ArithOp::Sub => Some(a - b),
                ArithOp::Mul => Some(a * b),
                ArithOp::Div => Some(a / b),
                ArithOp::Rem => Some(float::rem(*a, *b)),
                _ => None,
            },
            _ => None,
        }
        .map(Value::Float)
        .ok_or_else(refuse),
        Domain::Decimal => match (a, b) {
            (Value::Decimal(a), None) if arith.op == ArithOp::Neg => Some(a.negate()),
            (Value::Decimal(a), Some(Value::Decimal(b))) => decimal(arith.op, a, b)?,
            _ => None,
        }
        .map(|d| Value::Decimal(Shared::new(d)))
        .ok_or_else(refuse),
    }
}

fn wraps(arith: &Arith) -> bool {
    arith.over == Some(Overflow::Wraps)
}

fn decimal(op: ArithOp, a: &Decimal, b: &Decimal) -> Result<Option<Decimal>, Halt> {
    Ok(Some(match op {
        ArithOp::Add => a.add(b)?,
        ArithOp::Sub => a.sub(b)?,
        ArithOp::Mul => a.mul(b)?,
        ArithOp::Div => a.quo(b)?,
        ArithOp::Rem => a.rem(b)?,
        _ => return Ok(None),
    }))
}
