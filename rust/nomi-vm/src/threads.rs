//! The threads that work for one program, as its scheduler counts them.
//!
//! At most so many run tasks at one time. One more is always there and idle,
//! so that a worker which is about to wait for the operating system has
//! another to call. A worker calls one, too, when it takes a run and more are
//! queued.

use std::time::Duration;

pub(crate) struct Threads {
    /// How many may run at one time.
    most: usize,
    /// Whether more may start.
    may_start: bool,
    count: usize,
    /// Those that were started and have not looked for work yet.
    starting: usize,
    /// Those that wait for work, and how many of them were called and have
    /// not come yet.
    idle: usize,
    called: usize,
    /// Those that wait for the operating system inside a run, for as long as
    /// that takes.
    away: usize,
    /// The earliest time that an idle one comes at by itself.
    comes_at: Option<u64>,
}

/// How a thread waits: until a time of the clock, which is so far off, or
/// until it is called.
pub(crate) type Rest = Option<(u64, Duration)>;

/// The one that calls the pump.
impl Default for Threads {
    fn default() -> Threads {
        Threads {
            most: 1,
            may_start: false,
            count: 1,
            starting: 0,
            idle: 0,
            called: 0,
            away: 0,
            comes_at: None,
        }
    }
}

impl Threads {
    /// Those that run something, or come to do it.
    fn running(&self) -> usize {
        (self.count + self.called).saturating_sub(self.away + self.idle + self.starting)
    }

    /// Whether an idle one is to be called, with so many runs queued and the
    /// first timer at this time.
    pub(crate) fn wants_help(&self, queued: usize, timer: Option<u64>) -> bool {
        self.idle > self.called
            && self.running() < self.most
            && (queued > self.called || self.called == 0 && timer.is_some_and(|t| self.is_first(t)))
    }

    /// Whether no idle one comes by itself at this time.
    fn is_first(&self, timer: u64) -> bool {
        self.comes_at.is_none_or(|at| timer < at)
    }

    pub(crate) fn call(&mut self) {
        self.called += 1;
    }

    /// Whether one is to start, so that there is an idle one.
    pub(crate) fn wants_another(&self) -> bool {
        self.may_start && self.idle + self.starting == 0
    }

    /// The thread that calls this works no more, and the first of up to
    /// `most` starts.
    pub(crate) fn starts_first(&mut self, most: usize) {
        self.most = most;
        self.may_start = true;
        self.starting = 1;
    }

    pub(crate) fn starts(&mut self) {
        self.count += 1;
        self.starting += 1;
    }

    pub(crate) fn has_started(&mut self) {
        self.starting -= 1;
    }

    /// The system has no more threads than there are.
    pub(crate) fn has_not_started(&mut self) {
        self.starting -= 1;
        self.count -= 1;
        self.may_start = false;
    }

    pub(crate) fn ends(&mut self) {
        self.count -= 1;
    }

    /// Whether every one is gone but those that are away, which may never
    /// come back.
    pub(crate) fn are_gone(&self) -> bool {
        self.count <= self.away
    }

    pub(crate) fn goes_away(&mut self) {
        self.away += 1;
    }

    pub(crate) fn comes_back(&mut self) {
        self.away -= 1;
    }

    /// Whether the one that calls this is not one too many.
    pub(crate) fn may_run(&self) -> bool {
        self.running() <= self.most
    }

    /// One starts to wait. It comes by itself for the first timer, which is
    /// so far off, unless another does or it is one too many.
    pub(crate) fn rests(&mut self, timer: Rest) -> Rest {
        let timer = timer.filter(|&(at, _)| self.may_run() && self.is_first(at));
        if let Some((at, _)) = timer {
            self.comes_at = Some(at);
        }
        self.idle += 1;
        timer
    }

    /// It waits no longer.
    pub(crate) fn wakes(&mut self, rest: Rest) {
        self.idle -= 1;
        self.called = self.called.saturating_sub(1);
        if rest.is_some_and(|(at, _)| self.comes_at == Some(at)) {
            self.comes_at = None;
        }
    }
}
