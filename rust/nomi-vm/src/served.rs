//! What tasks, actors and streams are started on, and the order in which a
//! scope ends them (rt/taskscope.go and rt/served.go).
//!
//! A [`TaskScope`] is a `concurrent` block or the program. A program holds a
//! [`ConcurrentScope`], which is one of those, or an actor of one: what is
//! started on an actor's scope runs on the actor's own, and ends with the
//! actor.
//!
//! A scope closes a stream's queue when it begins to end. It closes the
//! actors when its other tasks have ended, one at a time, the last started
//! first, and before an actor what was started on that actor's scope.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Weak};

use nomi_host::Ending;
use nomi_rt::{Opaque, Shared};

use crate::queue::Queue;
use crate::task::{Ended, Event, Task, Token, Who};
use crate::world::{locked, World};

/// Counts tasks that have not ended.
#[derive(Default)]
pub(crate) struct Tally(Mutex<Running>);

#[derive(Default)]
struct Running {
    count: usize,
    /// Happens when the count is back at 0.
    idle: Shared<Event>,
}

impl Tally {
    /// Counts a task in, unless `open` says that none may start.
    fn enter(&self, open: impl FnOnce() -> bool) -> bool {
        let mut running = locked(&self.0);
        if !open() {
            return false;
        }
        if running.count == 0 {
            running.idle = Shared::default();
        }
        running.count += 1;
        true
    }

    fn leave(&self, world: &World) {
        let mut running = locked(&self.0);
        running.count = running.count.saturating_sub(1);
        let idle = (running.count == 0).then(|| running.idle.clone());
        drop(running);
        if let Some(idle) = idle {
            idle.happen(world);
        }
    }

    /// What happens when none of them runs, unless none does.
    pub(crate) fn idle(&self) -> Option<Shared<Event>> {
        let running = locked(&self.0);
        (running.count > 0).then(|| running.idle.clone())
    }
}

/// A `concurrent` block, or the program.
pub(crate) struct TaskScope {
    pub(crate) token: Shared<Token>,
    kind: Kind,
    /// The tasks it waits for together as it ends: all of a block's, and of
    /// the program's those that close before its actors do.
    pub(crate) live: Tally,
    /// The tasks `Task.spawn` started on it, which a flush waits for.
    spawned: Tally,
    served: Mutex<Served>,
}

enum Kind {
    Block(Mutex<Block>),
    Program {
        /// The program has begun to shut down.
        draining: Shared<Event>,
        /// The same, for the host functions.
        ending: Shared<Ending>,
    },
}

/// What a block's end goes through.
#[derive(Default)]
struct Block {
    /// The tasks its end waits for next.
    finishing: VecDeque<Shared<Task>>,
    /// The tasks that failed, in the order they did.
    failed: Vec<Shared<Task>>,
}

/// The tasks a scope closes as it ends, in the order they started.
#[derive(Default)]
struct Served {
    list: Vec<Shared<Server>>,
    /// The streams have closed. One started later closes at once.
    streams_closed: bool,
    /// The actors have begun to close, so none starts.
    closing: bool,
}

/// A task that its scope closes: an actor, a stream's producer, or a task on
/// an actor's scope.
pub(crate) struct Server {
    task: Shared<Task>,
    /// The scope it runs on.
    on: Weak<TaskScope>,
    /// What it reads until that closes. A task that reads nothing is canceled
    /// where it would close.
    reads: Option<Shared<Queue>>,
    /// The actor it ends with.
    actor: Option<Shared<Server>>,
    /// It closes with the actors. A stream's producer closes before.
    last: bool,
    closed: AtomicBool,
    ended: AtomicBool,
    /// The tasks `Task.spawn` started on its scope, which a flush waits for.
    spawned: Tally,
}

impl Server {
    fn close(&self, world: &World) {
        self.closed.store(true, Ordering::Release);
        match &self.reads {
            Some(queue) => queue.close(world),
            None => self.task.token.cancel(world),
        }
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn belongs_to(&self, actor: Option<&Shared<Server>>) -> bool {
        match (&self.actor, actor) {
            (None, None) => true,
            (Some(own), Some(actor)) => Shared::ptr_eq(own, actor),
            _ => false,
        }
    }

    /// The end of the program is to close it.
    pub(crate) fn on_program(&self) -> bool {
        let on = self.on.upgrade();
        on.is_some_and(|on| on.draining().is_some()) && !self.ended.load(Ordering::Acquire)
    }
}

impl TaskScope {
    fn new(token: Shared<Token>, kind: Kind) -> TaskScope {
        TaskScope {
            token,
            kind,
            live: Tally::default(),
            spawned: Tally::default(),
            served: Mutex::default(),
        }
    }

    /// Happens when the program begins to shut down. A block has none.
    pub(crate) fn draining(&self) -> Option<&Shared<Event>> {
        match &self.kind {
            Kind::Program { draining, .. } => Some(draining),
            Kind::Block(_) => None,
        }
    }

    pub(crate) fn ending(&self) -> Shared<Ending> {
        match &self.kind {
            Kind::Program { ending, .. } => ending.clone(),
            Kind::Block(_) => Shared::default(),
        }
    }

    /// The program begins to shut down.
    pub(crate) fn begin_draining(&self, world: &World) {
        if let Kind::Program { draining, ending } = &self.kind {
            draining.happen(world);
            ending.begin();
        }
    }

    /// Lists a task to close, unless the scope or the actor it is for closes
    /// already or `start` does not start it.
    fn serve(&self, world: &World, server: &Shared<Server>, start: impl FnOnce() -> bool) -> bool {
        let mut served = locked(&self.served);
        let over = match &server.actor {
            Some(actor) => actor.is_closed() || actor.ended.load(Ordering::Acquire),
            None => served.closing,
        };
        if over || !start() {
            return false;
        }
        served.list.push(server.clone());
        if let Some(queue) = &server.reads {
            queue.serve(server);
        }
        let late = !server.last && served.streams_closed;
        drop(served);
        if late {
            server.close(world);
        }
        true
    }

    /// Forgets a task that has ended, and closes what was started on its
    /// scope.
    fn unserve(&self, world: &World, server: &Shared<Server>) {
        let mut served = locked(&self.served);
        served.list.retain(|other| !Shared::ptr_eq(other, server));
        server.ended.store(true, Ordering::Release);
        let left = served.list.iter();
        let left = left.filter(|other| other.belongs_to(Some(server)) && !other.is_closed());
        let left: Vec<_> = left.cloned().collect();
        drop(served);
        for helper in left {
            helper.close(world);
        }
    }

    /// Closes the queues of the streams. Answers the tasks that fill them.
    pub(crate) fn close_streams(&self, world: &World) -> Vec<Shared<Task>> {
        let mut served = locked(&self.served);
        if std::mem::replace(&mut served.streams_closed, true) {
            return Vec::new();
        }
        let streams = served.list.iter().filter(|server| !server.last);
        let streams: Vec<_> = streams.cloned().collect();
        drop(served);
        for server in &streams {
            server.close(world);
        }
        streams.iter().map(|server| server.task.clone()).collect()
    }

    /// Closes the next of the actors, or of what was started on one, and
    /// answers its task. From then on none starts.
    pub(crate) fn close_next(&self, world: &World) -> Option<Shared<Task>> {
        let mut served = locked(&self.served);
        served.closing = true;
        let mut next: Option<&Shared<Server>> = None;
        while let Some(below) = served
            .list
            .iter()
            .rev()
            .find(|server| server.last && !server.is_closed() && server.belongs_to(next))
        {
            next = Some(below);
        }
        let next = next.cloned();
        drop(served);
        let next = next?;
        next.close(world);
        Some(next.task.clone())
    }

    /// The tasks that close with the actors and have not ended.
    fn unended(&self) -> Vec<Shared<Server>> {
        let served = locked(&self.served);
        let last = served.list.iter().filter(|server| server.last);
        last.cloned().collect()
    }

    /// Closes what is left at once, and cancels it. Answers the tasks.
    pub(crate) fn give_up(&self, world: &World) -> Vec<Shared<Task>> {
        let left = self.unended();
        for server in &left {
            server.close(world);
            server.task.token.cancel(world);
        }
        left.iter().map(|server| server.task.clone()).collect()
    }

    /// The next task the end of a block waits for (`ScopeFinish` in
    /// rt/concurrent.go): those whose handles are discarded, then what it
    /// closes in turn.
    pub(crate) fn next_to_finish(&self, world: &World) -> Option<Shared<Task>> {
        let Kind::Block(block) = &self.kind else {
            return None;
        };
        let next = || locked(block).finishing.pop_front();
        next()
            .or_else(|| {
                let streams = self.close_streams(world);
                locked(block).finishing.extend(streams);
                next()
            })
            .or_else(|| self.close_next(world))
            .or_else(|| Some(self.unended().first()?.task.clone()))
    }

    pub(crate) fn failed(&self) -> Vec<Shared<Task>> {
        match &self.kind {
            Kind::Block(block) => std::mem::take(&mut locked(block).failed),
            Kind::Program { .. } => Vec::new(),
        }
    }
}

/// What a program starts tasks, actors and streams on.
pub(crate) struct ConcurrentScope {
    /// What runs them.
    pub(crate) on: Shared<TaskScope>,
    /// The actor they end with, when this is an actor's scope.
    actor: Option<Shared<Server>>,
}

/// How a task is part of the scope it was started on.
pub(crate) struct Member {
    scope: Shared<ConcurrentScope>,
    /// What closes it, when its scope does.
    server: Option<Shared<Server>>,
}

impl Member {
    /// Whether the scope waits for it with the others.
    fn is_live(&self) -> bool {
        let last = self.server.as_ref().is_some_and(|server| server.last);
        !(last && self.scope.on.draining().is_some())
    }

    /// Whether `Task.spawn` started it.
    fn is_spawned(&self) -> bool {
        self.server.as_ref().is_none_or(|s| s.reads.is_none())
    }
}

impl ConcurrentScope {
    fn of(on: TaskScope) -> ConcurrentScope {
        ConcurrentScope {
            on: Shared::new(on),
            actor: None,
        }
    }

    /// The scope of a block, which ends with `under`.
    pub(crate) fn block(under: Option<&Shared<Token>>) -> ConcurrentScope {
        let token = under.map_or_else(Shared::default, Token::under);
        ConcurrentScope::of(TaskScope::new(token, Kind::Block(Mutex::default())))
    }

    pub(crate) fn program() -> ConcurrentScope {
        let kind = Kind::Program {
            draining: Shared::default(),
            ending: Shared::default(),
        };
        ConcurrentScope::of(TaskScope::new(Shared::default(), kind))
    }

    /// The scope of the actor that reads `inbox` (`TaskScopeOfActor` in
    /// rt/taskscope.go). That of one that never ran has ended.
    pub(crate) fn actor(world: &World, inbox: &Queue) -> ConcurrentScope {
        let actor = inbox.server();
        let on = actor.as_ref().and_then(|actor| actor.on.upgrade());
        match on {
            Some(on) => ConcurrentScope { on, actor },
            None => {
                let ended = ConcurrentScope::block(None);
                ended.on.token.cancel(world);
                ended
            }
        }
    }

    /// The tasks a flush of it waits for.
    pub(crate) fn spawned(&self) -> &Tally {
        let actor = self.actor.as_ref();
        actor.map_or(&self.on.spawned, |actor| &actor.spawned)
    }

    /// Makes a task of the scope, which reads a queue that the scope closes
    /// when `reads` is one. A scope that has ended starts none: the task is
    /// canceled then, and no member. The end of a block waits for a task that
    /// is `discarded`, since nothing else can.
    pub(crate) fn admit(
        self: &Shared<ConcurrentScope>,
        world: &World,
        who: Who,
        reads: Option<Shared<Queue>>,
        discarded: bool,
    ) -> (Shared<Task>, Option<Member>) {
        let on = &self.on;
        let last = match &reads {
            Some(queue) => queue.is_inbox(),
            None => self.actor.is_some(),
        };
        // The end of the program cancels its other tasks before its actors
        // close, and an actor only when it does not end in time.
        let token = match on.kind {
            Kind::Program { .. } if last => Shared::default(),
            _ => Token::under(&on.token),
        };
        let task = Shared::new(Task::new(world.number_task(), who, token));
        let server = (last || reads.is_some()).then(|| {
            Shared::new(Server {
                task: task.clone(),
                on: Shared::downgrade(on),
                reads,
                actor: self.actor.clone(),
                last,
                closed: AtomicBool::new(false),
                ended: AtomicBool::new(false),
                spawned: Tally::default(),
            })
        });
        let member = Member {
            scope: self.clone(),
            server,
        };
        let start = || {
            // The end of a block cancels it before it reads the count.
            let open = || matches!(on.kind, Kind::Program { .. }) || !on.token.is_canceled();
            !member.is_live() || on.live.enter(open)
        };
        let started = match &member.server {
            Some(server) => on.serve(world, server, start),
            None => start(),
        };
        if !started {
            task.settle(world, Ended::Canceled);
            return (task, None);
        }
        world.tasks.start();
        if member.is_spawned() {
            self.spawned().enter(|| true);
        }
        if let (Kind::Block(block), None, true) = (&on.kind, &member.server, discarded) {
            locked(block).finishing.push_back(task.clone());
        }
        (task, Some(member))
    }
}

impl Member {
    /// Ends a task of the scope.
    pub(crate) fn end(&self, world: &World, task: &Shared<Task>, ended: Ended) {
        let on = &self.scope.on;
        if let Ended::Failed(text) = &ended {
            match &on.kind {
                Kind::Block(block) => locked(block).failed.push(task.clone()),
                // Nothing may ever read it.
                Kind::Program { .. } => world.report("background task", false, text),
            }
        }
        // Whoever waits for its end sees it gone.
        world.tasks.end();
        task.settle(world, ended);
        if let Some(server) = &self.server {
            on.unserve(world, server);
        }
        if self.is_spawned() {
            self.scope.spawned().leave(world);
        }
        if self.is_live() {
            on.live.leave(world);
        }
    }
}

impl Opaque for ConcurrentScope {
    fn type_name(&self) -> &str {
        "concurrency.ConcurrentScope"
    }
}
