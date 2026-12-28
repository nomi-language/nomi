//! Host functions that wait: for a function of the program, for a sequence it
//! walks, or for some time.
//!
//! None of them runs Nomi code. An [`Operation`] stops where it has to wait
//! and says what for, and whoever called the host function goes on with
//! [`Ask::answer`] when that is there.

use std::time::Duration;

use nomi_rt::{Halt, Value};

use crate::{Context, Reply};

/// What an operation waits for.
pub enum Wants {
    /// The next chunk of the sequence behind this handle, which the engine
    /// made: an `Ok` of an `Option`.
    Chunk(Value),
    /// The end of the walk over that sequence.
    End(Value),
    /// The answer of this function to these arguments.
    Call(Value, Vec<Value>),
    /// That this many nanoseconds have passed. Its answer says nothing.
    Time(u64),
}

/// What an operation waits for that has to look again whether something
/// outside the program is over. The thread rests for a moment, so that looking
/// costs little, and then the program's other tasks go on.
pub(crate) fn later() -> Wants {
    const MOMENT: Duration = Duration::from_micros(200);
    std::thread::sleep(MOMENT);
    Wants::Time(0)
}

/// An operation, or a part of one, that has got to its end or has to wait.
pub(crate) enum Turn<T> {
    Done(T),
    Wait(Wants),
}

/// A host function in progress. It holds what it needs to go on.
pub(crate) trait Operation: Send {
    /// Goes on until it is over or has to wait. `answer` is `None` the first
    /// time, and then what it waited for.
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt>;
}

/// A host function that waits.
pub struct Ask {
    op: Box<dyn Operation>,
    wants: Wants,
}

/// Starts an operation.
pub(crate) fn begin(cx: &mut dyn Context, mut op: impl Operation + 'static) -> Result<Reply, Halt> {
    Ok(match op.go(cx, None)? {
        Turn::Done(value) => Reply::Value(value),
        Turn::Wait(wants) => Reply::Ask(Ask {
            op: Box::new(op),
            wants,
        }),
    })
}

impl Ask {
    pub fn wants(&self) -> &Wants {
        &self.wants
    }

    /// Goes on with what it waited for.
    pub fn answer(mut self, cx: &mut dyn Context, answer: &Value) -> Result<Reply, Halt> {
        Ok(match self.op.go(cx, Some(answer))? {
            Turn::Done(value) => Reply::Value(value),
            Turn::Wait(wants) => {
                self.wants = wants;
                Reply::Ask(self)
            }
        })
    }
}
