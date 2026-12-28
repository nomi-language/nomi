//! The bodies of `http/host`'s messages as they are read: a limit on one, and
//! one read whole.

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Value};

use crate::ask::{begin, Operation, Turn};
use crate::io_error::{Did, IoError};
use crate::streams::{Chunks, Reader, Stage, CHUNK};
use crate::value::Answer;
use crate::{argument, Acting, Context, Reply};

/// The name of a request's body in its errors.
const REQUEST: &str = "<request>";

/// How many bytes a program asks for at most. No stream is longer than what
/// counts them.
fn most(count: &Int) -> usize {
    usize::try_from(count.saturated().max(0)).unwrap_or(usize::MAX)
}

/// A body that fails once more than so many bytes of it are read.
struct Limited {
    from: Chunks,
    /// `None` when it has failed.
    left: Option<usize>,
}

impl Stage for Limited {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        // One more says that there are too many.
        let read = match self.left {
            Some(left) => {
                let max = left.saturating_add(1).min(CHUNK);
                self.from.next(cx, max, answer)?
            }
            None => Turn::Done(Ok(Some(Vec::new()))),
        };
        let Turn::Done(Ok(Some(mut chunk))) = read else {
            return Ok(read);
        };
        let left = self.left.unwrap_or_default();
        self.left = self.left.and(left.checked_sub(chunk.len()));
        Ok(Turn::Done(match self.left {
            None if left == 0 => Err(IoError::other("read", REQUEST, "unknown")),
            None => {
                chunk.truncate(left);
                Ok(Some(chunk))
            }
            Some(_) => Ok(Some(chunk)),
        }))
    }
}

/// A body read until its end, or until so many bytes of it are.
struct AtMost {
    from: Chunks,
    left: usize,
    read: Vec<u8>,
}

impl Operation for AtMost {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        let mut failed = None;
        while self.left > 0 {
            match self.from.next(cx, self.left.min(CHUNK), answer.take())? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Ok(Some(chunk))) => {
                    self.left -= chunk.len();
                    self.read.extend(chunk);
                }
                Turn::Done(Ok(None)) => break,
                Turn::Done(Err(error)) => {
                    failed = Some(error.value()?);
                    break;
                }
            }
        }
        let read = Bytes::from(&self.read[..]);
        Ok(Turn::Done((read, failed).answer()))
    }
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.limit_body" => |_, a| {
            let limited = Limited {
                from: Chunks::of(argument(a, 0)?),
                left: Some(most(argument(a, 1)?)),
            };
            Ok(Reply::Value(Reader::through(REQUEST, limited).answer()))
        },
        "http/host.read_at_most" => |cx, a| {
            let read = AtMost {
                from: Chunks::of(argument(a, 0)?),
                left: most(argument(a, 1)?),
                read: Vec::new(),
            };
            begin(cx, read)
        },
        _ => return None,
    })
}
