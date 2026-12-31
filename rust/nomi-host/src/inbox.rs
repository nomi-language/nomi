//! What comes over a connection that carries HTTP/1.1: octets that are not
//! read yet, and a message's body out of them.
//!
//! Nothing here waits. What cannot go on says so, and what whoever asked is to
//! wait for.

use std::io::ErrorKind;
use std::task::Waker;

use nomi_rt::{Halt, Shared};

use crate::ask::{Outside, Turn, Wants};
use crate::connection::{Line, Put, Way};
use crate::http1::{flat, Decoder, Piece};
use crate::io_error::{Did, IoError, CLOSED};
use crate::streams::CHUNK;

/// How much one look at a connection takes.
const LOOK: usize = 16 << 10;

/// The octets of a connection that have come and are not read.
#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) held: Vec<u8>,
    /// Whether no more come.
    pub(crate) ended: bool,
}

impl Inbox {
    /// Takes what has come, and answers whether that is anything, the end too.
    pub(crate) fn fill(&mut self, line: &Line) -> std::io::Result<bool> {
        if self.ended {
            return Ok(false);
        }
        let mut chunk = [0; LOOK];
        match line.read(&mut chunk) {
            Ok(0) => self.ended = true,
            Ok(count) => self.held.extend_from_slice(&chunk[..count]),
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::Interrupted => return Ok(false),
                _ => {
                    self.ended = true;
                    return Err(error);
                }
            },
        }
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Coming,
    /// All of it is read.
    Read,
    /// It broke off.
    Broken,
}

/// The body of a request as it comes, over either version of HTTP.
pub(crate) trait Arrives: Send {
    /// What it has for a reader of this name: its next octets, or `None` at the
    /// end. `waker` is of whoever waits for them.
    fn chunk(&mut self, name: &str, waker: &Waker) -> Turn<Did<Option<Vec<u8>>>>;

    fn trailers(&self) -> Result<Vec<String>, Halt>;

    /// Whether the other end is gone, as far as can be told.
    fn is_left(&mut self) -> bool;

    /// A wait for the other end to go, once `is_left` said that it is there. It
    /// is `None` when `waker` is told of the end of the body instead, or when
    /// there is nothing to find out.
    fn wait_left(&mut self, waker: &Waker) -> Option<Outside>;

    /// What was read past the body. There is no more of it here.
    fn rest(&mut self) -> Inbox;
}

/// The body of a message on its way over a connection.
pub(crate) struct Body {
    line: Shared<Line>,
    inbox: Inbox,
    framing: Decoder,
    stands: Stands,
    /// Whether the program has closed it, which leaves the rest to be read
    /// by what the connection serves next.
    closed: bool,
    /// Whether the message has none. Such a body stays at its end when it is
    /// closed (Go's `http.NoBody`).
    absent: bool,
    /// What the other end waits for before it sends the body.
    invites: Option<Put>,
    /// Who is told when no more of it comes.
    ends: Option<Waker>,
}

impl Body {
    /// The body that comes after what `inbox` was read of. `invited` is what
    /// the other end waits for, sent when the body is first asked for.
    pub(crate) fn new(
        line: &Shared<Line>,
        inbox: Inbox,
        framing: Decoder,
        invited: Option<&[u8]>,
    ) -> Body {
        Body {
            line: line.clone(),
            inbox,
            stands: match framing.is_done() {
                true => Stands::Read,
                false => Stands::Coming,
            },
            absent: framing.is_done(),
            framing,
            closed: false,
            invites: invited.map(|text| Put::new(line, text.to_vec())),
            ends: None,
        }
    }

    /// No more of it comes.
    fn stand(&mut self, stands: Stands) {
        self.stands = stands;
        if let Some(waker) = self.ends.take() {
            waker.wake();
        }
    }

    /// What it waits for when it has nothing.
    pub(crate) fn wait(&self, waker: &Waker) -> Outside {
        match &self.invites {
            Some(put) => put.wait(waker),
            None => self.line.wait(Way::Read, waker),
        }
    }

    pub(crate) fn is_read(&self) -> bool {
        self.stands == Stands::Read
    }

    /// Whether the other end still waits to be asked for it.
    pub(crate) fn uninvite(&mut self) -> bool {
        self.invites.take().is_some()
    }

    /// Leaves the program nothing more to read of it.
    pub(crate) fn close(&mut self) {
        self.closed = true;
    }

    pub(crate) fn left(&self) -> Option<u64> {
        self.framing.left()
    }

    /// Up to `max` octets, or none at the end. It fails with `WouldBlock`
    /// when they have not come.
    pub(crate) fn next(&mut self, max: usize) -> std::io::Result<Vec<u8>> {
        if self.stands == Stands::Read {
            return Ok(Vec::new());
        }
        if let Some(put) = &mut self.invites {
            match put.go() {
                None => return Err(ErrorKind::WouldBlock.into()),
                // The other end is gone, which the read finds out.
                Some(_) => self.invites = None,
            }
        }
        loop {
            let inbox = &mut self.inbox;
            match self.framing.next(&mut inbox.held, inbox.ended, max) {
                Ok(Piece::Octets(octets)) => {
                    // The end of a body of a known length is there at once.
                    if self.framing.left() == Some(0) {
                        self.stand(Stands::Read);
                    }
                    return Ok(octets);
                }
                Ok(Piece::End) => {
                    self.stand(Stands::Read);
                    return Ok(Vec::new());
                }
                Ok(Piece::More) => {}
                Err(error) => {
                    // One that ends before its length says so once. Reading on
                    // finds its end.
                    self.stand(match self.framing.left() {
                        Some(_) => Stands::Read,
                        None => Stands::Broken,
                    });
                    return Err(error);
                }
            }
            match inbox.fill(&self.line) {
                Ok(true) => {}
                Ok(false) => return Err(ErrorKind::WouldBlock.into()),
                Err(error) => {
                    self.stand(Stands::Broken);
                    return Err(error);
                }
            }
        }
    }

    /// Reads and drops at most `most` more octets, less with each call, and
    /// answers whether that was all of the body, or `None` when it goes on.
    pub(crate) fn drain(&mut self, most: &mut u64) -> Option<bool> {
        loop {
            if self.stands != Stands::Coming {
                return Some(self.stands == Stands::Read);
            }
            match self.next(LOOK) {
                Ok(octets) => match most.checked_sub(octets.len() as u64) {
                    Some(left) => *most = left,
                    None => return Some(false),
                },
                Err(error) if error.kind() == ErrorKind::WouldBlock => return None,
                Err(_) => return Some(false),
            }
        }
    }
}

impl Arrives for Body {
    fn chunk(&mut self, name: &str, waker: &Waker) -> Turn<Did<Option<Vec<u8>>>> {
        if self.closed && !self.absent {
            return Turn::Done(Err(CLOSED));
        }
        Turn::Done(match self.next(CHUNK) {
            Ok(octets) => Ok((!octets.is_empty()).then_some(octets)),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                return Turn::Wait(Wants::Outside(self.wait(waker)))
            }
            Err(error) => Err(IoError::of("read", name, &error)),
        })
    }

    fn trailers(&self) -> Result<Vec<String>, Halt> {
        match self.stands {
            Stands::Read => flat(self.framing.trailers()),
            _ => Ok(Vec::new()),
        }
    }

    /// It broke off in the body, or it ended after it, where the next message
    /// may come.
    fn is_left(&mut self) -> bool {
        match self.stands {
            Stands::Coming => false,
            Stands::Broken => self.inbox.ended,
            Stands::Read if !self.inbox.held.is_empty() => false,
            Stands::Read => self.inbox.fill(&self.line).is_err() || self.inbox.ended,
        }
    }

    fn wait_left(&mut self, waker: &Waker) -> Option<Outside> {
        match self.stands {
            Stands::Coming => {
                self.ends = Some(waker.clone());
                None
            }
            Stands::Read if self.inbox.held.is_empty() && !self.inbox.ended => {
                Some(self.line.wait(Way::Read, waker))
            }
            _ => None,
        }
    }

    fn rest(&mut self) -> Inbox {
        self.closed = true;
        std::mem::take(&mut self.inbox)
    }
}
