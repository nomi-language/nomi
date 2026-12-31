//! Host functions that wait: for a function of the program, for a sequence it
//! walks, or for some time.
//!
//! None of them runs Nomi code. An [`Operation`] stops where it has to wait
//! and says what for, and whoever called the host function goes on with
//! [`Ask::answer`] when that is there.
//!
//! What waits for something outside the program is listed with it
//! ([`Waiting`]) by the waker of its task ([`Context::waker`]), and is parked
//! until that wakes it. It is listed before it looks for the last time, so
//! nothing comes unseen. What nothing but a thread can wait for has one, which
//! wakes them ([`Tells`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::Mutex;
use std::task::{Wake, Waker};
use std::thread::Thread;
use std::time::{Duration, Instant};

use nomi_rt::{Halt, Shared, Value};

use crate::streams::locked;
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
    /// That something outside the program wakes the task, which may be for
    /// nothing. Its answer says nothing.
    Outside(Outside),
    /// This [`Wants::Call`] or [`Wants::Time`], which a cancel of the task does
    /// not end.
    Whole(Box<Wants>),
}

impl Wants {
    /// It as a wait that others can be added to, when nothing of the program
    /// is to answer it.
    pub(crate) fn outside(self) -> Result<Outside, Wants> {
        match self {
            Wants::Outside(wait) => Ok(wait),
            Wants::Time(time) => {
                let until = Instant::now().checked_add(Duration::from_nanos(time));
                Ok(Outside::at(until))
            }
            wants => Err(wants),
        }
    }
}

/// A wait for something outside the program. The task is listed there for as
/// long as this is kept.
pub struct Outside {
    /// When the wait is over by the machine's clock, whatever clock the
    /// program has.
    pub until: Option<Instant>,
    /// Where it is listed, which is nowhere when it waits for the time alone.
    _listed: Option<Listed>,
    /// What else would end it.
    _or: Option<Box<(Outside, Outside)>>,
}

impl Outside {
    /// A wait for this time, or for good.
    pub(crate) fn at(until: Option<Instant>) -> Outside {
        Outside {
            until,
            _listed: None,
            _or: None,
        }
    }

    /// The same, which is over at `until` if nothing ends it before.
    pub(crate) fn by(mut self, until: Option<Instant>) -> Outside {
        self.until = [self.until, until].into_iter().flatten().min();
        self
    }

    /// A wait for whichever of the two comes first.
    pub(crate) fn or(self, other: Outside) -> Outside {
        let mut both = Outside::at(None).by(self.until).by(other.until);
        both._or = Some(Box::new((self, other)));
        both
    }
}

/// Those who wait for one thing outside the program. A wake of it wakes them
/// all, and each looks for itself.
#[derive(Default)]
pub(crate) struct Waiting(Mutex<List>);

#[derive(Default)]
struct List {
    last: u64,
    wakers: Vec<(u64, Waker)>,
}

/// A place among those who wait, which is given up when this is dropped.
struct Listed {
    on: Shared<Waiting>,
    id: u64,
}

impl Waiting {
    /// Lists whom `waker` wakes, who is to look at what it waits for after
    /// this, so that nothing comes unseen.
    pub(crate) fn list(self: &Shared<Self>, waker: &Waker) -> Outside {
        let mut list = locked(&self.0);
        list.last += 1;
        let id = list.last;
        list.wakers.push((id, waker.clone()));
        drop(list);
        let on = self.clone();
        Outside {
            until: None,
            _listed: Some(Listed { on, id }),
            _or: None,
        }
    }

    pub(crate) fn wake_all(&self) {
        let wakers = std::mem::take(&mut locked(&self.0).wakers);
        for (_, waker) in wakers {
            waker.wake();
        }
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        locked(&self.0).wakers.len()
    }
}

/// The end of a program, as a host function hears of it that is to end something
/// of its own by then.
#[derive(Default)]
pub struct Ending {
    has_begun: AtomicBool,
    waiting: Shared<Waiting>,
}

impl Ending {
    /// The program begins to shut down.
    pub fn begin(&self) {
        self.has_begun.store(true, Ordering::Release);
        self.waiting.wake_all();
    }

    pub(crate) fn has_begun(&self) -> bool {
        self.has_begun.load(Ordering::Acquire)
    }

    /// A wait for it, after whose listing the caller is to look.
    pub(crate) fn list(&self, waker: &Waker) -> Outside {
        self.waiting.list(waker)
    }
}

/// What one operation has at a time, as what the lock of a Go stream guards.
pub(crate) enum Lent<T, C = ()> {
    Here(T),
    /// An operation has it, and others wait for it.
    Away(Option<Shared<Waiting>>),
    /// It is closed, and left this.
    Closed(C),
}

impl<T, C> Lent<T, C> {
    /// Takes it, or waits for the operation that has it. There is `None` when
    /// it is closed.
    pub(crate) fn take(of: &Mutex<Self>, cx: &mut dyn Context) -> Turn<Option<T>> {
        let mut state = locked(of);
        match std::mem::replace(&mut *state, Lent::Away(None)) {
            Lent::Here(it) => Turn::Done(Some(it)),
            Lent::Away(waiting) => {
                let waiting = waiting.unwrap_or_default();
                let wait = waiting.list(&cx.waker());
                *state = Lent::Away(Some(waiting));
                Turn::Wait(Wants::Outside(wait))
            }
            closed => {
                *state = closed;
                Turn::Done(None)
            }
        }
    }

    /// Ends the turn of the operation that has it, and lets the others look.
    pub(crate) fn end(of: &Mutex<Self>, state: Self) {
        let had = std::mem::replace(&mut *locked(of), state);
        if let Lent::Away(Some(waiting)) = had {
            waiting.wake_all();
        }
    }
}

impl Wake for Waiting {
    fn wake(self: Shared<Self>) {
        self.wake_all();
    }
}

/// Lets a thread go on that is parked.
struct Unparks(Thread);

impl Wake for Unparks {
    fn wake(self: Shared<Self>) {
        self.0.unpark();
    }
}

/// The waker of a caller that has no tasks, and parks this thread to wait.
pub(crate) fn this_thread() -> Waker {
    Waker::from(Shared::new(Unparks(std::thread::current())))
}

impl Drop for Listed {
    fn drop(&mut self) {
        locked(&self.on.0).wakers.retain(|(id, _)| *id != self.id);
    }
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

/// An operation that does the same after each wait.
struct Repeat<F>(F);

impl<F> Operation for Repeat<F>
where
    F: FnMut(&mut dyn Context) -> Result<Turn<Value>, Halt> + Send,
{
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        self.0(cx)
    }
}

/// Starts an operation that calls `turn` until that is done.
pub(crate) fn repeat(
    cx: &mut dyn Context,
    turn: impl FnMut(&mut dyn Context) -> Result<Turn<Value>, Halt> + Send + 'static,
) -> Result<Reply, Halt> {
    begin(cx, Repeat(turn))
}

/// The end of a channel that a thread has. It wakes those who wait at the other
/// after each value, and when the thread is gone, whatever ended it.
pub(crate) struct Tells<T> {
    to: Option<SyncSender<T>>,
    waiting: Shared<Waiting>,
}

impl<T> Tells<T> {
    /// It and the other end, where one value waits while the thread makes the
    /// next.
    pub(crate) fn new(waiting: Shared<Waiting>) -> (Tells<T>, Receiver<T>) {
        let (to, came) = sync_channel(1);
        let to = Some(to);
        (Tells { to, waiting }, came)
    }

    /// Whether anybody can still take it.
    pub(crate) fn tell(&self, value: T) -> bool {
        let is_told = self.to.as_ref().is_some_and(|to| to.send(value).is_ok());
        self.waiting.wake_all();
        is_told
    }
}

impl<T> Drop for Tells<T> {
    fn drop(&mut self) {
        // Those who are woken find the channel at its end.
        self.to = None;
        self.waiting.wake_all();
    }
}

/// Work that waits for the operating system where nothing else can: a thread
/// of its own does it.
pub(crate) struct Away<T> {
    came: Receiver<T>,
    waiting: Shared<Waiting>,
}

impl<T: Send + 'static> Away<T> {
    pub(crate) fn start(work: impl FnOnce() -> T + Send + 'static) -> Result<Away<T>, Halt> {
        let waiting = Shared::<Waiting>::default();
        let (tells, came) = Tells::new(waiting.clone());
        if cfg!(target_family = "wasm") {
            // There are no threads, and nothing to wait for that would not be
            // refused at once.
            tells.tell(work());
            return Ok(Away { came, waiting });
        }
        let thread = std::thread::Builder::new().spawn(move || {
            // Nobody waits for the work of a task that is stopped.
            tells.tell(work());
        });
        let failed = |error| Halt::unsupported(format!("no thread to wait on: {error}"));
        thread.map(|_| Away { came, waiting }).map_err(failed)
    }

    /// What it came to, or `None` when it goes on.
    pub(crate) fn came(&self) -> Result<Option<T>, Halt> {
        match self.came.try_recv() {
            Ok(value) => Ok(Some(value)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Halt::malformed("a thread that is gone")),
        }
    }

    /// What it came to, or a wait for that.
    pub(crate) fn turn(&self, cx: &dyn Context) -> Result<Turn<T>, Halt> {
        let wait = self.waiting.list(&cx.waker());
        Ok(match self.came()? {
            Some(value) => Turn::Done(value),
            None => Turn::Wait(Wants::Outside(wait)),
        })
    }
}

impl Ask {
    pub fn wants(&self) -> &Wants {
        &self.wants
    }

    /// Goes on with what it waited for.
    pub fn answer(mut self, cx: &mut dyn Context, answer: &Value) -> Result<Reply, Halt> {
        // It is listed nowhere while it goes on, so nothing it does wakes it.
        self.wants = Wants::Time(0);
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
