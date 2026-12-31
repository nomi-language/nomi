//! Host functions that wait: a read or a write of a stream whose bytes the
//! program makes or takes, one of an Iter of chunks, a wait for some time and
//! one for a socket (rt/pullreader.go, rt/pushwriter.go).
//!
//! The operation is `nomi-host`'s. It stops and says what it waits for, and
//! this is what waits for that.

use std::sync::Mutex;

use nomi_host::{Ask, Reply, Wants};
use nomi_image::Pos;
use nomi_rt::{Halt, Handle, Opaque, Shared, Step, Value};

use crate::concurrency::rest;
use crate::frame::Paused;
use crate::function::ask;
use crate::native::{Cx, Native, Next};
use crate::pipeline::{Out, Pipeline};
use crate::scope::Within;
use crate::task::{Wait, What};
use crate::world::locked;

/// The sequence behind `Reader.from_chunks`, as far as the reads of the
/// reader have run it.
pub(crate) struct Chunks(Mutex<Pipeline>);

impl Opaque for Chunks {
    fn type_name(&self) -> &str {
        "io.Chunks"
    }
}

impl Chunks {
    pub(crate) fn of(seq: Value) -> Value {
        let run = Mutex::new(Pipeline::new(seq));
        Value::Handle(Handle::new(Shared::new(Chunks(run))))
    }
}

/// A host function that waits for the program.
pub(crate) struct Asking {
    /// `None` once it is over.
    ask: Option<Ask>,
    at: Pos,
}

/// What it waits for has come to.
enum Came {
    /// Nothing yet. This must run first.
    Later(Next),
    /// The answer.
    Now(Value),
    /// A failure, which the operation may go on after.
    Failed(Halt),
}

impl Asking {
    pub(crate) fn new(ask: Ask, at: Pos) -> Asking {
        let ask = Some(ask);
        Asking { ask, at }
    }

    fn wants(&self) -> Result<&Wants, Halt> {
        let over = || Halt::malformed("a host function that is over");
        Ok(self.ask.as_ref().ok_or_else(over)?.wants())
    }

    /// The sequence it waits for a chunk of.
    fn chunks(&self) -> Result<Option<Shared<Chunks>>, Halt> {
        Ok(match self.wants()? {
            Wants::Chunk(handle) | Wants::End(handle) => {
                let chunks = match handle {
                    Value::Handle(handle) => handle.get(),
                    _ => None,
                };
                Some(chunks.ok_or_else(|| Halt::malformed("a reader of no sequence"))?)
            }
            Wants::Call(..) | Wants::Time(_) | Wants::Outside(_) | Wants::Whole(_) => None,
        })
    }

    /// Asks for what it waits for.
    fn want(&self, cx: &mut Cx<'_>) -> Result<Came, Halt> {
        let (wants, whole) = match self.wants()? {
            Wants::Whole(wants) => (&**wants, true),
            wants => (wants, false),
        };
        let out = match (wants, self.chunks()?) {
            (Wants::Call(function, args), _) => {
                let mut next = ask(function, args.clone())?;
                if let (Step::Call(callee, _), true) = (&mut next, whole) {
                    callee.within = Within::Shielded;
                }
                return Ok(Came::Later(next));
            }
            (Wants::Time(time), _) => return Ok(Came::Later(rest(cx, self.at, *time, whole))),
            (Wants::Outside(outside), _) => {
                let mut wait = Wait::of(cx.own.signal(cx.world), What::Outside, self.at);
                wait.by = outside.until;
                return Ok(Came::Later(match whole {
                    true => wait.ask(),
                    false => wait.ask_with_task(),
                }));
            }
            (Wants::Chunk(_), Some(chunks)) => locked(&chunks.0).ask(cx)?,
            (Wants::End(_), Some(chunks)) => locked(&chunks.0).stop(cx)?,
            (Wants::Whole(_), _) | (_, None) => {
                return Err(Halt::malformed("a reader of no sequence"));
            }
        };
        Ok(Asking::came(cx, out))
    }

    /// What a sequence came to, as the answer of a function.
    fn came(cx: &mut Cx<'_>, out: Out) -> Came {
        let chunk = match out {
            Out::Call => return cx.asked().map_or_else(Came::Failed, Came::Later),
            Out::Item(chunk) => Some(chunk),
            Out::End(_) => None,
        };
        let prelude = &cx.program.prelude;
        Came::Now(prelude.ok(prelude.option(chunk)))
    }

    /// Goes on with what it waits for, until that must run.
    fn go(&mut self, cx: &mut Cx<'_>, mut came: Came) -> Result<Next, Halt> {
        loop {
            if let Came::Later(next) = came {
                return Ok(next);
            }
            cx.world.may_block();
            let reply = self.ask.take().map(|ask| match came {
                Came::Failed(halt) => ask.fail(cx, halt),
                Came::Now(answer) => ask.answer(cx, &answer),
                Came::Later(_) => Err(Halt::malformed("an answer that is not there")),
            });
            match reply.transpose()? {
                Some(Reply::Value(value)) => return Ok(Step::Done(value)),
                Some(Reply::Ask(ask)) => self.ask = Some(ask),
                None => return Err(Halt::malformed("a host function that is over")),
            }
            came = self.want(cx)?;
        }
    }
}

impl Native for Asking {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let came = match (answer, self.chunks()?) {
            (None, _) => self.want(cx)?,
            (Some(answer), None) => Came::Now(answer),
            (Some(answer), Some(chunks)) => {
                let out = locked(&chunks.0).answer(cx, answer)?;
                Asking::came(cx, out)
            }
        };
        self.go(cx, came)
    }

    /// A fault of the sequence ends it, and one of the function is the
    /// operation's.
    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        let came = match self.chunks()? {
            Some(chunks) => {
                let out = locked(&chunks.0).fail(cx, halt)?;
                Asking::came(cx, out)
            }
            None => Came::Failed(halt),
        };
        self.go(cx, came)
    }

    fn element(&mut self, cx: &mut Cx<'_>, walk: Paused, item: Value) -> Result<Next, Halt> {
        let chunks = self.chunks()?;
        let chunks = chunks.ok_or_else(|| Halt::malformed("a function that walks"))?;
        let out = locked(&chunks.0).element(cx, walk, item)?;
        let came = Asking::came(cx, out);
        self.go(cx, came)
    }
}
