//! How a callback of an iteration says that it ended early
//! (internal/vm/ctl.go).

use nomi_image::{Ctl, CtlPart};
use nomi_rt::{Halt, Shared, Value};

/// What a function that returns so answers.
pub(crate) fn answer(ctl: Ctl, value: Value) -> Result<Value, Halt> {
    Ok(match ctl {
        Ctl::None => value,
        Ctl::Skip => Value::Skip,
        Ctl::Stop => Value::Stop(None),
        Ctl::EmitStop if matches!(value, Value::Skip | Value::Stop(_)) => {
            return Err(Halt::malformed("a break with a control signal"));
        }
        Ctl::EmitStop => Value::Stop(Some(Shared::new(value))),
    })
}

/// One part of a callback's answer, for a function that passes it on.
pub(crate) fn read(answer: &Value, part: CtlPart) -> Result<Value, Halt> {
    let ctl = match answer {
        Value::Skip => Ctl::Skip,
        Value::Stop(None) => Ctl::Stop,
        Value::Stop(Some(_)) => Ctl::EmitStop,
        _ => Ctl::None,
    };
    match (part, answer) {
        (CtlPart::Code, _) => Ok(Value::Int((ctl as i64).into())),
        (CtlPart::Value, Value::Stop(Some(value))) => Ok(Value::clone(value)),
        (CtlPart::Value, Value::Skip | Value::Stop(None)) => {
            Err(Halt::malformed(format!("the value of a {ctl:?} answer")))
        }
        (CtlPart::Value, value) => Ok(value.clone()),
    }
}

/// What the iteration that called a callback does with its answer.
pub(crate) struct Outcome {
    /// `None` when the callback had none for the element.
    pub(crate) value: Option<Value>,
    /// No element comes after this one.
    pub(crate) stop: bool,
}

impl Outcome {
    pub(crate) fn of(answer: Value) -> Outcome {
        let (value, stop) = match answer {
            Value::Skip => (None, false),
            Value::Stop(value) => (value.map(|v| Value::clone(&v)), true),
            value => (Some(value), false),
        };
        Outcome { value, stop }
    }

    /// The answer of a callback that decides about its element.
    pub(crate) fn decision(&self) -> Result<Option<bool>, Halt> {
        self.value.as_ref().map(decided).transpose()
    }
}

/// A Bool that a function of the program answered.
pub(crate) fn decided(answer: &Value) -> Result<bool, Halt> {
    let wrong = || Halt::malformed(format!("a callback answered {answer:?}, not a Bool"));
    answer.as_bool().ok_or_else(wrong)
}
