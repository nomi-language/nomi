//! The connections of a client between two requests, and how many it may have
//! to one place (Go's `Transport` in net/http/transport.go).

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::sync::Mutex;
use std::task::Waker;
use std::time::{Duration, Instant};

use nomi_rt::Shared;

use crate::ask::{Outside, Waiting};
use crate::connection::Line;
use crate::http2::Session;
use crate::streams::locked;

/// What a client keeps. `idle` and `open_per_place` are no limit when 0.
pub(crate) struct Limits {
    pub(crate) keeps_alive: bool,
    pub(crate) idle: usize,
    pub(crate) idle_per_place: usize,
    pub(crate) open_per_place: usize,
    pub(crate) idle_time: Option<Duration>,
}

/// A connection between two requests.
struct Idle {
    place: String,
    line: Shared<Line>,
    since: Instant,
}

#[derive(Default)]
struct Kept {
    idle: Vec<Idle>,
    /// The connections that many requests share.
    shared: Vec<(String, Shared<Session>)>,
    /// Whether the program closed what was kept, and has asked for nothing
    /// since. What comes back then is not kept.
    is_closed: bool,
}

pub(crate) struct Pool {
    limits: Limits,
    kept: Mutex<Kept>,
    seats: Shared<Places>,
}

/// The seats, and those who are told when one may be free or a connection is.
#[derive(Default)]
struct Places {
    seats: Mutex<Seats>,
    free: Shared<Waiting>,
}

/// The connections that are open or being opened, where they are counted, and
/// who waits for one, first come first.
#[derive(Default)]
struct Seats {
    open: HashMap<String, usize>,
    waiting: VecDeque<(u64, String)>,
    next: u64,
}

/// A connection that counts for its place until this is dropped.
pub(crate) struct Seat(Shared<Places>, String);

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some(open) = locked(&self.0.seats).open.get_mut(&self.1) {
            *open = open.saturating_sub(1);
        }
        self.0.free.wake_all();
    }
}

/// A turn in the line for a connection, until this is dropped.
pub(crate) struct Ticket(Shared<Places>, u64);

impl Drop for Ticket {
    fn drop(&mut self) {
        locked(&self.0.seats)
            .waiting
            .retain(|waits| waits.0 != self.1);
        // Another is the first of them.
        self.0.free.wake_all();
    }
}

/// What there is for a request.
pub(crate) enum Found {
    /// A connection that stands, and how long it was not used.
    Idle(Shared<Line>, Duration),
    /// One that others may be on.
    Shared(Shared<Session>),
    /// It may open one.
    Room(Option<Seat>),
    /// It has to wait.
    Full(Ticket),
}

/// Why a connection is not kept, in words when Go tells a tracer of it.
pub(crate) type Unkept = Option<&'static str>;

impl Pool {
    pub(crate) fn new(limits: Limits) -> Pool {
        Pool {
            limits,
            kept: Mutex::default(),
            seats: Shared::default(),
        }
    }

    /// What a request waits for that [`Pool::find`] has nothing for, listed
    /// before it looks.
    pub(crate) fn wait(&self, waker: &Waker) -> Outside {
        self.seats.free.list(waker)
    }

    /// Looks for a connection to `place`. `ticket` is the turn of a request
    /// that has waited.
    pub(crate) fn find(&self, place: &str, ticket: Option<Ticket>) -> Found {
        if ticket.is_none() {
            locked(&self.kept).is_closed = false;
        }
        // It has room for one that waits behind others too.
        if let Some(session) = self.join(place) {
            return Found::Shared(session);
        }
        let is_first = {
            let seats = locked(&self.seats.seats);
            let first = seats.waiting.iter().find(|waits| waits.1 == place);
            first.is_none_or(|first| ticket.as_ref().is_some_and(|ticket| ticket.1 == first.0))
        };
        if is_first {
            if let Some((line, idle)) = self.take(place) {
                return Found::Idle(line, idle);
            }
        }
        let most = self.limits.open_per_place;
        if most == 0 {
            return Found::Room(None);
        }
        let mut seats = locked(&self.seats.seats);
        let open = seats.open.entry(place.to_owned()).or_default();
        if is_first && *open < most {
            *open += 1;
            // The ticket goes after the lock on the seats.
            drop(seats);
            return Found::Room(Some(Seat(self.seats.clone(), place.to_owned())));
        }
        Found::Full(ticket.unwrap_or_else(|| {
            seats.next += 1;
            let turn = seats.next;
            seats.waiting.push_back((turn, place.to_owned()));
            Ticket(self.seats.clone(), turn)
        }))
    }

    /// The connection to `place` that takes one more request, if there is any.
    fn join(&self, place: &str) -> Option<Shared<Session>> {
        let shared = &mut locked(&self.kept).shared;
        if shared.is_empty() {
            return None;
        }
        let time = self.limits.idle_time;
        shared.retain(|(_, session)| {
            let is_old = session
                .idle()
                .zip(time)
                .is_some_and(|(idle, time)| idle >= time);
            !is_old && session.stands()
        });
        let mut here = shared.iter().filter(|(own, _)| own == place);
        here.find(|(_, session)| session.has_room())
            .map(|(_, session)| session.clone())
    }

    /// Lets others join a new connection to `place`. Answers one there is
    /// already, if any, which does as well.
    pub(crate) fn share(&self, place: &str, session: Shared<Session>) -> Shared<Session> {
        if !self.limits.keeps_alive {
            session.close_after();
            return session;
        }
        if let Some(other) = self.join(place) {
            return other;
        }
        let entry = (place.to_owned(), session.clone());
        // It is shared this once.
        let _ = session.room.set(self.seats.free.clone());
        locked(&self.kept).shared.push(entry);
        self.seats.free.wake_all();
        session
    }

    /// The connection to `place` that was used last, if any still stands.
    fn take(&self, place: &str) -> Option<(Shared<Line>, Duration)> {
        let idle = &mut locked(&self.kept).idle;
        if let Some(time) = self.limits.idle_time {
            idle.retain(|idle| idle.since.elapsed() < time);
        }
        while let Some(at) = idle.iter().rposition(|idle| idle.place == place) {
            let Idle { line, since, .. } = idle.remove(at);
            // Nothing comes on one that stands.
            let read = line.read(&mut [0; 1]);
            if read.is_err_and(|error| error.kind() == ErrorKind::WouldBlock) {
                return Some((line, since.elapsed()));
            }
        }
        None
    }

    pub(crate) fn keep(&self, place: &str, line: Shared<Line>) -> Result<(), Unkept> {
        if !self.limits.keeps_alive || self.limits.idle_per_place == 0 {
            return Err(None);
        }
        let mut kept = locked(&self.kept);
        if kept.is_closed {
            let why = "http: putIdleConn: CloseIdleConnections was called";
            return Err(Some(why));
        }
        let idle = &mut kept.idle;
        let here = idle.iter().filter(|idle| idle.place == place).count();
        if here >= self.limits.idle_per_place {
            let why = "http: putIdleConn: too many idle connections for host";
            return Err(Some(why));
        }
        idle.push(Idle {
            place: place.to_owned(),
            line,
            since: Instant::now(),
        });
        let oldest = self.limits.idle > 0 && idle.len() > self.limits.idle;
        let oldest = oldest.then(|| idle.remove(0));
        drop(kept);
        drop(oldest);
        self.seats.free.wake_all();
        Ok(())
    }

    pub(crate) fn close(&self) {
        let mut kept = locked(&self.kept);
        kept.idle.clear();
        kept.shared.retain(|(_, session)| session.idle().is_none());
        kept.is_closed = true;
    }
}
