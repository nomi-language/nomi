//! Tasks, and how one waits for another (rt/concurrent.go).
//!
//! A [`Task`] is what a program's handle is of: who it is, how it is stopped
//! and how it ended. What runs is a [`Run`], which one place owns at a time:
//! the queue, a worker, or the wait it stands in.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, Weak};
use std::time::Instant;

use nomi_image::Pos;
use nomi_rt::{Halt, Opaque, Shared, Value};

use crate::assertion::Verdict;
use crate::capture::Captures;
use crate::debug::Thread;
use crate::frame::{Ready, Stack};
use crate::native::Next;
use crate::outside::Signal;
use crate::profile::{Crossing, Standing};
use crate::queue::Queue;
use crate::served::{ConcurrentScope, Member};
use crate::within::Replaced;
use crate::world::{locked, World};

/// Work in progress. It holds nothing of the thread it ran on.
pub(crate) struct Run {
    pub(crate) task: Shared<Task>,
    /// Its place in the scope that started it, or `None` for a main line.
    pub(crate) member_of: Option<Member>,
    pub(crate) stack: Stack,
    pub(crate) own: Own,
    pub(crate) due: Due,
    /// The scheduler's when it started, after which it is given up.
    pub(crate) era: u64,
    /// How many steps are left of its turn.
    pub(crate) turn: u64,
}

/// What a run does first when it has its next turn.
pub(crate) enum Due {
    Start(Ready),
    GoOn,
    /// Its wait answers this, or ends it so.
    Woken(Result<Value, Halt>),
}

/// What a run holds beside its frames, which native code reaches.
#[derive(Default)]
pub(crate) struct Own {
    /// What stops it where it stands: its task's token, or one under it while
    /// it runs a call to an actor.
    pub(crate) token: Shared<Token>,
    /// Why a test's body ends early, on its way to what started the body.
    pub(crate) verdict: Option<Verdict>,
    pub(crate) captures: Captures,
    /// The module-level bindings being computed that led here, the last one
    /// innermost. One of them read again depends on itself.
    pub(crate) forcing: Vec<usize>,
    pub(crate) replaced: Replaced,
    /// What a debugger keeps of it.
    pub(crate) thread: Option<Box<Thread>>,
    /// Where it waits, for a profile.
    pub(crate) waits: Option<Box<Standing>>,
    /// What wakes it from outside the program, once it has waited for that.
    signal: OnceLock<Shared<Signal>>,
}

impl Own {
    /// What a task with this token starts with, which this run starts.
    pub(crate) fn inherit(&self, token: Shared<Token>) -> Own {
        Own {
            token,
            verdict: None,
            captures: self.captures.clone(),
            forcing: self.forcing.clone(),
            replaced: self.replaced.clone(),
            thread: None,
            waits: None,
            signal: OnceLock::new(),
        }
    }

    pub(crate) fn signal(&self, world: &World) -> Shared<Signal> {
        self.signal.get_or_init(|| Signal::of(world)).clone()
    }
}

pub(crate) struct Task {
    /// Its place in the order the tasks of the program started.
    pub(crate) id: u64,
    pub(crate) who: Who,
    pub(crate) token: Shared<Token>,
    pub(crate) ended: Shared<Event>,
    outcome: OnceLock<Ended>,
    /// Some code has read how it ended, so its failure is that code's.
    pub(crate) observed: AtomicBool,
}

/// How a report of a deadlock names a task.
#[derive(Clone, Copy)]
pub(crate) enum Who {
    /// The line of calls that starts and ends a program.
    Main,
    /// That of a test.
    Test,
    Spawned {
        at: Pos,
        /// It is on the program's scope, or in a block of one that is.
        background: bool,
    },
}

/// How a task ended.
pub(crate) enum Ended {
    Completed(Value),
    Canceled,
    /// With this fault, as the program reads it.
    Failed(String),
}

impl Task {
    pub(crate) fn new(id: u64, who: Who, token: Shared<Token>) -> Task {
        Task {
            id,
            who,
            token,
            ended: Shared::default(),
            outcome: OnceLock::new(),
            observed: AtomicBool::new(false),
        }
    }

    pub(crate) fn is_main(&self) -> bool {
        matches!(self.who, Who::Main | Who::Test)
    }

    pub(crate) fn outcome(&self) -> Option<&Ended> {
        self.outcome.get()
    }

    /// Settles how it ended, and wakes what waits for that.
    pub(crate) fn settle(&self, world: &World, ended: Ended) {
        // A task ends once.
        let _ = self.outcome.set(ended);
        self.ended.happen(world);
    }
}

impl Opaque for Task {
    fn type_name(&self) -> &str {
        "tasks.Task"
    }

    /// `TaskInspectText` in rt/concurrent.go.
    fn text(&self) -> &str {
        "<task>"
    }

    fn take_values(&mut self) -> Vec<Value> {
        match self.outcome.take() {
            Some(Ended::Completed(value)) => vec![value],
            _ => Vec::new(),
        }
    }
}

/// Names a run that waits.
pub(crate) type WaitId = u64;

/// What a run can wait for.
pub(crate) trait Source: Send + Sync {
    /// Lists a wait, to answer when there is something to answer it with, or
    /// answers it now.
    fn list(&self, world: &World, id: WaitId);

    /// Forgets a wait that something else has ended.
    fn unlist(&self, id: WaitId);

    /// Whether something other than a task can end the wait.
    fn ends_from_outside(&self) -> bool {
        false
    }
}

/// Something that happens once, which runs can wait for.
#[derive(Default)]
pub(crate) struct Event {
    happened: AtomicBool,
    waiting: Mutex<Vec<WaitId>>,
}

impl Event {
    pub(crate) fn has_happened(&self) -> bool {
        self.happened.load(Ordering::Acquire)
    }

    pub(crate) fn happen(&self, world: &World) {
        for id in self.take() {
            world.answer(id, Value::Bool(true));
        }
    }

    /// Marks that it happened, and answers what waited.
    fn take(&self) -> Vec<WaitId> {
        let mut waiting = locked(&self.waiting);
        self.happened.store(true, Ordering::Release);
        std::mem::take(&mut *waiting)
    }

    /// Lists a wait to wake. False when it has happened already.
    pub(crate) fn enlist(&self, id: WaitId) -> bool {
        let mut waiting = locked(&self.waiting);
        let to_come = !self.has_happened();
        if to_come {
            waiting.push(id);
        }
        to_come
    }
}

impl Source for Event {
    fn list(&self, world: &World, id: WaitId) {
        if !self.enlist(id) {
            world.answer(id, Value::Bool(true));
        }
    }

    fn unlist(&self, id: WaitId) {
        locked(&self.waiting).retain(|&waiting| waiting != id);
    }
}

/// What stops a task, or every task of a block. Canceling one cancels those
/// under it.
#[derive(Default)]
pub(crate) struct Token {
    pub(crate) canceled: Event,
    parent: Weak<Token>,
    /// By their addresses, which is how a token that goes finds itself.
    children: Mutex<BTreeMap<usize, Weak<Token>>>,
}

impl Token {
    pub(crate) fn under(parent: &Shared<Token>) -> Shared<Token> {
        let child = Shared::new(Token {
            canceled: Event::default(),
            parent: Shared::downgrade(parent),
            children: Mutex::default(),
        });
        let mut children = locked(&parent.children);
        // A cancel of the parent marks it before it takes this lock.
        if parent.is_canceled() {
            child.canceled.take();
        }
        children.insert(child.address(), Shared::downgrade(&child));
        drop(children);
        child
    }

    fn address(&self) -> usize {
        std::ptr::from_ref(self) as usize
    }

    pub(crate) fn is_canceled(&self) -> bool {
        self.canceled.has_happened()
    }

    /// Cancels it while nothing waits and nothing is under it.
    pub(crate) fn cancel_before_a_run(&self) {
        self.canceled.take();
    }

    pub(crate) fn cancel(self: &Shared<Token>, world: &World) {
        let mut pending = VecDeque::from([self.clone()]);
        while let Some(token) = pending.pop_front() {
            for id in token.canceled.take() {
                world.wake(id, Err(Halt::Canceled));
            }
            let children = locked(&token.children);
            pending.extend(children.values().filter_map(Weak::upgrade));
        }
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        if let Some(parent) = self.parent.upgrade() {
            locked(&parent.children).remove(&self.address());
        }
    }
}

/// What only the machine can do for an operation, since it knows the call the
/// operation serves.
pub(crate) enum Request {
    /// Opens a `concurrent` block. Answers its [`ConcurrentScope`].
    Open,
    /// Starts a task.
    Start {
        scope: Shared<ConcurrentScope>,
        body: Value,
        at: Pos,
        kind: Starts,
    },
    /// Answers whether the call that this cleanup is of ends with a fault or
    /// because its task was canceled.
    Failing,
    /// Lets the task stop here, after so many turns of work that were not
    /// counted as steps.
    Rest(u64),
    /// Lets the debugger stop the run here, and answers when it goes on.
    Halt,
    /// Tells a profile what time a call took, and answers what that came to.
    Took(Box<(Crossing, Value)>),
    /// Waits, and answers what the source it waits for does, or False when a
    /// time ended the wait. The task can be stopped there when the flag is
    /// set.
    Wait(Wait, bool),
}

/// What is started.
pub(crate) enum Starts {
    /// A task, whose [`Task`] this answers.
    Task {
        /// Nothing can wait for it, so the end of a block does.
        discarded: bool,
    },
    /// A task that reads a queue its scope closes, and calls `ended` when its
    /// body has ended. This answers whether the scope started it.
    Server { reads: Shared<Queue>, ended: Value },
}

/// What a run waits for.
#[derive(Clone)]
pub(crate) struct Wait {
    /// This ends it.
    pub(crate) on: Option<Shared<dyn Source>>,
    /// So does this time of the program's clock.
    pub(crate) until: Option<u64>,
    /// So does this time of the machine's clock, whatever clock the program
    /// has.
    pub(crate) by: Option<Instant>,
    /// Its cancel ends the wait before it is over.
    pub(crate) stop: Option<Shared<Token>>,
    pub(crate) what: What,
    pub(crate) at: Pos,
}

impl Wait {
    /// Whether something other than a task can end it. A flush always counts as
    /// such a wait.
    pub(crate) fn ends_from_outside(&self) -> bool {
        let on = self.on.as_ref();
        matches!(self.what, What::Flush) || on.is_some_and(|on| on.ends_from_outside())
    }

    pub(crate) fn of(on: Shared<impl Source + 'static>, what: What, at: Pos) -> Wait {
        Wait {
            on: Some(on),
            until: None,
            by: None,
            stop: None,
            what,
            at,
        }
    }

    /// Asks the machine for it, whatever becomes of the task.
    pub(crate) fn ask(self) -> Next {
        let with_task = false;
        Request::Wait(self, with_task).ask()
    }

    /// Asks the machine for a wait that the cancel of the task ends too,
    /// except in a cleanup which that cancel brought about.
    pub(crate) fn ask_with_task(self) -> Next {
        let with_task = true;
        Request::Wait(self, with_task).ask()
    }
}

/// What a report of a deadlock says a task waits for (rt/deadlock.go).
#[derive(Clone, Copy)]
pub(crate) enum What {
    Task,
    Block,
    Once,
    Flush,
    StreamValue,
    StreamRoom,
    Reply,
    Message,
    InboxRoom,
    /// Something outside the program, so no report ever says it. A clock that
    /// is not the machine's stands still meanwhile.
    Outside,
    /// Only a time, so no report ever says it.
    Time,
}

impl What {
    pub(crate) fn text(self) -> &'static str {
        match self {
            What::Task => "waits for a task to end",
            What::Block => "waits for the tasks of its concurrent block to end",
            What::Once => "waits for a once value another task is computing",
            What::Flush => "waits for a scope's tasks to finish",
            What::StreamValue => "waits for a stream's next value",
            What::StreamRoom => "waits for room in a stream's buffer",
            What::Reply => "waits for an actor to answer a call",
            What::Message => "waits for a message to its actor",
            What::InboxRoom => "waits for room in an actor's inbox",
            What::Outside => "waits for something outside the program",
            What::Time => "waits for a time",
        }
    }

    /// Whether the report says where it waits. The Go engine has no place for
    /// the others.
    pub(crate) fn has_place(self) -> bool {
        matches!(self, What::Task | What::Block | What::Once)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Program;
    use crate::schedule::{Clock, Scheduler};
    use crate::world::Host;

    #[test]
    fn a_run_can_move_between_threads_and_the_world_is_shared() {
        fn send<T: Send>() {}
        fn shared<T: Send + Sync>() {}
        send::<Run>();
        send::<Own>();
        send::<Request>();
        send::<Scheduler>();
        shared::<World>();
        shared::<Program>();
        shared::<Task>();
        shared::<ConcurrentScope>();
        shared::<Queue>();
        shared::<Token>();
        shared::<Value>();
        shared::<nomi_rt::Handle>();
        shared::<Halt>();
    }

    #[test]
    fn a_token_cancels_those_under_it_and_forgets_those_that_went() {
        let image = crate::testing::Build::new().program();
        let world = World::new(image, 0, Clock::Virtual.into(), Host::default());
        let root = Shared::<Token>::default();
        let [first, other] = [(); 2].map(|()| Token::under(&root));
        let below = Token::under(&first);
        first.cancel(&world);
        let canceled = [&root, &first, &below, &other].map(|token| token.is_canceled());
        assert_eq!(canceled, [false, true, true, false]);
        assert!(Token::under(&below).is_canceled());
        drop((first, below));
        assert_eq!(locked(&root.children).len(), 1);
        root.cancel(&world);
        assert!(other.is_canceled());
    }
}
