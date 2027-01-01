//! The answer of one call to an actor.
//!
//! The caller waits on a slot, and the function that the actor runs for the
//! call fills it. A caller that leaves withdraws the call: one still queued
//! never runs, and one that runs is stopped, by a token that is under the
//! actor's own.

use std::sync::Mutex;

use nomi_image::Pos;
use nomi_rt::{Fault, Halt, Handle, Opaque, Shared, Step, Value, Values};

use crate::concurrency::{outcome, refused};
use crate::function::ask;
use crate::native::{Answer, Cx, Native, Next};
use crate::task::{Ended, Request, Source, Token, Wait, WaitId, What};
use crate::world::{locked, World};

#[derive(Default)]
struct Slot(Mutex<Call>);

#[derive(Default)]
struct Call {
    stands: Stands,
    /// The answer, or why there is none when `refused` is set.
    value: Value,
    refused: bool,
    /// The caller, while it waits.
    caller: Option<WaitId>,
    /// What stops the function that runs for the call.
    running: Option<Shared<Token>>,
    /// The caller left while the function ran, before it answered.
    stopped: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stands {
    /// There is no answer, and the caller wants one.
    #[default]
    Waiting,
    /// There is one that the caller has not taken.
    Answered,
    Taken,
    Withdrawn,
}

impl Slot {
    /// Gives the caller its answer. False when nobody will read it and the
    /// actor keeps what the function did.
    fn fill(&self, world: &World, value: Value, refused: bool) -> bool {
        let mut call = locked(&self.0);
        match call.stands {
            Stands::Waiting => {
                (call.value, call.refused) = (value, refused);
                let caller = call.caller.take();
                let read = caller.is_some_and(|id| world.answer(id, Value::Bool(!refused)));
                call.stands = match read {
                    true => Stands::Taken,
                    false => Stands::Answered,
                };
                true
            }
            Stands::Withdrawn => call.stopped,
            Stands::Answered | Stands::Taken => false,
        }
    }

    /// The caller leaves. True when it leaves an answer behind.
    fn withdraw(&self, world: &World) -> bool {
        let mut call = locked(&self.0);
        let before = std::mem::replace(&mut call.stands, Stands::Withdrawn);
        let running = call.running.clone().filter(|_| before == Stands::Waiting);
        call.stopped |= running.is_some();
        let left = matches!(before, Stands::Answered | Stands::Taken) && !call.refused;
        drop(call);
        if let Some(token) = running {
            token.cancel(world);
        }
        left
    }

    /// Lets a function run for the call, unless the caller has left.
    fn begin(&self, token: &Shared<Token>) -> bool {
        let mut call = locked(&self.0);
        let begins = call.stands != Stands::Withdrawn;
        call.running = begins.then(|| token.clone());
        begins
    }

    /// The function has ended. Answers whether the caller stopped it.
    fn end(&self) -> bool {
        let mut call = locked(&self.0);
        call.running = None;
        call.stopped
    }
}

/// The caller's wait, which answers whether the call was not refused.
impl Source for Slot {
    fn list(&self, world: &World, id: WaitId) {
        let mut call = locked(&self.0);
        if call.stands == Stands::Waiting {
            call.caller = Some(id);
        } else if world.answer(id, Value::Bool(!call.refused)) {
            call.stands = Stands::Taken;
        }
    }

    fn unlist(&self, id: WaitId) {
        // The caller may wait again already.
        locked(&self.0).caller.take_if(|caller| *caller == id);
    }
}

impl Opaque for Slot {
    fn type_name(&self) -> &str {
        "actors/host.Slot"
    }

    fn take_values(&mut self) -> Vec<Value> {
        vec![std::mem::take(&mut locked(&self.0).value)]
    }
}

/// `Slot.run`: runs a function in the actor's own task and answers how it
/// ended.
struct Running {
    slot: Shared<Slot>,
    body: Value,
    /// The token of the actor, while the function runs.
    actor: Option<Shared<Token>>,
}

/// What the caller is told when the function awaits a canceled task. There is no
/// task that it ends: the actor goes on.
const AWAITED_CANCELED: &str =
    "task canceled: the function given to the actor awaited a task that was canceled, so it did \
     not finish; use `Task.outcome` to read a cancellation you asked for";

impl Running {
    fn end(&mut self, cx: &mut Cx<'_>, ended: Ended) -> Next {
        if let Some(actor) = self.actor.take() {
            cx.own.token = actor;
        }
        Step::Done(outcome(match self.slot.end() {
            true => &Ended::Canceled,
            false => &ended,
        }))
    }
}

impl Native for Running {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        if let Some(value) = answer {
            return Ok(self.end(cx, Ended::Completed(value)));
        }
        let token = Token::under(&cx.own.token);
        if !self.slot.begin(&token) {
            return Ok(Step::Done(outcome(&Ended::Canceled)));
        }
        self.actor = Some(std::mem::replace(&mut cx.own.token, token));
        ask(&self.body, Vec::new())
    }

    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        let ended = match &halt {
            Halt::Fault(fault) => Ended::Failed(fault.to_string()),
            // Neither its caller nor a cancel of the actor stopped it.
            Halt::Canceled if !cx.own.token.is_canceled() => {
                Ended::Failed(AWAITED_CANCELED.to_owned())
            }
            _ => Ended::Canceled,
        };
        let next = self.end(cx, ended);
        // A cancel of the actor itself is no answer.
        match halt == Halt::Canceled && cx.own.token.is_canceled() {
            true => Err(halt),
            false => Ok(next),
        }
    }
}

fn slot(value: &Value) -> Result<Shared<Slot>, Halt> {
    let slot = match value {
        Value::Handle(handle) => handle.get(),
        _ => None,
    };
    slot.ok_or_else(|| refused(value, "Slot"))
}

fn operands<const N: usize>(args: Values) -> Result<(Shared<Slot>, [Value; N]), Halt> {
    let wrong = |args: &[Value]| Halt::malformed(format!("a slot called with {args:?}"));
    let mut args = args.into_iter();
    let on = args.next().ok_or_else(|| wrong(&[]))?;
    let rest: Vec<Value> = args.collect();
    Ok((slot(&on)?, rest.try_into().map_err(|r: Vec<_>| wrong(&r))?))
}

pub(crate) fn new(_: &mut Cx<'_>, _: Pos, _: Values) -> Result<Answer, Halt> {
    let slot = Handle::new(Shared::new(Slot::default()));
    Ok(Answer::Value(Value::Handle(slot)))
}

/// `Slot.answer?`.
pub(crate) fn answer(cx: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let (slot, [value]) = operands(args)?;
    let kept = slot.fill(cx.world, value, false);
    Ok(Answer::Value(Value::Bool(kept)))
}

pub(crate) fn refuse(cx: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let (slot, [error]) = operands(args)?;
    slot.fill(cx.world, error, true);
    Ok(Answer::Value(Value::Unit))
}

/// `Slot.wait?`.
pub(crate) fn wait(_: &mut Cx<'_>, at: Pos, args: Values) -> Result<Answer, Halt> {
    let (slot, []) = operands(args)?;
    let mut call = locked(&slot.0);
    match call.stands {
        Stands::Answered => {
            call.stands = Stands::Taken;
            Ok(Answer::Value(Value::Bool(!call.refused)))
        }
        Stands::Waiting => {
            drop(call);
            let wait = Wait::of(slot, What::Reply, at);
            Ok(Answer::Ask(Request::Wait(wait, true)))
        }
        Stands::Taken | Stands::Withdrawn => {
            let text = "Slot.wait?: the call has no answer to give";
            Err(Halt::Fault(Fault::new(text)))
        }
    }
}

pub(crate) fn value(_: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let (slot, []) = operands(args)?;
    let value = locked(&slot.0).value.clone();
    Ok(Answer::Value(value))
}

/// `Slot.withdraw?`.
pub(crate) fn withdraw(cx: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let (slot, []) = operands(args)?;
    Ok(Answer::Value(Value::Bool(slot.withdraw(cx.world))))
}

pub(crate) fn run(cx: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let (slot, [body]) = operands(args)?;
    cx.start(Running {
        slot,
        body,
        actor: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever ends a wait takes it off the slot, and may do it late.
    #[test]
    fn a_wait_that_is_over_leaves_the_next_one_listed() {
        let slot = Slot::default();
        locked(&slot.0).caller = Some(2);
        slot.unlist(1);
        assert_eq!(locked(&slot.0).caller, Some(2));
        slot.unlist(2);
        assert_eq!(locked(&slot.0).caller, None);
    }
}
