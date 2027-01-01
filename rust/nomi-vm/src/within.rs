//! Calls that run with something in the place of the world: `run_on` of
//! `std::fs::host` with a file system, of `std::process::host` with a fake that
//! programs start against, and of `std::http::host` with a function that
//! answers requests. And `request_on` of `std::http::host`, which runs one that
//! a server stops when its client goes away.

use std::sync::Mutex;

use nomi_host::{stop_with, FakeProcesses, FileSystem};
use nomi_rt::{Halt, Handle, List, Opaque, Shared, Step, Value, Values, ValuesIter};

use crate::function::ask;
use crate::intrinsics::refused;
use crate::native::{Answer, Cx, Native, Next};
use crate::task::{Own, Token};
use crate::world::locked;

/// What a call may have in the place of the program's, and the tasks it
/// starts with it.
#[derive(Clone, Default)]
pub(crate) struct Replaced {
    pub(crate) files: Option<Shared<FileSystem>>,
    pub(crate) processes: Option<Shared<FakeProcesses>>,
    pub(crate) network: Option<Shared<FakeNetwork>>,
}

/// What answers a call's requests in the place of the network.
pub(crate) struct FakeNetwork {
    /// A function from a request to its answer.
    answer: Value,
    /// The requests it was given.
    answered: Mutex<Vec<Value>>,
}

impl FakeNetwork {
    pub(crate) fn of(answer: &Value) -> Shared<FakeNetwork> {
        Shared::new(FakeNetwork {
            answer: answer.clone(),
            answered: Mutex::default(),
        })
    }
}

/// `run_on(it, body, finish)` in progress: `body` runs with it, and `finish`
/// makes the answer of what that answered, without it.
struct Running {
    body: Value,
    finish: Value,
    phase: Phase,
}

enum Phase {
    /// `body` is to run with this.
    Opening(Replaced),
    /// It runs. This is to be put back.
    Running(Replaced),
    Finishing,
}

/// What the first argument of a `run_on` is a handle of.
pub(crate) fn held<T: Opaque>(it: &Value) -> Result<Shared<T>, Halt> {
    let it = match it {
        Value::Handle(handle) => handle.get(),
        _ => None,
    };
    it.ok_or_else(|| Halt::malformed("a run on something else"))
}

/// Runs `body` with what `replace` puts in place: the first argument.
pub(crate) fn run_on(
    cx: &mut Cx<'_>,
    args: Values,
    replace: impl FnOnce(&mut Replaced, &Value) -> Result<(), Halt>,
) -> Result<Answer, Halt> {
    let args = <[Value; 3]>::try_from(args).map_err(|args| refused(&args));
    let [it, body, finish] = args?;
    let mut with = cx.own.replaced.clone();
    replace(&mut with, &it)?;
    let phase = Phase::Opening(with);
    cx.start(Running {
        body,
        finish,
        phase,
    })
}

impl Native for Running {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let answer = answer.unwrap_or_default();
        match std::mem::replace(&mut self.phase, Phase::Finishing) {
            Phase::Opening(with) => {
                self.phase = Phase::Running(put(cx.own, with));
                ask(&self.body, Vec::new())
            }
            Phase::Running(before) => {
                put(cx.own, before);
                ask(&self.finish, vec![answer])
            }
            Phase::Finishing => Ok(Step::Done(answer)),
        }
    }

    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        if let Phase::Running(before) = std::mem::replace(&mut self.phase, Phase::Finishing) {
            put(cx.own, before);
        }
        Err(halt)
    }
}

fn put(own: &mut Own, replaced: Replaced) -> Replaced {
    std::mem::replace(&mut own.replaced, replaced)
}

/// Functions that run one after another, each on what the one before it
/// answered. The last one's answer is the call's.
struct Chain(ValuesIter, Vec<Value>);

impl Native for Chain {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        self.1.extend(answer);
        match self.0.next() {
            Some(function) => ask(&function, std::mem::take(&mut self.1)),
            None => Ok(Step::Done(self.1.pop().unwrap_or_default())),
        }
    }
}

/// `std::http::host.answer_on(request, found, missing)`: `found` of what the
/// fake in the network's place answers, or `missing` when there is none.
pub(crate) fn answer_on(cx: &mut Cx<'_>, args: Values) -> Result<Answer, Halt> {
    let args = <[Value; 3]>::try_from(args).map_err(|args| refused(&args));
    let [request, found, missing] = args?;
    let Some(fake) = &cx.own.replaced.network else {
        return cx.start(Chain(Values::from([missing]).into_iter(), Vec::new()));
    };
    locked(&fake.answered).push(request.clone());
    let functions = Values::from([fake.answer.clone(), found]);
    cx.start(Chain(functions.into_iter(), vec![request]))
}

/// `std::http::host.recorded_on(found)`: `found` of the requests that fake was
/// given, in order.
pub(crate) fn recorded_on(cx: &mut Cx<'_>, args: Values) -> Result<Answer, Halt> {
    let fake = cx.own.replaced.network.as_ref();
    let requests = fake.map(|fake| locked(&fake.answered).clone());
    let requests = List::onto(requests.unwrap_or_default(), List::EMPTY);
    cx.start(Chain(args.into_iter(), vec![Value::List(requests)]))
}

/// What a server stops a call with.
pub(crate) struct Stops(pub(crate) Shared<Token>);

impl Opaque for Stops {
    fn type_name(&self) -> &str {
        "http/host.Stops"
    }
}

/// `std::http::host.request_on(incoming, body, finish)` in progress: `body`
/// runs until it ends or the client of the request goes away, and `finish`
/// makes the answer of what it answered.
struct Requested {
    incoming: Value,
    body: Value,
    finish: Value,
    /// The token of the task, while `body` runs.
    task: Option<Shared<Token>>,
    finishes: bool,
}

impl Requested {
    fn end(&mut self, cx: &mut Cx<'_>) -> Result<(), Halt> {
        if let Some(task) = self.task.take() {
            cx.own.token = task;
            stop_with(&self.incoming, None)?;
        }
        Ok(())
    }
}

impl Native for Requested {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let Some(answer) = answer else {
            let token = Token::under(&cx.own.token);
            let stops = Handle::new(Shared::new(Stops(token.clone())));
            stop_with(&self.incoming, Some(stops))?;
            self.task = Some(std::mem::replace(&mut cx.own.token, token));
            return ask(&self.body, Vec::new());
        };
        if self.finishes {
            return Ok(Step::Done(answer));
        }
        self.end(cx)?;
        self.finishes = true;
        ask(&self.finish, vec![answer])
    }

    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        let halt = cx.ended_by(halt, "the handler of an HTTP request");
        self.end(cx)?;
        Err(halt)
    }
}

pub(crate) fn request_on(cx: &mut Cx<'_>, args: Values) -> Result<Answer, Halt> {
    let args = <[Value; 3]>::try_from(args).map_err(|args| refused(&args));
    let [incoming, body, finish] = args?;
    cx.start(Requested {
        incoming,
        body,
        finish,
        task: None,
        finishes: false,
    })
}
