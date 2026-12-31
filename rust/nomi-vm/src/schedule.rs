//! Who runs next. A worker (`drive.rs`) takes the run at the head of the
//! queue, goes on with it for a slice of steps, and hears why it stopped. All
//! the workers of a program share the queue (`threads.rs`). A slice is long
//! against the lock they take between two of them.
//!
//! A run that waits is not in the queue. The scheduler holds it by a number,
//! and what it waits for holds the number: an event, the token that cancels
//! it, the timers. The first of them to come takes the run back to the end of
//! the queue, and the others find nothing under the number.
//!
//! So tasks take turns in the order they started and were woken. A program
//! must not rely on that, and the Go engine gives it no order at all.
//!
//! A timer can also put a value on a queue, which no run waits for as such.
//!
//! A run may wait for something outside the program, such as a socket
//! (`outside.rs`). A thread that is no worker ends that wait and calls one. Its
//! deadline is by the machine's clock, whatever clock the program has.
//!
//! When nothing is queued, a virtual clock goes to the next timer, and by
//! another the worker is told how long that is. While a run waits for something
//! outside the program a virtual clock stands still. With no timer either, no
//! worker busy and no wait of that kind, every task waits for another, and the
//! main line is told so (rt/deadlock.go).
//!
//! A test that ends gives up the runs it leaves, one of which another worker
//! may be in the middle of. Each run is of an era, and one of an era that is
//! over is freed when its worker brings it back.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};

use nomi_image::{FuncId, Pos};
use nomi_rt::{Fault, Halt, Shared, Value, Values};

use crate::frame::Ready;
use crate::limit::{self, Called};
use crate::native::{Cx, Native, Next};
use crate::program::Program;
use crate::queue::Queue;
use crate::served::ConcurrentScope;
use crate::signals;
use crate::task::{Due, Own, Run, Task, Wait, WaitId, What, Who};
use crate::threads::Threads;
use crate::world::World;

/// How many steps a run takes before the next one has its turn.
const SLICE: u64 = 1_000;

/// The same by the machine's clock, where the other workers go on meanwhile
/// and a turn that ends is a lock they all take.
const LONG_SLICE: u64 = 10_000;

/// The longest turn when the runs are shuffled.
const SHORT_SLICE: u64 = 50;

/// How long past the deadline a worker may go on with its turn. A turn is over
/// in far less, but the system may give the worker no time for a while.
const TURN_AT_MOST: Duration = Duration::from_secs(2);

/// How long a program that is over lets its tasks go on, and how long the
/// canceled ones then have to end (rt/programscope.go).
const SHUTDOWN: u64 = 5_000_000_000;
const UNWINDING: u64 = 1_000_000_000;

/// The clock a program runs by.
#[derive(Clone, Copy, Debug)]
pub enum Clock {
    /// The machine's.
    Real,
    /// One that stands still while anything can run, and then goes straight
    /// to the time that something waits for.
    Virtual,
    /// One that starts at this date, in nanoseconds since 1970, and that only
    /// the program's driver moves ([`Session::advance`](crate::Session::advance)).
    Moved(i64),
}

/// How a program's tasks have their turns.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub clock: Clock,
    /// How many threads run tasks at one time by the machine's clock, when
    /// the program runs to its end by itself. By another clock, and in a
    /// [`Session`](crate::Session), one task runs at a time.
    pub workers: usize,
    /// Has the next run picked at random from this seed and its turn cut
    /// short, for a test to find what relies on an order.
    pub shuffled: Option<u64>,
}

/// A worker for each core by the machine's clock.
impl From<Clock> for Pace {
    fn from(clock: Clock) -> Pace {
        let cores = std::thread::available_parallelism();
        Pace {
            clock,
            workers: match clock {
                Clock::Real => cores.map_or(1, usize::from),
                Clock::Virtual | Clock::Moved(_) => 1,
            },
            shuffled: None,
        }
    }
}

pub(crate) struct Scheduler {
    ready: VecDeque<Box<Run>>,
    parked: BTreeMap<WaitId, (Box<Run>, Wait)>,
    /// What happens at a time. Two at one time happen in the order they were
    /// set.
    timers: BTreeMap<(u64, WaitId), Alarm>,
    /// How many of those that are parked wait for something outside the
    /// program, and when such waits are over by the machine's clock.
    outside: usize,
    deadlines: BTreeSet<(Instant, WaitId)>,
    /// The last number given to a wait or a timer.
    waits: WaitId,
    tasks: u64,
    time: Time,
    /// How many steps the program's tasks may still take together.
    steps_left: u64,
    /// Goes up when every run is given up. A worker that still goes on with
    /// one from before finds no place to put it.
    era: u64,
    /// How many workers hold a run of this era, or wake one. While there is
    /// one, nothing is certain to wait for good.
    busy: usize,
    /// No program runs, or it is over.
    over: bool,
    shuffled: Option<u64>,
    /// When what still runs is given up.
    deadline: Option<Instant>,
    /// When the main line is canceled, and then unwinds.
    stops_at: Option<Instant>,
    pub(crate) threads: Threads,
}

/// The era a worker counts as busy in, when it does.
pub(crate) type Held = Option<u64>;

pub(crate) enum Alarm {
    /// The wait of the same number is over.
    Wake,
    Put(Shared<Queue>, Value),
}

/// What a worker is to do next.
pub(crate) enum Pick {
    /// Goes on with this for so many steps.
    Run(Box<Run>, u64),
    Alarm(WaitId, Alarm),
    /// The program took more steps than it was allowed.
    OverBudget,
    /// The main line was not over by its deadline.
    OverTime,
    /// The time has come to cancel the main line.
    Cancel,
    /// Nothing else can run before so much time has passed, or with `None`
    /// before a worker is done with what it holds.
    Later(Option<Duration>),
    /// Every task waits, and time does not change that.
    Stuck,
    /// The worker has used its steps.
    Quota,
    /// The program is over.
    Over,
}

enum Time {
    Real(Instant),
    /// Nanoseconds since the start.
    Virtual(u64),
    Moved(u64),
}

impl Time {
    fn start(clock: Clock) -> Time {
        match clock {
            Clock::Real => Time::Real(Instant::now()),
            Clock::Virtual => Time::Virtual(0),
            Clock::Moved(_) => Time::Moved(0),
        }
    }
}

impl Scheduler {
    pub(crate) fn new(pace: Pace, steps: u64) -> Scheduler {
        Scheduler {
            ready: VecDeque::new(),
            parked: BTreeMap::new(),
            timers: BTreeMap::new(),
            outside: 0,
            deadlines: BTreeSet::new(),
            waits: 0,
            tasks: 0,
            time: Time::start(pace.clock),
            steps_left: steps,
            era: 0,
            busy: 0,
            over: true,
            // Xorshift stays at 0.
            shuffled: pace.shuffled.map(|seed| seed.max(1)),
            deadline: None,
            stops_at: None,
            threads: Threads::default(),
        }
    }

    pub(crate) fn set_clock(&mut self, clock: Clock) {
        self.time = Time::start(clock);
    }

    pub(crate) fn advance(&mut self, by: Duration) {
        if let Time::Moved(now) = &mut self.time {
            let by = u64::try_from(by.as_nanos()).unwrap_or(u64::MAX);
            *now = now.saturating_add(by);
        }
    }

    pub(crate) fn now(&self) -> u64 {
        match self.time {
            Time::Real(start) => u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX),
            Time::Virtual(now) | Time::Moved(now) => now,
        }
    }

    /// Has the clock say at least this.
    pub(crate) fn go_to(&mut self, time: u64) {
        match &mut self.time {
            Time::Real(start) => {
                let began = Instant::now().checked_sub(Duration::from_nanos(time));
                *start = began.map_or(*start, |began| began.min(*start));
            }
            Time::Virtual(now) | Time::Moved(now) => *now = time.max(*now),
        }
    }

    /// The number of the next task to start.
    pub(crate) fn number(&mut self) -> u64 {
        self.tasks += 1;
        self.tasks
    }

    /// Queues a run that starts, or that its worker gives back. One of an
    /// era that is over comes back, for the caller to free.
    pub(crate) fn queue(&mut self, mut run: Box<Run>) -> Option<Box<Run>> {
        if run.era != self.era {
            return Some(run);
        }
        run.turn = match (self.shuffled.is_some(), &self.time) {
            (true, _) => 1 + self.random(SHORT_SLICE),
            (_, Time::Real(_)) => LONG_SLICE,
            _ => SLICE,
        };
        self.ready.push_back(run);
        None
    }

    /// Queues a run again that could go on. One whose turn a worker cut short
    /// has the rest of it next, so the turns do not depend on how often that
    /// happens.
    pub(crate) fn requeue(&mut self, run: Box<Run>) -> Option<Box<Run>> {
        match (&run.due, run.turn) {
            (Due::GoOn, 1..) if run.era == self.era => {
                self.ready.push_front(run);
                None
            }
            _ => self.queue(run),
        }
    }

    /// Puts a run that a debugger stopped where the next turn is its own.
    pub(crate) fn halt(&mut self, run: Box<Run>) -> Option<Box<Run>> {
        if run.era != self.era {
            return Some(run);
        }
        self.ready.push_front(run);
        None
    }

    /// Every run that no worker is in the middle of, and what it waits for.
    pub(crate) fn runs(&self) -> impl Iterator<Item = (&Run, Option<&Wait>)> {
        let ready = self.ready.iter().map(|run| (&**run, None));
        let parked = self.parked.values();
        ready.chain(parked.map(|(run, wait)| (&**run, Some(wait))))
    }

    /// The run that `is_it` finds among those that can go on.
    pub(crate) fn run_mut(&mut self, is_it: impl Fn(&Run) -> bool) -> Option<&mut Run> {
        let mut ready = self.ready.iter_mut().map(|run| &mut **run);
        ready.find(|run| is_it(run))
    }

    /// The era that is now, in which what is queued must be.
    pub(crate) fn era(&self) -> u64 {
        self.era
    }

    /// A random number below `below`, or 0 when nothing is shuffled.
    fn random(&mut self, below: u64) -> u64 {
        let Some(state) = &mut self.shuffled else {
            return 0;
        };
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state % below.max(1)
    }

    /// Whether what is queued must wait for a worker that is busy. One task
    /// runs at a time by a clock that is not the machine's, so that a program
    /// takes the same turns each time.
    fn one_at_a_time(&self) -> bool {
        self.busy > 0 && !matches!(self.time, Time::Real(_))
    }

    /// What a worker does next that has `quota` steps left. It is done with
    /// what it held, and holds what this answers.
    pub(crate) fn pick(&mut self, held: &mut Held, quota: u64) -> Pick {
        self.release(held);
        if self.over {
            return Pick::Over;
        }
        if quota == 0 {
            return Pick::Quota;
        }
        if self.one_at_a_time() {
            return Pick::Later(None);
        }
        let picked = self.next(quota);
        if !matches!(picked, Pick::Later(_)) {
            self.hold(held);
        }
        picked
    }

    fn next(&mut self, quota: u64) -> Pick {
        if let Some(late) = self.late_by() {
            // Where the main line stands is asked for then, so the turns that
            // others are in the middle of end first.
            return match TURN_AT_MOST.checked_sub(late) {
                Some(left) if self.busy > 0 => Pick::Later(Some(left)),
                _ => Pick::OverTime,
            };
        }
        if self.stops_at.is_some_and(|at| at <= Instant::now()) {
            self.stops_at = None;
            return Pick::Cancel;
        }
        if let Some((id, alarm)) = self.due() {
            return Pick::Alarm(id, alarm);
        }
        if self.steps_left == 0 && !self.ready.is_empty() {
            return Pick::OverBudget;
        }
        let place = self.random(self.ready.len() as u64);
        match self.ready.remove(place as usize) {
            Some(run) => {
                let quota = quota.min(run.turn).min(self.steps_left);
                self.steps_left -= quota;
                Pick::Run(run, quota)
            }
            None if self.busy > 0 || self.outside > 0 || !self.timers.is_empty() => {
                Pick::Later(self.until_next())
            }
            None => Pick::Stuck,
        }
    }

    /// Has the main line canceled after this long, or never.
    pub(crate) fn stop_after(&mut self, limit: Option<Duration>) {
        self.stops_at = limit.and_then(|limit| Instant::now().checked_add(limit));
    }

    /// How long ago the deadline was.
    fn late_by(&self) -> Option<Duration> {
        Instant::now().checked_duration_since(self.deadline?)
    }

    /// Where the main line stands, the innermost call first. One that waits
    /// for something in the program is where a task that goes on stands.
    pub(crate) fn main_stack(&self, program: &Program) -> Vec<Called> {
        let mut stack = Vec::new();
        let Some((main, wait)) = self.runs().find(|(run, _)| run.task.is_main()) else {
            return stack;
        };
        let on = wait.filter(|wait| !matches!(wait.what, What::Outside));
        let on = on.and_then(|wait| wait.on.as_ref());
        if let (Some(_), Some(run)) = (on, self.ready.front()) {
            stack = limit::called(program, &run.stack);
        }
        stack.extend(limit::called(program, &main.stack));
        stack
    }

    /// Counts a worker busy in the era that is now, whatever it held.
    pub(crate) fn hold(&mut self, held: &mut Held) {
        if *held != Some(self.era) {
            *held = Some(self.era);
            self.busy += 1;
        }
    }

    pub(crate) fn release(&mut self, held: &mut Held) {
        if held.take() == Some(self.era) {
            self.busy = self.busy.saturating_sub(1);
        }
    }

    /// A run took this many of the steps it was given.
    pub(crate) fn took(&mut self, run: &mut Run, given: u64, taken: u64) {
        run.turn = run.turn.saturating_sub(taken);
        self.steps_left += given.saturating_sub(taken);
    }

    /// Holds a run under a number while it waits.
    pub(crate) fn park(&mut self, run: Box<Run>, wait: Wait) -> Result<WaitId, Box<Run>> {
        if run.era != self.era {
            return Err(run);
        }
        self.waits += 1;
        if let Some(until) = wait.until {
            self.timers.insert((until, self.waits), Alarm::Wake);
        }
        self.deadlines.extend(wait.by.map(|by| (by, self.waits)));
        self.outside += usize::from(matches!(wait.what, What::Outside));
        self.parked.insert(self.waits, (run, wait));
        Ok(self.waits)
    }

    pub(crate) fn waits(&self, id: WaitId) -> bool {
        self.parked.contains_key(&id)
    }

    pub(crate) fn put_after(&mut self, delay: u64, queue: Shared<Queue>, value: Value) {
        self.waits += 1;
        let time = self.now().saturating_add(delay);
        self.timers
            .insert((time, self.waits), Alarm::Put(queue, value));
    }

    /// Ends a wait and queues its run, unless something else has.
    pub(crate) fn unpark(&mut self, id: WaitId, with: Result<Value, Halt>) -> Option<Wait> {
        let (mut run, wait) = self.parked.remove(&id)?;
        if let Some(until) = wait.until {
            self.timers.remove(&(until, id));
        }
        if let Some(by) = wait.by {
            self.deadlines.remove(&(by, id));
        }
        self.outside -= usize::from(matches!(wait.what, What::Outside));
        run.due = Due::Woken(with);
        // What is parked is of this era.
        self.queue(run);
        Some(wait)
    }

    /// Forgets every run, and answers them for the caller to free. It is the
    /// one worker that is busy then.
    pub(crate) fn clear(&mut self) -> impl Sized {
        self.era += 1;
        self.busy = 1;
        self.outside = 0;
        self.deadlines.clear();
        (
            std::mem::take(&mut self.timers),
            std::mem::take(&mut self.ready),
            std::mem::take(&mut self.parked),
        )
    }

    pub(crate) fn begin(&mut self) {
        self.over = false;
    }

    /// The program is over, and no worker finds anything more to do.
    pub(crate) fn end(&mut self) {
        self.over = true;
    }

    pub(crate) fn is_over(&self) -> bool {
        self.over
    }

    /// The next timer whose time has come. Virtual time passes when nothing
    /// is queued and nothing is to come from outside.
    fn due(&mut self) -> Option<(WaitId, Alarm)> {
        if let Some(&(by, id)) = self.deadlines.first() {
            if by <= Instant::now() {
                self.deadlines.pop_first();
                return Some((id, Alarm::Wake));
            }
        }
        let passes = self.ready.is_empty() && self.outside == 0;
        let (&(until, _), _) = self.timers.first_key_value()?;
        if let (Time::Virtual(now), true) = (&mut self.time, passes) {
            *now = until.max(*now);
        }
        if until > self.now() {
            return None;
        }
        let ((_, id), alarm) = self.timers.pop_first()?;
        Some((id, alarm))
    }

    /// How long until something can run, when nothing is queued. A virtual
    /// clock that stands still has no such time.
    fn until_next(&self) -> Option<Duration> {
        let timer = self.timers.first_key_value();
        let timer = timer.filter(|_| !matches!(self.time, Time::Virtual(_)));
        let timer = timer.map(|(&(at, _), _)| Duration::from_nanos(at.saturating_sub(self.now())));
        let by = self.deadlines.first().map(|&(by, _)| by);
        let left = |at: Instant| at.saturating_duration_since(Instant::now());
        [timer, by.map(left), self.stops_at.map(left)]
            .into_iter()
            .flatten()
            .min()
    }

    /// The next time of the machine's at which something is to be done. No
    /// timer of another clock has one.
    pub(crate) fn next_time(&self) -> Option<Instant> {
        let timer = match self.time {
            Time::Real(start) => {
                let timer = self.timers.first_key_value();
                timer.and_then(|(&(at, _), _)| start.checked_add(Duration::from_nanos(at)))
            }
            Time::Virtual(_) | Time::Moved(_) => None,
        };
        let by = self.deadlines.first().map(|&(by, _)| by);
        [timer, by, self.deadline, self.stops_at]
            .into_iter()
            .flatten()
            .min()
    }

    /// Whether an idle worker can do anything. By a clock that is not the
    /// machine's one of them does it all, and none does while a run waits for
    /// something outside the program.
    fn is_shared(&self) -> bool {
        !self.over && !self.one_at_a_time()
    }

    /// Whether an idle worker is to be called: for a run that is queued, or
    /// to come when the next time does.
    pub(crate) fn wants_help(&self) -> bool {
        self.is_shared() && self.threads.wants_help(self.ready.len(), self.next_time())
    }

    /// Whether another thread is to start.
    pub(crate) fn wants_thread(&self) -> bool {
        self.is_shared() && self.threads.wants_another()
    }

    /// Whether a worker is to go on, since the program is over or something
    /// can run.
    pub(crate) fn has_work(&self) -> bool {
        let is_due = || self.next_time().is_some_and(|at| at <= Instant::now());
        self.over
            || !self.one_at_a_time()
                && self.threads.may_run()
                && (!self.ready.is_empty() || is_due())
    }

    /// What the program's tasks wait for, when its end could still come from
    /// outside. It is asked for when none waits for a socket or the like
    /// (`What::Outside`), which alone keeps a program going. A virtual clock
    /// has no other outside, and a test that nothing in it can end has failed.
    pub(crate) fn may_end_from_outside(&self) -> Vec<Wait> {
        let mut parked = self.parked.values();
        let on = match self.time {
            Time::Real(_) | Time::Moved(_)
                if !parked.any(|(run, _)| matches!(run.task.who, Who::Test)) =>
            {
                self.parked.values()
            }
            _ => return Vec::new(),
        };
        on.map(|(_, wait)| wait.clone()).collect()
    }

    /// The wait of the main line.
    pub(crate) fn main(&self) -> Option<WaitId> {
        let main = |(_, (run, _)): &(&WaitId, &(Box<Run>, Wait))| run.task.is_main();
        self.parked.iter().find(main).map(|(&id, _)| id)
    }

    /// What each task waits for, when they all wait for each other
    /// (`reportLocked` in rt/deadlock.go).
    pub(crate) fn deadlock(&self, program: &Program) -> String {
        let mut waits: Vec<_> = self.parked.values().collect();
        waits.sort_by_key(|(run, _)| run.task.id);
        let mut report = "every task is waiting, so none can run again:".to_owned();
        for (run, wait) in waits {
            let who = match run.task.who {
                Who::Main => "main".to_owned(),
                Who::Test => "the test".to_owned(),
                Who::Spawned { at, background } => {
                    let kind = if background {
                        "background task"
                    } else {
                        "task"
                    };
                    format!("the {kind} spawned at {}", place(program, at))
                }
            };
            let line = format!("\n  {who} {}", wait.what.text());
            report.push_str(&line);
            if wait.what.has_place() {
                report.push_str(&format!(" at {}", place(program, wait.at)));
            }
        }
        report
    }
}

/// A place as a message names it: the file, from the working directory when it
/// is in there, and the line (`DisplayPath` in rt/trap.go).
pub(crate) fn place(program: &Program, at: Pos) -> String {
    let file = &**program.str(at.file);
    let below = std::env::current_dir().ok().and_then(|dir| {
        let path = std::path::Path::new(file).strip_prefix(dir).ok()?;
        path.to_str().map(str::to_owned)
    });
    format!("{}:{}", below.as_deref().unwrap_or(file), at.line)
}

/// Why a call did not answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Halt(Halt),
    /// The program took more steps than it was allowed.
    OverBudget,
    /// The main line was not over by its deadline, and stood there.
    OverTime(Vec<Called>),
    /// Whoever started the run stopped it ([`Stopper`](crate::Stopper)).
    Asked,
}

impl Stop {
    /// A worker broke down, and left the program as it was.
    pub(crate) fn unended() -> Stop {
        Stop::Halt(Halt::malformed("a run that nothing ended"))
    }

    /// Why a call of the main line in `world` did not answer. Only the
    /// world's stopper cancels one (`raiseCanceled` in rt/concurrent.go).
    pub(crate) fn of_main(world: &World, halt: Halt) -> Stop {
        Stop::Halt(match halt {
            Halt::Canceled if world.stopper.is_stopped() => return Stop::Asked,
            Halt::Canceled => Halt::Fault(Fault::new(
                "concurrent: cancellation reached a frame with no task to unwind",
            )),
            halt => halt,
        })
    }
}

/// One run of a program: the calls its start and its end are made of, one
/// after another. A [`Drive`](crate::drive::Drive) runs them, and meanwhile
/// every task that can run.
pub(crate) struct MainLine {
    pub(crate) world: Shared<World>,
    /// What each call takes up from the one before it.
    pub(crate) own: Own,
    task: Shared<Task>,
}

/// What runs the calls of a main line.
pub(crate) fn main_task(who: Who) -> Shared<Task> {
    Shared::new(Task::new(0, who, Shared::default()))
}

impl MainLine {
    pub(crate) fn new(world: Shared<World>) -> MainLine {
        let mut line = MainLine {
            world,
            own: Own::default(),
            task: main_task(Who::Main),
        };
        line.can_be_stopped(true);
        line
    }

    /// Whether the world's stopper ends what it calls from now on.
    pub(crate) fn can_be_stopped(&mut self, can: bool) {
        self.own.token = match can {
            true => self.world.stopper.token(),
            false => Shared::default(),
        };
    }

    pub(crate) fn start_test(&mut self, clock: Clock) {
        self.world.abandon_tasks();
        signals::release(&self.world);
        self.world.set_clock(clock);
        self.task = main_task(Who::Test);
        self.own.thread = None;
        self.can_be_stopped(true);
    }

    /// Has what runs from now on stopped after this long. The runs from before
    /// are given up next, so a worker that finds one of those late stops
    /// nothing else.
    pub(crate) fn allow(&self, limit: Option<Duration>) {
        let deadline = limit.map(|limit| Instant::now() + limit);
        self.world
            .schedule(|scheduler| scheduler.deadline = deadline);
    }

    /// Runs a function to its answer.
    pub(crate) async fn call(&mut self, func: FuncId, args: Vec<Value>) -> Result<Value, Stop> {
        self.finish(Ready::Nomi(func.into(), args)).await
    }

    /// Runs a call to its answer.
    pub(crate) async fn finish(&mut self, call: Ready) -> Result<Value, Stop> {
        self.world.queue(Box::new(Run {
            era: self.world.era(),
            task: self.task.clone(),
            member_of: None,
            stack: Default::default(),
            own: std::mem::take(&mut self.own),
            due: Due::Start(call),
            turn: 0,
        }));
        let task = self.task.clone();
        self.answer_of(&task).await
    }

    /// Waits for what a call came to that this task runs.
    pub(crate) async fn answer_of(&mut self, task: &Shared<Task>) -> Result<Value, Stop> {
        let world = &self.world;
        let answer = std::future::poll_fn(|_| match world.take_answer(task) {
            Some(answer) => Poll::Ready(answer),
            None => Poll::Pending,
        });
        let (answer, own) = answer.await;
        self.own = own;
        answer
    }

    /// Shuts the program's scope down. A task that has not ended even so never
    /// runs again.
    pub(crate) async fn drain(&mut self) -> Result<(), Stop> {
        self.finish(drain_call()).await?;
        self.world.abandon_tasks();
        Ok(())
    }
}

/// The call that shuts the program's scope down (`DrainProgram` in
/// rt/programscope.go).
pub(crate) fn drain_call() -> Ready {
    let drain: crate::intrinsics::Intrinsic = Arc::new(|cx, _, _| {
        let scope = cx.world.scope();
        if let Some(draining) = scope.on.draining() {
            draining.happen(cx.world);
        }
        signals::drain(cx.world);
        scope.on.close_streams(cx.world);
        cx.start(Drain {
            scope,
            phase: Phase::Finishing,
            until: cx.world.now().saturating_add(SHUTDOWN),
        })
    });
    Ready::Native(drain, Pos::default(), Values::None)
}

/// The end of a program's scope in progress.
struct Drain {
    scope: Shared<ConcurrentScope>,
    phase: Phase,
    /// When the next phase begins, whatever has not ended.
    until: u64,
}

enum Phase {
    /// The tasks go on, all but the actors, which serve them.
    Finishing,
    /// Those that were left are canceled.
    Unwinding,
    /// The actors close one after another. This one has.
    Closing(Shared<Task>),
    /// The actors that were left are canceled.
    Leaving(Vec<Shared<Task>>),
}

impl Native for Drain {
    fn resume(&mut self, cx: &mut Cx<'_>, _: Option<Value>) -> Result<Next, Halt> {
        let (world, on) = (cx.world, &self.scope.on);
        let running = |task: &&Shared<Task>| task.outcome().is_none();
        loop {
            let now = world.now();
            let left = match &self.phase {
                Phase::Finishing | Phase::Unwinding => on.live.idle(),
                Phase::Closing(task) => Some(task).filter(running).map(|t| t.ended.clone()),
                Phase::Leaving(tasks) => tasks.iter().find(running).map(|t| t.ended.clone()),
            };
            if let (Some(left), true) = (&left, now < self.until) {
                let mut wait = Wait::of(left.clone(), What::Flush, Pos::default());
                wait.until = Some(self.until);
                return Ok(wait.ask());
            }
            let next = match &self.phase {
                Phase::Finishing => {
                    on.token.cancel(world);
                    self.until = now.saturating_add(UNWINDING);
                    Some(Phase::Unwinding)
                }
                Phase::Closing(_) if left.is_some() => {
                    self.until = now.saturating_add(UNWINDING);
                    Some(Phase::Leaving(on.give_up(world)))
                }
                Phase::Unwinding => {
                    self.until = now.saturating_add(SHUTDOWN);
                    on.close_next(world).map(Phase::Closing)
                }
                Phase::Closing(_) => on.close_next(world).map(Phase::Closing),
                Phase::Leaving(_) => None,
            };
            match next {
                Some(next) => self.phase = next,
                None => return Ok(Next::Done(Value::Unit)),
            }
        }
    }
}
