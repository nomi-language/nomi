//! The queue between tasks: a stream's values and an actor's messages
//! (rt/queue.go, with rt/streamqueue.go and rt/actorinbox.go over it).
//!
//! Values leave in the order they were put. A put into a full queue and a take
//! from an empty one stand in line under the number the scheduler holds their
//! run by, and the other side answers the first of them. The scheduler says
//! whether that run still waits, so a take that was canceled is never given a
//! value, and the value goes to the next in line.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, Weak};

use nomi_image::Pos;
use nomi_rt::{Fault, Halt, Handle, List, Opaque, Shared, Value};

use crate::concurrency::{duration, refused};
use crate::native::{Answer, Cx};
use crate::served::Server;
use crate::task::{Request, Source, Wait, WaitId, What};
use crate::world::{locked, World};

pub(crate) struct Queue {
    /// How many values it holds before a put waits. With none, every put
    /// waits for a take.
    size: usize,
    /// What a take of an actor's inbox answers when it is closed and empty. A
    /// stream's queue has none, and answers a List of one value or of none.
    closing: Option<Value>,
    /// The process's signals put its values, which no task waits to do.
    fed: bool,
    line: Mutex<Line>,
    /// The task that a scope has read it.
    server: OnceLock<Weak<Server>>,
}

#[derive(Default)]
struct Line {
    values: VecDeque<Value>,
    closed: bool,
    takes: VecDeque<WaitId>,
    puts: VecDeque<(WaitId, Value)>,
}

impl Queue {
    fn new(size: usize, closing: Option<Value>) -> Queue {
        Queue {
            size,
            closing,
            fed: false,
            line: Mutex::default(),
            server: OnceLock::new(),
        }
    }

    /// One for the process's signals, with no room for a value but the last of
    /// each signal.
    pub(crate) fn fed() -> Queue {
        let fed = true;
        Queue {
            fed,
            ..Queue::new(0, None)
        }
    }

    pub(crate) fn is_inbox(&self) -> bool {
        self.closing.is_some()
    }

    fn is_closed(&self) -> bool {
        locked(&self.line).closed
    }

    /// A queue is served once.
    pub(crate) fn serve(&self, server: &Shared<Server>) {
        let _ = self.server.set(Shared::downgrade(server));
    }

    pub(crate) fn server(&self) -> Option<Shared<Server>> {
        self.server.get()?.upgrade()
    }

    /// Puts a value when that need not wait, and answers whether the queue
    /// was open. `None` when it is full.
    fn try_put(&self, world: &World, value: &Value) -> Option<bool> {
        let mut line = locked(&self.line);
        if line.closed {
            return Some(false);
        }
        self.place(world, &mut line, value).then_some(true)
    }

    /// Gives a value to a take that waits, or keeps it when there is room.
    fn place(&self, world: &World, line: &mut Line, value: &Value) -> bool {
        while let Some(id) = line.takes.pop_front() {
            if world.answer(id, self.taken(Some(value.clone()))) {
                return true;
            }
        }
        let room = line.values.len() < self.size;
        if room {
            line.values.push_back(value.clone());
        }
        room
    }

    /// Puts a value at once, past the queue's size when it is full. A closed
    /// queue drops it, unless whoever still empties the queue is to have it.
    pub(crate) fn push(&self, world: &World, value: Value, when_closed: bool) {
        let mut line = locked(&self.line);
        if (when_closed || !line.closed) && !self.place(world, &mut line, &value) {
            line.values.push_back(value);
        }
    }

    /// Puts a value of a feed's at once, unless that very value has not been
    /// taken since it was put before, or the queue is closed.
    pub(crate) fn feed(&self, world: &World, value: Value) {
        let is_it = |waiting: &Value| match (waiting, &value) {
            (Value::Record(waiting), Value::Record(value)) => Shared::ptr_eq(waiting, value),
            _ => false,
        };
        let mut line = locked(&self.line);
        if line.closed || line.values.iter().any(is_it) {
            return;
        }
        if !self.place(world, &mut line, &value) {
            line.values.push_back(value);
        }
    }

    /// The next value, or that there is none and will be none. `None` when a
    /// take must wait.
    fn next(&self, world: &World, line: &mut Line) -> Option<Option<Value>> {
        let mut first = line.values.pop_front();
        while line.values.len() < self.size || first.is_none() {
            let Some((id, value)) = line.puts.pop_front() else {
                break;
            };
            if !world.answer(id, Value::Bool(true)) {
                continue;
            }
            match first {
                None => first = Some(value),
                Some(_) => line.values.push_back(value),
            }
        }
        match first {
            Some(value) => Some(Some(value)),
            None => line.closed.then_some(None),
        }
    }

    /// What a take answers for the value it took.
    fn taken(&self, value: Option<Value>) -> Value {
        match (value, &self.closing) {
            (Some(message), Some(_)) => message,
            (None, Some(closing)) => closing.clone(),
            (value, None) => Value::List(List::onto(value, List::EMPTY)),
        }
    }

    /// Takes no more values. Those it holds are still to be taken.
    pub(crate) fn close(&self, world: &World) {
        let mut line = locked(&self.line);
        line.closed = true;
        for id in std::mem::take(&mut line.takes) {
            world.answer(id, self.taken(None));
        }
        for (id, _) in std::mem::take(&mut line.puts) {
            world.answer(id, Value::Bool(false));
        }
    }

    /// The end of the program closes it, so something other than a task can
    /// end a wait for it.
    fn closes_with_the_program(&self) -> bool {
        let server = self.server();
        server.is_some_and(|server| server.on_program()) && !self.is_closed()
    }
}

/// A take, which waits for a value.
impl Source for Queue {
    fn list(&self, world: &World, id: WaitId) {
        let mut line = locked(&self.line);
        match self.next(world, &mut line) {
            None => line.takes.push_back(id),
            Some(value) => {
                if !world.answer(id, self.taken(value.clone())) {
                    if let Some(value) = value {
                        line.values.push_front(value);
                    }
                }
            }
        }
    }

    fn unlist(&self, id: WaitId) {
        locked(&self.line).takes.retain(|&waiting| waiting != id);
    }

    fn ends_from_outside(&self) -> bool {
        self.fed && !self.is_closed() || self.closes_with_the_program()
    }
}

/// A put, which waits for room.
struct Putting {
    queue: Shared<Queue>,
    value: Value,
}

impl Source for Putting {
    fn list(&self, world: &World, id: WaitId) {
        let mut line = locked(&self.queue.line);
        if line.closed {
            world.answer(id, Value::Bool(false));
        } else if self.queue.place(world, &mut line, &self.value) {
            // A cancel that comes just now comes after the put.
            world.answer(id, Value::Bool(true));
        } else {
            line.puts.push_back((id, self.value.clone()));
        }
    }

    fn unlist(&self, id: WaitId) {
        let mut line = locked(&self.queue.line);
        line.puts.retain(|(waiting, _)| *waiting != id);
    }

    fn ends_from_outside(&self) -> bool {
        self.queue.closes_with_the_program()
    }
}

impl Opaque for Queue {
    fn type_name(&self) -> &str {
        match self.is_inbox() {
            true => "actors/host.Inbox",
            false => "streams/host.Queue",
        }
    }

    fn take_values(&mut self) -> Vec<Value> {
        let line = std::mem::take(&mut *locked(&self.line));
        let waiting = line.puts.into_iter().map(|(_, value)| value);
        let values = line.values.into_iter().chain(waiting);
        values.chain(self.closing.take()).collect()
    }
}

pub(crate) fn queue(value: &Value) -> Result<Shared<Queue>, Halt> {
    let queue = match value {
        Value::Handle(handle) => handle.get(),
        _ => None,
    };
    queue.ok_or_else(|| refused(value, "Queue"))
}

fn operands<const N: usize>(args: Vec<Value>) -> Result<[Value; N], Halt> {
    let wrong = |args: Vec<Value>| Halt::malformed(format!("a queue called with {args:?}"));
    args.try_into().map_err(wrong)
}

fn made(queue: Queue) -> Result<Answer, Halt> {
    Ok(Answer::Value(Value::Handle(Handle::new(Shared::new(
        queue,
    )))))
}

/// `Queue.new(capacity)`.
pub(crate) fn new_queue(_: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [capacity] = operands(args)?;
    let Value::Int(capacity) = &capacity else {
        return Err(refused(&capacity, "capacity"));
    };
    match capacity.as_i64().map(usize::try_from) {
        Some(Ok(size)) => made(Queue::new(size, None)),
        _ => Err(Halt::Fault(Fault::new(format!(
            "Queue.new: a capacity of {capacity} values"
        )))),
    }
}

/// `Inbox.new(size, closed)`.
pub(crate) fn new_inbox(_: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    match operands(args)? {
        [Value::Int(size), closing] => {
            let size = usize::try_from(size.saturated()).unwrap_or(0);
            made(Queue::new(size, Some(closing)))
        }
        [size, _] => Err(refused(&size, "size")),
    }
}

/// `put?`, which waits for room.
pub(crate) fn put(cx: &mut Cx<'_>, at: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on, value] = operands(args)?;
    let queue = queue(&on)?;
    if let Some(open) = queue.try_put(cx.world, &value) {
        return Ok(Answer::Value(Value::Bool(open)));
    }
    let what = match queue.is_inbox() {
        true => What::InboxRoom,
        false => What::StreamRoom,
    };
    let wait = Wait::of(Shared::new(Putting { queue, value }), what, at);
    Ok(Answer::Ask(Request::Wait(wait, true)))
}

/// `Inbox.put_now`, which does not wait.
pub(crate) fn put_now(cx: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on, value] = operands(args)?;
    let queued = match queue(&on)?.try_put(cx.world, &value) {
        Some(false) => None,
        queued => Some(Value::Bool(queued.is_some())),
    };
    Ok(Answer::Value(cx.program.prelude.option(queued)))
}

/// `Inbox.put_after(inbox, delay, message)`, which no task waits for.
pub(crate) fn put_after(cx: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on, delay, value] = operands(args)?;
    let queue = queue(&on)?;
    match duration(&delay)? {
        0 => queue.push(cx.world, value, false),
        delay if !queue.is_closed() => cx.world.put_after(delay, queue, value),
        _ => {}
    }
    Ok(Answer::Value(Value::Unit))
}

/// `Inbox.hand_back`.
pub(crate) fn hand_back(cx: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on, value] = operands(args)?;
    queue(&on)?.push(cx.world, value, true);
    Ok(Answer::Value(Value::Unit))
}

/// `take`, which waits for a value.
pub(crate) fn take(cx: &mut Cx<'_>, at: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on] = operands(args)?;
    let queue = queue(&on)?;
    let next = queue.next(cx.world, &mut locked(&queue.line));
    if let Some(value) = next {
        return Ok(Answer::Value(queue.taken(value)));
    }
    let what = match queue.is_inbox() {
        true => What::Message,
        false => What::StreamValue,
    };
    Ok(Answer::Ask(Request::Wait(Wait::of(queue, what, at), true)))
}

pub(crate) fn close(cx: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on] = operands(args)?;
    queue(&on)?.close(cx.world);
    Ok(Answer::Value(Value::Unit))
}

/// `Queue.closed?`.
pub(crate) fn closed(_: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on] = operands(args)?;
    Ok(Answer::Value(Value::Bool(queue(&on)?.is_closed())))
}

/// `closer`. The closing end of a queue is the queue.
pub(crate) fn closer(_: &mut Cx<'_>, _: Pos, args: Vec<Value>) -> Result<Answer, Halt> {
    let [on] = operands(args)?;
    Ok(Answer::Value(on))
}

#[cfg(test)]
mod tests;
