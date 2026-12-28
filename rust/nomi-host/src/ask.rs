//! Host functions that wait: for a function of the program, for a sequence it
//! walks, or for some time.
//!
//! None of them runs Nomi code. An [`Operation`] stops where it has to wait
//! and says what for, and whoever called the host function goes on with
//! [`Ask::answer`] when that is there.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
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
    /// This [`Wants::Call`] or [`Wants::Time`], which a cancel of the task does
    /// not end.
    Whole(Box<Wants>),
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

    /// Goes on after what it waited for failed with a fault or was canceled,
    /// which most operations do by failing with it.
    fn fail(&mut self, _: &mut dyn Context, halt: Halt) -> Result<Turn<Value>, Halt> {
        Err(halt)
    }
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

/// An operation that looks for its answer again and again.
struct Watch<F>(F);

impl<F> Operation for Watch<F>
where
    F: FnMut(&mut dyn Context) -> Result<Option<Value>, Halt> + Send,
{
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        Ok(match self.0(cx)? {
            Some(value) => Turn::Done(value),
            None => Turn::Wait(later()),
        })
    }
}

/// Starts an operation that is over when `look` answers something.
pub(crate) fn watch(
    cx: &mut dyn Context,
    look: impl FnMut(&mut dyn Context) -> Result<Option<Value>, Halt> + Send + 'static,
) -> Result<Reply, Halt> {
    begin(cx, Watch(look))
}

/// Work that waits for the operating system where nothing else can: a thread
/// of its own does it.
pub(crate) struct Away<T>(Receiver<T>);

impl<T: Send + 'static> Away<T> {
    pub(crate) fn start(work: impl FnOnce() -> T + Send + 'static) -> Result<Away<T>, Halt> {
        let (send, came) = channel();
        let thread = std::thread::Builder::new().spawn(move || {
            // Nobody waits for the work of a task that is stopped.
            let _ = send.send(work());
        });
        let failed = |error| Halt::unsupported(format!("no thread to wait on: {error}"));
        thread.map(|_| Away(came)).map_err(failed)
    }

    /// What it came to, or `None` when it goes on.
    pub(crate) fn came(&self) -> Result<Option<T>, Halt> {
        match self.0.try_recv() {
            Ok(value) => Ok(Some(value)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Halt::malformed("a thread that is gone")),
        }
    }
}

impl Ask {
    pub fn wants(&self) -> &Wants {
        &self.wants
    }

    /// Goes on with what it waited for.
    pub fn answer(mut self, cx: &mut dyn Context, answer: &Value) -> Result<Reply, Halt> {
        let turn = self.op.go(cx, Some(answer))?;
        Ok(self.turned(turn))
    }

    /// Goes on after what it waited for failed.
    pub fn fail(mut self, cx: &mut dyn Context, halt: Halt) -> Result<Reply, Halt> {
        let turn = self.op.fail(cx, halt)?;
        Ok(self.turned(turn))
    }

    fn turned(mut self, turn: Turn<Value>) -> Reply {
        match turn {
            Turn::Done(value) => Reply::Value(value),
            Turn::Wait(wants) => {
                self.wants = wants;
                Reply::Ask(self)
            }
        }
    }
}
