//! The calls that start tasks, wait for them and end blocks (internal/vm/tasks.go
//! and internal/vm/taskscopes.go), and the program's clock.

use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};

use nomi_image::Pos;
use nomi_rt::{
    Fault, Halt, Handle, Record, Shared, Step, Str, TypeDesc, Value, Values, VariantDesc,
};

use crate::frame::Ready;
use crate::function;
use crate::native::{Answer, Cx, Native, Next};
use crate::queue::queue;
use crate::scope::{Callee, Scope, Within};
use crate::served::ConcurrentScope;
use crate::task::{Ended, Event, Request, Source, Starts, Task, Wait, What};

pub(crate) fn refused(value: &Value, wanted: &str) -> Halt {
    Halt::malformed(format!("{value:?} where a {wanted} belongs"))
}

fn task(value: &Value) -> Result<Shared<Task>, Halt> {
    let task = match value {
        Value::Handle(handle) => handle.get(),
        _ => None,
    };
    task.ok_or_else(|| refused(value, "Task"))
}

fn scope(value: &Value) -> Result<Shared<ConcurrentScope>, Halt> {
    let scope = match value {
        Value::Handle(handle) => handle.get(),
        _ => None,
    };
    scope.ok_or_else(|| refused(value, "ConcurrentScope"))
}

/// The nanoseconds of a `Duration`, of which one below zero has none.
pub(crate) fn duration(value: &Value) -> Result<u64, Halt> {
    match value.as_record().map(|r| r.fields()) {
        Some([Value::Int(n)]) => Ok(u64::try_from(n.saturated()).unwrap_or(0)),
        _ => Err(refused(value, "Duration")),
    }
}

/// `Monotonic.now`.
pub(crate) fn now(cx: &mut Cx<'_>, _: Pos, _: Values) -> Result<Answer, Halt> {
    static MONOTONIC: LazyLock<Shared<TypeDesc>> = LazyLock::new(|| {
        let name = "instant.Monotonic".into();
        Shared::new(TypeDesc::distinct(name, Str::default(), false))
    });
    let now = i64::try_from(cx.world.now()).unwrap_or(i64::MAX);
    let reading = Record::new(MONOTONIC.clone(), vec![Value::Int(now.into())]);
    let malformed = || Halt::malformed("a reading of the clock");
    Ok(Answer::Value(reading.ok_or_else(malformed)?.into()))
}

/// `timer.sleep`.
pub(crate) fn sleep(cx: &mut Cx<'_>, at: Pos, time: &Value) -> Result<Answer, Halt> {
    cx.start(Waiting {
        event: None,
        until: Some(cx.world.now().saturating_add(duration(time)?)),
        what: What::Time,
        at,
        answers: [Value::Unit, Value::Unit],
    })
}

/// Waits for this many nanoseconds, or, unless the wait is `whole`, until the
/// task is canceled. The answer says nothing.
pub(crate) fn rest(cx: &Cx<'_>, at: Pos, time: u64, whole: bool) -> Next {
    let wait = Wait {
        on: None,
        until: Some(cx.world.now().saturating_add(time)),
        by: None,
        stop: None,
        what: What::Time,
        at,
    };
    match whole {
        true => wait.ask(),
        false => wait.ask_with_task(),
    }
}

/// `ConcurrentScope.flush`: the tasks that run now have all ended.
pub(crate) fn flush(cx: &mut Cx<'_>, at: Pos, of: &Value) -> Result<Answer, Halt> {
    match scope(of)?.spawned().idle() {
        None => Ok(Answer::Value(Value::Unit)),
        idle => cx.start(Waiting {
            event: idle,
            until: None,
            what: What::Flush,
            at,
            answers: [Value::Unit, Value::Unit],
        }),
    }
}

/// `timer.slept?`: whether a time passes before the program shuts down.
pub(crate) fn slept(cx: &mut Cx<'_>, at: Pos, time: &Value) -> Result<Answer, Halt> {
    let scope = cx.world.scope();
    cx.start(Waiting {
        event: scope.on.draining().cloned(),
        until: Some(cx.world.now().saturating_add(duration(time)?)),
        what: What::Time,
        at,
        answers: [Value::Bool(false), Value::Bool(true)],
    })
}

/// `Task.ended_within?`: whether a task ends before a time has passed.
pub(crate) fn ended_within(
    cx: &mut Cx<'_>,
    at: Pos,
    of: &Value,
    time: &Value,
) -> Result<Answer, Halt> {
    cx.start(Waiting {
        event: Some(task(of)?.ended.clone()),
        until: Some(cx.world.now().saturating_add(duration(time)?)),
        what: What::Task,
        at,
        answers: [Value::Bool(true), Value::Bool(false)],
    })
}

/// Waits for an event or a time, and says which came first.
struct Waiting {
    event: Option<Shared<Event>>,
    until: Option<u64>,
    what: What,
    at: Pos,
    /// The answer for the event, and the one for the time.
    answers: [Value; 2],
}

impl Native for Waiting {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let happened = match answer {
            Some(answer) => Some(matches!(answer, Value::Bool(true))),
            None if self.event.as_ref().is_some_and(|e| e.has_happened()) => Some(true),
            // A time that is over already is not waited for.
            None => (self.until.is_some_and(|until| until <= cx.world.now())).then_some(false),
        };
        if let Some(happened) = happened {
            let [event, time] = &self.answers;
            return Ok(Step::Done(if happened { event } else { time }.clone()));
        }
        let wait = Wait {
            on: self.event.clone().map(|event| event as Shared<dyn Source>),
            until: self.until,
            by: None,
            stop: None,
            what: self.what,
            at: self.at,
        };
        Ok(wait.ask_with_task())
    }
}

/// `Task.await`, and `Task.outcome` when `outcome` is set.
pub(crate) fn read(cx: &mut Cx<'_>, at: Pos, of: &Value, outcome: bool) -> Result<Answer, Halt> {
    cx.start(Reading {
        task: task(of)?,
        at,
        outcome,
        goes_on: false,
    })
}

struct Reading {
    task: Shared<Task>,
    at: Pos,
    outcome: bool,
    /// The task that reads was found not to be canceled itself.
    goes_on: bool,
}

/// What a program is told whose main line awaits a canceled task
/// (`AwaitedCanceledTaskText` in rt/concurrent.go).
const AWAITED_CANCELED: &str =
    "task canceled: `main` awaited a task that was canceled, so the remaining work was not run; \
     use `Task.outcome` to read a cancellation you asked for";

impl Native for Reading {
    fn resume(&mut self, cx: &mut Cx<'_>, _: Option<Value>) -> Result<Next, Halt> {
        let Some(ended) = self.task.outcome() else {
            let ended = self.task.ended.clone();
            return Ok(Wait::of(ended, What::Task, self.at).ask_with_task());
        };
        self.task.observed.store(true, Ordering::Release);
        Ok(match (ended, self.outcome) {
            (Ended::Completed(value), false) => Step::Done(value.clone()),
            (Ended::Failed(text), false) => return Err(Halt::Fault(Fault::settled(&**text))),
            (Ended::Canceled, false) if cx.task.is_main() => {
                return Err(Halt::Fault(Fault::new(AWAITED_CANCELED)));
            }
            (Ended::Canceled, false) => return Err(Halt::Canceled),
            // A task that was canceled too stops, and reads nothing.
            (Ended::Canceled, true) if !self.goes_on => {
                self.goes_on = true;
                Request::Rest(0).ask()
            }
            (ended, true) => Step::Done(outcome(ended)),
        })
    }
}

/// An `Outcome` of std's `tasks`.
pub(crate) fn outcome(ended: &Ended) -> Value {
    static DESCS: LazyLock<[Shared<TypeDesc>; 2]> = LazyLock::new(|| {
        let carries = |name: &str| VariantDesc::positional(name.into(), false);
        let build = |name: &str, variants| {
            Shared::new(TypeDesc::enumeration(name.into(), Str::default(), variants))
        };
        let canceled = VariantDesc::bare("Canceled".into());
        [
            build(
                "tasks.Outcome",
                vec![carries("Completed"), canceled, carries("Failed")],
            ),
            build(
                "tasks.Failure",
                vec![carries("Panicked"), carries("Trapped")],
            ),
        ]
    });
    let [outcome, failure] = &*DESCS;
    let make = |desc: &Shared<TypeDesc>, tag, fields| {
        Record::variant(desc.clone(), tag, fields).map_or(Value::Unit, Value::from)
    };
    match ended {
        Ended::Completed(value) => make(outcome, 0, vec![value.clone()]),
        Ended::Canceled => make(outcome, 1, Vec::new()),
        Ended::Failed(text) => {
            let failure = make(failure, 1, vec![Value::string(&**text)]);
            make(outcome, 2, vec![failure])
        }
    }
}

/// `concurrent.end`: the end of a block (`ScopeFinish` and `ScopeExit` in
/// rt/concurrent.go). A block that nothing is failing first lets the tasks
/// finish whose handles are discarded, and closes its streams and actors.
/// Every block then cancels the tasks that still run and waits for them.
pub(crate) fn end_block(cx: &mut Cx<'_>, at: Pos, of: &Value) -> Result<Answer, Halt> {
    cx.start(Closing {
        scope: scope(of)?,
        at,
        phase: Phase::Asking,
        failed: Vec::new(),
        halt: None,
    })
}

struct Closing {
    scope: Shared<ConcurrentScope>,
    at: Pos,
    phase: Phase,
    /// The tasks that failed before the block canceled any.
    failed: Vec<Shared<Task>>,
    /// What ended the wait for the tasks that were to finish.
    halt: Option<Halt>,
}

enum Phase {
    /// Hears whether something is failing the block.
    Asking,
    /// This task is to finish.
    Finishing(Shared<Task>),
    /// Every task is canceled.
    Exiting,
}

impl Closing {
    fn finish(&mut self, cx: &mut Cx<'_>) -> Result<Next, Halt> {
        while let Some(task) = self.scope.on.next_to_finish(cx.world) {
            if let Some(next) = self.finished(task) {
                return Ok(next);
            }
            if self.halt.is_some() {
                return self.exit(cx);
            }
        }
        self.failed = self.scope.on.failed();
        self.exit(cx)
    }

    /// Goes past a task that has ended, or waits for it.
    fn finished(&mut self, task: Shared<Task>) -> Option<Next> {
        match task.outcome() {
            None => {
                let wait = self.wait(task.ended.clone(), true);
                self.phase = Phase::Finishing(task);
                Some(wait)
            }
            // The block was stopped with it.
            Some(Ended::Canceled) if self.scope.on.token.is_canceled() => {
                self.halt = Some(Halt::Canceled);
                None
            }
            Some(_) => None,
        }
    }

    fn exit(&mut self, cx: &mut Cx<'_>) -> Result<Next, Halt> {
        self.phase = Phase::Exiting;
        self.scope.on.token.cancel(cx.world);
        if let Some(idle) = self.scope.on.live.idle() {
            return Ok(self.wait(idle, false));
        }
        if let Some(halt) = self.halt.take() {
            return Err(halt);
        }
        for task in &self.failed {
            // An `await` or an `outcome` has taken the others' failures.
            if let (false, Some(Ended::Failed(text))) =
                (task.observed.swap(true, Ordering::AcqRel), task.outcome())
            {
                return Err(Halt::Fault(Fault::settled(&**text)));
            }
        }
        Ok(Step::Done(Value::Unit))
    }

    /// Waits as the block does, which its own cancel ends when `stops` is set.
    fn wait(&self, event: Shared<Event>, stops: bool) -> Next {
        let mut wait = Wait::of(event, What::Block, self.at);
        wait.stop = stops.then(|| self.scope.on.token.clone());
        wait.ask()
    }
}

impl Native for Closing {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        match (std::mem::replace(&mut self.phase, Phase::Asking), answer) {
            (Phase::Asking, None) => Ok(Request::Failing.ask()),
            (Phase::Asking, Some(Value::Bool(true))) => self.exit(cx),
            (Phase::Asking, Some(_)) => self.finish(cx),
            (Phase::Finishing(task), _) => match self.finished(task) {
                Some(next) => Ok(next),
                None if self.halt.is_some() => self.exit(cx),
                None => self.finish(cx),
            },
            (Phase::Exiting, _) => self.exit(cx),
        }
    }

    /// The block was canceled, or no task it waits for can end.
    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        if let Phase::Exiting = self.phase {
            return Err(halt);
        }
        self.halt = Some(halt);
        self.exit(cx)
    }
}

/// Starts a task, which `Task.spawn` answers.
pub(crate) fn spawn(at: Pos, on: &Value, body: &Value, discarded: bool) -> Result<Answer, Halt> {
    Ok(Answer::Ask(Request::Start {
        scope: scope(on)?,
        body: body.clone(),
        at,
        kind: Starts::Task { discarded },
    }))
}

/// `ConcurrentScope.start_serving?(scope, inbox, body, ended)`.
pub(crate) fn start_serving(_: &mut Cx<'_>, at: Pos, args: Values) -> Result<Answer, Halt> {
    let wrong = |args: Values| Halt::malformed(format!("start_serving? of {args:?}"));
    let [on, reads, body, ended] = args.try_into().map_err(wrong)?;
    Ok(Answer::Ask(Request::Start {
        scope: scope(&on)?,
        body,
        at,
        kind: Starts::Server {
            reads: queue(&reads)?,
            ended,
        },
    }))
}

/// `ConcurrentScope.of_actor(inbox)`.
pub(crate) fn of_actor(cx: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let [inbox] = &args[..] else {
        return Err(Halt::malformed(format!("of_actor of {args:?}")));
    };
    let inbox = queue(inbox)?;
    if !inbox.is_inbox() {
        let text = "Actor.as_scope: a stream's queue names no actor";
        return Err(Halt::Fault(Fault::new(text)));
    }
    let scope = ConcurrentScope::actor(cx.world, &inbox);
    Ok(Answer::Value(Value::Handle(Handle::new(Shared::new(
        scope,
    )))))
}

/// The call that a task which serves a queue starts with: `body`, and `ended`
/// after it. `within` is what both have of the app fields.
pub(crate) fn serve(body: Value, ended: Value, within: Scope, program: bool) -> Ready {
    let serving: crate::intrinsics::Intrinsic = Arc::new(move |cx, _, _| {
        cx.start(Serving {
            body: body.clone(),
            ended: Some(ended.clone()),
            within: within.clone(),
            program,
            halt: None,
        })
    });
    Ready::Native(serving, Pos::default(), Values::None)
}

struct Serving {
    body: Value,
    /// What runs when the body has ended, until it does.
    ended: Option<Value>,
    within: Scope,
    /// It is on the program's scope, whose end closed the queue before it
    /// canceled the task. So `ended` does not run then. In a block it runs
    /// whole.
    program: bool,
    /// What ended the body.
    halt: Option<Halt>,
}

impl Serving {
    fn call(&self, function: &Value, shielded: bool) -> Result<Next, Halt> {
        let callee = Callee {
            runs: function::runs(function)?,
            within: Within::Scope(self.within.clone().shielded_when(shielded)),
        };
        Ok(Step::Call(callee, Vec::new()))
    }
}

impl Native for Serving {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        if answer.is_none() {
            return self.call(&self.body, false);
        }
        match (self.ended.take(), self.halt.take()) {
            (Some(ended), _) => self.call(&ended, !self.program),
            (None, Some(halt)) => Err(halt),
            (None, None) => Ok(Step::Done(Value::Unit)),
        }
    }

    fn fail(&mut self, _: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        match self.ended.take() {
            Some(ended) if !(self.program && halt == Halt::Canceled) => {
                self.halt = Some(halt);
                self.call(&ended, !self.program)
            }
            _ => Err(halt),
        }
    }
}

/// `Task.cancel`, which waits for nothing.
pub(crate) fn cancel(cx: &mut Cx<'_>, of: &Value) -> Result<Answer, Halt> {
    task(of)?.token.cancel(cx.world);
    Ok(Answer::Value(Value::Unit))
}

#[cfg(test)]
pub(crate) mod tests;
