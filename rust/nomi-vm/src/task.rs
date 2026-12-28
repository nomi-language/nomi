//! Tasks, the scopes they belong to, and how one waits for another
//! (rt/concurrent.go, rt/taskscope.go and rt/programscope.go).
//!
//! A [`Task`] is what a program's handle is of: who it is, how it is stopped
//! and how it ended. What runs is a [`Run`], which one place owns at a time:
//! the queue, a worker, or the wait it stands in.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, Weak};

use nomi_image::Pos;
use nomi_rt::{Halt, Opaque, Shared, Value};

use crate::assertion::Verdict;
use crate::capture::Captures;
use crate::frame::{Ready, Stack};
use crate::native::Next;
use crate::world::{locked, World};

/// Work in progress. It holds nothing of the thread it ran on.
pub(crate) struct Run {
    pub(crate) task: Shared<Task>,
    /// The scope that started it, or `None` for a main line.
    pub(crate) member_of: Option<Shared<TaskScope>>,
    pub(crate) stack: Stack,
    pub(crate) own: Own,
    pub(crate) due: Due,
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
    /// Why a test's body ends early, on its way to what started the body.
    pub(crate) verdict: Option<Verdict>,
    pub(crate) captures: Captures,
    /// The module-level bindings being computed that led here, the last one
    /// innermost. One of them read again depends on itself.
    pub(crate) forcing: Vec<usize>,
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
    /// The line of calls that starts and ends a program or a test.
    Main(&'static str),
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
        matches!(self.who, Who::Main(_))
    }

    pub(crate) fn outcome(&self) -> Option<&Ended> {
        self.outcome.get()
    }

    /// Settles how it ended, and wakes what waits for that.
    pub(crate) fn settle(&self, world: &World<'_>, ended: Ended) {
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

    pub(crate) fn happen(&self, world: &World<'_>) {
        for id in self.take() {
            world.wake(id, Ok(Value::Bool(true)));
        }
    }

    /// Marks that it happened, and answers what waited.
    fn take(&self) -> Vec<WaitId> {
        let mut waiting = locked(&self.waiting);
        self.happened.store(true, Ordering::Release);
        std::mem::take(&mut *waiting)
    }

    /// Lists a wait to wake. False when it has happened already.
    pub(crate) fn list(&self, id: WaitId) -> bool {
        let mut waiting = locked(&self.waiting);
        let to_come = !self.has_happened();
        if to_come {
            waiting.push(id);
        }
        to_come
    }

    pub(crate) fn unlist(&self, id: WaitId) {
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

    pub(crate) fn cancel(self: &Shared<Token>, world: &World<'_>) {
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

/// What tasks are started on: a `concurrent` block, or the program. A block's
/// handle and the scope its opening line names are both this.
pub(crate) struct TaskScope {
    pub(crate) token: Shared<Token>,
    kind: Kind,
    live: Mutex<Live>,
}

enum Kind {
    Block(Mutex<Block>),
    Program {
        /// The program has begun to shut down.
        draining: Shared<Event>,
    },
}

/// What a block's end goes through.
#[derive(Default)]
struct Block {
    /// The tasks whose handles are discarded, which the end waits for.
    started: VecDeque<Shared<Task>>,
    /// The tasks that failed, in the order they did.
    failed: Vec<Shared<Task>>,
}

/// The tasks that have not ended.
#[derive(Default)]
struct Live {
    count: usize,
    /// Happens when the count is back at 0.
    idle: Shared<Event>,
}

impl TaskScope {
    /// The scope of a block, which ends with `under`.
    pub(crate) fn block(under: Option<&Shared<Token>>) -> TaskScope {
        TaskScope {
            token: under.map_or_else(Shared::default, Token::under),
            kind: Kind::Block(Mutex::default()),
            live: Mutex::default(),
        }
    }

    pub(crate) fn program() -> TaskScope {
        TaskScope {
            token: Shared::default(),
            kind: Kind::Program {
                draining: Shared::default(),
            },
            live: Mutex::default(),
        }
    }

    /// Happens when the program begins to shut down. A block has none.
    pub(crate) fn draining(&self) -> Option<&Shared<Event>> {
        match &self.kind {
            Kind::Program { draining } => Some(draining),
            Kind::Block(_) => None,
        }
    }

    /// Counts a task in. A block that has ended takes none.
    pub(crate) fn enroll(&self) -> bool {
        let mut live = locked(&self.live);
        // The end of a block cancels it before it reads the count.
        if matches!(self.kind, Kind::Block(_)) && self.token.is_canceled() {
            return false;
        }
        if live.count == 0 {
            live.idle = Shared::default();
        }
        live.count += 1;
        true
    }

    /// Has the end of a block wait for a task.
    pub(crate) fn wait_for(&self, task: Shared<Task>) {
        if let Kind::Block(block) = &self.kind {
            locked(block).started.push_back(task);
        }
    }

    /// The next task the end of a block waits for.
    pub(crate) fn next_started(&self) -> Option<Shared<Task>> {
        match &self.kind {
            Kind::Block(block) => locked(block).started.pop_front(),
            Kind::Program { .. } => None,
        }
    }

    pub(crate) fn failed(&self) -> Vec<Shared<Task>> {
        match &self.kind {
            Kind::Block(block) => std::mem::take(&mut locked(block).failed),
            Kind::Program { .. } => Vec::new(),
        }
    }

    /// What happens when no task of the scope runs, unless none does.
    pub(crate) fn idle(&self) -> Option<Shared<Event>> {
        let live = locked(&self.live);
        (live.count > 0).then(|| live.idle.clone())
    }

    /// Ends a task of the scope.
    pub(crate) fn end(&self, world: &World<'_>, task: &Shared<Task>, ended: Ended) {
        if let Ended::Failed(text) = &ended {
            match &self.kind {
                Kind::Block(block) => locked(block).failed.push(task.clone()),
                // Nothing may ever read it.
                Kind::Program { .. } => world.report("background task", false, text),
            }
        }
        task.settle(world, ended);
        let mut live = locked(&self.live);
        live.count = live.count.saturating_sub(1);
        let idle = (live.count == 0).then(|| live.idle.clone());
        drop(live);
        if let Some(idle) = idle {
            idle.happen(world);
        }
    }
}

impl Opaque for TaskScope {
    fn type_name(&self) -> &str {
        "concurrency.ConcurrentScope"
    }
}

/// What only the machine can do for an operation, since it knows the call the
/// operation serves.
pub(crate) enum Request {
    /// Opens a `concurrent` block. Answers its [`TaskScope`].
    Open,
    /// Starts a task. Answers its [`Task`].
    Spawn {
        scope: Shared<TaskScope>,
        body: Value,
        at: Pos,
        /// Nothing can wait for it, so the end of a block does.
        discarded: bool,
    },
    /// Answers whether the call that this cleanup is of ends with a fault or
    /// because its task was canceled.
    Failing,
    /// Lets the task stop here, after so many turns of work that were not
    /// counted as steps.
    Rest(u64),
    /// Waits, and answers whether an event ended that, not a time. The task
    /// can be stopped there when the flag is set.
    Wait(Wait, bool),
}

/// What a run waits for.
pub(crate) struct Wait {
    /// This ends it.
    pub(crate) event: Option<Shared<Event>>,
    /// So does this time of the program's clock.
    pub(crate) until: Option<u64>,
    /// Its cancel ends the wait before it is over.
    pub(crate) stop: Option<Shared<Token>>,
    pub(crate) what: What,
    pub(crate) at: Pos,
}

impl Wait {
    pub(crate) fn of(event: Shared<Event>, what: What, at: Pos) -> Wait {
        Wait {
            event: Some(event),
            until: None,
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
            What::Time => "waits for a time",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Program;
    use crate::schedule::Scheduler;

    #[test]
    fn a_run_can_move_between_threads_and_the_world_is_shared() {
        fn send<T: Send>() {}
        fn shared<T: Send + Sync>() {}
        send::<Run>();
        send::<Own>();
        send::<Request>();
        send::<Scheduler>();
        shared::<World<'static>>();
        shared::<Program>();
        shared::<Task>();
        shared::<TaskScope>();
        shared::<Token>();
        shared::<Value>();
        shared::<nomi_rt::Handle>();
        shared::<Halt>();
    }

    #[test]
    fn a_token_cancels_those_under_it_and_forgets_those_that_went() {
        let image = crate::testing::Build::new().program();
        let world = World::new(&image);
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
