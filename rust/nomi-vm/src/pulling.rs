//! Reads of a stream whose bytes the program makes as it is read: a function
//! that answers the next chunk, and an Iter of chunks (rt/pullreader.go).
//!
//! The read is `nomi-host`'s. It stops when it needs a chunk, and this is the
//! operation that waits for one.

use std::sync::Mutex;

use nomi_host::{Pull, Reply};
use nomi_rt::{Halt, Handle, Opaque, Shared, Step, Value};

use crate::frame::Paused;
use crate::function::call;
use crate::native::{Cx, Native, Next};
use crate::pipeline::{Out, Pipeline};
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

/// A read that waits for the program.
pub(crate) struct Pulling {
    /// `None` once it is over.
    read: Option<Pull>,
}

impl Pulling {
    pub(crate) fn new(read: Pull) -> Pulling {
        Pulling { read: Some(read) }
    }

    fn read(&self) -> Result<&Pull, Halt> {
        let over = || Halt::malformed("a read that is over");
        self.read.as_ref().ok_or_else(over)
    }

    /// The sequence it reads, or `None` when it reads a function.
    fn chunks(&self) -> Result<Option<Shared<Chunks>>, Halt> {
        Ok(match self.read()?.source() {
            Value::Handle(handle) => handle.get(),
            _ => None,
        })
    }

    /// Asks its source for the next chunk.
    fn more(&self, cx: &mut Cx<'_>) -> Result<Out, Halt> {
        let read = self.read()?;
        match self.chunks()? {
            Some(chunks) if read.closes() => locked(&chunks.0).stop(cx),
            Some(chunks) => locked(&chunks.0).ask(cx),
            None => {
                let (callee, args) = call(read.source(), Vec::new())?;
                Ok(Out::Call(callee, args))
            }
        }
    }

    /// Gives the read what its source answered. Answers what the read does,
    /// or `None` when it needs more.
    fn give(&mut self, cx: &mut Cx<'_>, chunk: &Value) -> Result<Option<Value>, Halt> {
        self.read()?;
        let reply = self.read.take().map(|read| read.answer(cx, chunk));
        Ok(match reply.transpose()? {
            Some(Reply::Value(value)) => Some(value),
            Some(Reply::Pull(read)) => {
                self.read = Some(read);
                None
            }
            None => None,
        })
    }

    /// Goes on with what its source came to, until a function must run.
    fn go(&mut self, cx: &mut Cx<'_>, mut out: Out) -> Result<Next, Halt> {
        loop {
            let chunk = match out {
                Out::Call(callee, args) => return Ok(Step::Call(callee, args)),
                Out::Item(chunk) => Some(chunk),
                Out::End(_) => None,
            };
            let prelude = &cx.program.prelude;
            let chunk = prelude.ok(prelude.option(chunk));
            if let Some(value) = self.give(cx, &chunk)? {
                return Ok(Step::Done(value));
            }
            out = self.more(cx)?;
        }
    }
}

impl Native for Pulling {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let out = match (self.chunks()?, answer) {
            (_, None) => self.more(cx)?,
            (Some(chunks), Some(answer)) => locked(&chunks.0).answer(cx, answer)?,
            (None, Some(chunk)) => match self.give(cx, &chunk)? {
                Some(value) => return Ok(Step::Done(value)),
                None => self.more(cx)?,
            },
        };
        self.go(cx, out)
    }

    /// A fault of the sequence ends it, and one of the function is the
    /// read's.
    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        match self.chunks()? {
            Some(chunks) => {
                let out = locked(&chunks.0).fail(halt)?;
                self.go(cx, out)
            }
            None => Err(halt),
        }
    }

    fn element(&mut self, cx: &mut Cx<'_>, walk: Paused, item: Value) -> Result<Next, Halt> {
        let chunks = self.chunks()?;
        let chunks = chunks.ok_or_else(|| Halt::malformed("a function that walks"))?;
        let out = locked(&chunks.0).element(cx, walk, item)?;
        self.go(cx, out)
    }
}
