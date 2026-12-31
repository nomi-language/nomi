//! What every task of a program's run reaches and none owns.

use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nomi_host::{is_colored, Buffer, Display, FileSystem, LocaleFiles, Standard};
use nomi_report::{Highlight, Looks};
use nomi_rt::{Fault, Halt, Handle, Record, Shared, Str, Value};

use crate::debug::Debug;
use crate::frame::{Deferred, WalkId};
use crate::once::Cell;
use crate::output::Sink;
use crate::program::Program;
use crate::queue::Queue;
use crate::schedule::{Clock, Pace, Scheduler, Stop};
use crate::served::ConcurrentScope;
use crate::signals::Stopping;
use crate::stopper::Stopper;
use crate::task::{Own, Run, Source, Task, Token, Wait, WaitId};

/// What a program finds around it.
pub struct Host {
    /// Its standard input. A read that waits for it holds up its worker.
    pub input: Box<dyn Read + Send>,
    pub files: Shared<FileSystem>,
    /// What it draws on.
    pub display: Option<Shared<Display>>,
    /// The files that it loads locales from, when a page drives it.
    pub locale_files: Option<Shared<LocaleFiles>>,
    /// The arguments its boot is given.
    pub args: Vec<String>,
    /// What its boot is given of the environment beside the process's own,
    /// which it stands before.
    pub env: Vec<(String, String)>,
    /// What takes the bytes it writes. Without one the run keeps it all and
    /// answers it at its end ([`Ran::output`](crate::Ran::output)).
    pub output: Option<Sink>,
    /// Whether its standard input, output and error are this process's, any of
    /// which may be a terminal.
    pub standard: bool,
    /// What colors source in what the run says at a terminal. Without one it
    /// has no color.
    pub highlight: Option<Highlight>,
    /// Whether SIGINT and SIGTERM shut the program down once it has booted.
    /// Only the one program that a process is for can have them.
    pub stops_on_signals: bool,
    /// What else can stop the run.
    pub stopper: Stopper,
}

/// No input, the disk, nothing to draw on and no arguments.
impl Default for Host {
    fn default() -> Host {
        Host {
            input: Box::new(std::io::empty()),
            files: FileSystem::disk(None),
            display: None,
            locale_files: None,
            args: Vec::new(),
            env: Vec::new(),
            output: None,
            standard: false,
            highlight: None,
            stops_on_signals: false,
            stopper: Stopper::default(),
        }
    }
}

pub(crate) struct World {
    /// Itself, for what outlives the calls that borrow it.
    this: OnceLock<Weak<World>>,
    pub(crate) standard: bool,
    highlight: Option<Highlight>,
    pub(crate) stops_on_signals: bool,
    pub(crate) stopping: Mutex<Stopping>,
    pub(crate) stopper: Stopper,
    pub(crate) program: Shared<Program>,
    /// What debugs it.
    pub(crate) debug: Option<Shared<Debug>>,
    /// The module-level bindings, by their place among the program's.
    pub(crate) bindings: Vec<Cell>,
    output: Mutex<Sink>,
    /// The arguments its boot is given.
    pub(crate) args: Vec<String>,
    /// What it is given of the environment beside the process's own.
    pub(crate) env: Vec<(String, String)>,
    /// What the calls of the main line came to, until that takes it.
    answers: Mutex<Vec<Answered>>,
    /// The program's standard input, which no task reads in the middle of
    /// another's read.
    input: Mutex<Buffer>,
    /// The file system it reaches.
    pub(crate) files: Shared<FileSystem>,
    /// What it draws on.
    pub(crate) display: Option<Shared<Display>>,
    /// The files that it loads locales from.
    pub(crate) locale_files: Option<Shared<LocaleFiles>>,
    /// The date a clock that is not the machine's started at, or `None` for the machine's
    /// clock.
    date: Mutex<Option<i64>>,
    /// The application struct the boot answered.
    app: Mutex<Option<Shared<Record>>>,
    /// What the boot deferred, which runs when the program is over, the last
    /// first.
    boot_cleanup: Mutex<Vec<Deferred>>,
    /// The embedded files the run has named, each by its handle.
    embedded: Mutex<Vec<EmbeddedFile>>,
    /// How many walks have started.
    walks: AtomicU64,
    pub(crate) tasks: Tasks,
    /// The scope the program's tasks run on, until it is over.
    scope: Mutex<Shared<ConcurrentScope>>,
    scheduler: Mutex<Scheduler>,
    /// Wakes an idle worker.
    work: Condvar,
    /// Wakes whoever waits for the end of the program.
    over: Condvar,
    /// Whether an idle worker is to be called before this one does anything
    /// that takes long. It takes the next run itself when it can, since most
    /// often the task that woke another waits soon after.
    calls: AtomicBool,
}

/// How many tasks the program started, and how many of them ended.
#[derive(Default)]
pub(crate) struct Tasks {
    started: AtomicU64,
    ended: AtomicU64,
}

impl Tasks {
    pub(crate) fn start(&self) {
        self.started.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn end(&self) {
        self.ended.fetch_add(1, Ordering::Relaxed);
    }

    /// How many go on, and how many started.
    pub(crate) fn counts(&self) -> (u64, u64) {
        // A task that ends in between has started.
        let ended = self.ended.load(Ordering::Relaxed);
        let started = self.started.load(Ordering::Relaxed);
        (started.saturating_sub(ended), started)
    }
}

/// The answer of a call of the main line, and what the next takes up.
type Answer = (Result<Value, Stop>, Own);

struct Answered {
    era: u64,
    /// What ran the call, or `None` when the engine cannot go on, which ends
    /// any.
    of: Option<Shared<Task>>,
    answer: Answer,
}

/// One file of an `embed`, as the program was compiled with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EmbeddedFile {
    pub(crate) path: Str,
    pub(crate) size: i64,
    /// Its SHA-256.
    pub(crate) sum: Str,
}

/// The start of the year 2000 in UTC, in nanoseconds since 1970.
const YEAR_2000: i64 = 946_684_800_000_000_000;

/// The machine's wall clock, in nanoseconds since 1970.
pub(crate) fn since_1970() -> i64 {
    let whole = |time: Duration| i64::try_from(time.as_nanos()).unwrap_or(i64::MAX);
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(since) => whole(since),
        Err(before) => -whole(before.duration()),
    }
}

/// The date a clock starts at, or `None` for the machine's.
fn start_of(clock: Clock) -> Option<i64> {
    match clock {
        Clock::Real => None,
        Clock::Virtual => Some(since_1970()),
        Clock::Moved(start) => Some(start),
    }
}

/// Locks state that no holder of the lock leaves half changed, so what a
/// thread that panicked left there is still good.
pub(crate) fn locked<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes a wait that is over off the lists of what could have ended it.
fn unlist(id: WaitId, on: Option<&Shared<dyn Source>>, stop: Option<&Shared<Token>>) {
    if let Some(on) = on {
        on.unlist(id);
    }
    if let Some(token) = stop {
        token.canceled.unlist(id);
    }
}

impl World {
    /// The world of a program that may take `steps` steps. What it writes is
    /// dropped when `host` has no output.
    pub(crate) fn new(program: Shared<Program>, steps: u64, pace: Pace, host: Host) -> World {
        World {
            this: OnceLock::new(),
            standard: host.standard,
            highlight: host.highlight,
            stops_on_signals: host.stops_on_signals,
            stopping: Mutex::default(),
            stopper: host.stopper,
            bindings: (0..program.bindings()).map(|_| Cell::default()).collect(),
            program,
            debug: None,
            output: Mutex::new(host.output.unwrap_or_else(|| Box::new(|_, _| {}))),
            answers: Mutex::default(),
            args: host.args,
            env: host.env,
            input: Mutex::new(Buffer::standard_input(host.input)),
            files: host.files,
            display: host.display,
            locale_files: host.locale_files,
            date: Mutex::new(start_of(pace.clock)),
            app: Mutex::default(),
            boot_cleanup: Mutex::default(),
            embedded: Mutex::default(),
            walks: AtomicU64::new(0),
            tasks: Tasks::default(),
            scope: Mutex::new(Shared::new(ConcurrentScope::program())),
            scheduler: Mutex::new(Scheduler::new(pace, steps)),
            work: Condvar::new(),
            over: Condvar::new(),
            calls: AtomicBool::new(false),
        }
    }

    /// How what the run itself says looks where it writes to `on`.
    pub(crate) fn looks(&self, on: Standard) -> Looks {
        let looks = Looks::of(self.standard && is_colored(on));
        self.highlight.map_or(looks, |x| looks.highlighting(x))
    }

    /// A world for the same program to run in again from its start, with what
    /// is left of this one's input, and its output, files, display and date.
    /// This one keeps none of the first two.
    pub(crate) fn again(&self, steps: u64, pace: Pace) -> World {
        let nothing = Buffer::standard_input(Box::new(std::io::empty()));
        let output = std::mem::replace(&mut *locked(&self.output), Box::new(|_, _| {}));
        let host = Host {
            input: Box::new(std::io::empty()),
            files: self.files.clone(),
            display: self.display.clone(),
            locale_files: self.locale_files.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            output: Some(output),
            standard: self.standard,
            highlight: self.highlight,
            stops_on_signals: self.stops_on_signals,
            stopper: self.stopper.clone(),
        };
        World {
            input: Mutex::new(std::mem::replace(&mut *self.input(), nothing)),
            date: Mutex::new(*locked(&self.date)),
            debug: self.debug.clone(),
            ..World::new(self.program.clone(), steps, pace, host)
        }
    }

    /// A world for a function of `program` to run in while this one stands. It
    /// has what this one's program has come to: the bindings it computed, the
    /// app fields, the date and the files it named. What the function binds or
    /// starts is its own. What it writes goes where this one's writes go.
    pub(crate) fn beside(&self, program: Shared<Program>, steps: u64) -> World {
        let date = *locked(&self.date);
        let clock = match date {
            None => Clock::Real,
            Some(_) => Clock::Moved(self.wall_clock()),
        };
        let pace = Pace {
            clock,
            workers: 1,
            shuffled: None,
        };
        let this = self.shared();
        let host = Host {
            files: self.files.clone(),
            display: self.display.clone(),
            locale_files: self.locale_files.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            output: Some(Box::new(move |to, octets| {
                if let Some(world) = this.upgrade() {
                    world.write(to, octets);
                }
            })),
            standard: self.standard,
            highlight: self.highlight,
            ..Host::default()
        };
        World {
            bindings: self.bindings_for(&program),
            app: Mutex::new(self.app()),
            embedded: Mutex::new(locked(&self.embedded).clone()),
            ..World::new(program, steps, pace, host)
        }
    }

    /// A world for `program`, which goes on from this one's once that is over:
    /// what [`World::again`] keeps, the files it named and the bindings that
    /// `computed` has. It writes to `output`, since one that is over writes
    /// nowhere.
    pub(crate) fn before(
        &self,
        program: Shared<Program>,
        computed: &World,
        output: Sink,
        steps: u64,
        pace: Pace,
    ) -> World {
        World {
            output: Mutex::new(output),
            bindings: computed.bindings_for(&program),
            embedded: Mutex::new(locked(&self.embedded).clone()),
            program,
            ..self.again(steps, pace)
        }
    }

    /// The bindings of `program`, with the values that this world has computed.
    fn bindings_for(&self, program: &Program) -> Vec<Cell> {
        let known = self.bindings.iter().enumerate();
        let known: HashMap<(&[u8], &str), &Value> = known
            .filter_map(|(at, cell)| {
                let (sym, _) = self.program.initializer(at)?;
                Some((self.program.declared_as(sym), cell.value()?))
            })
            .collect();
        let of = (0..program.bindings()).map(|at| {
            let sym = program.initializer(at).map(|x| x.0);
            let value = sym.and_then(|sym| known.get(&program.declared_as(sym)));
            value.map_or_else(Cell::default, |&value| Cell::of(value.clone()))
        });
        of.collect()
    }

    /// Writes to a standard stream, whole. The run of a debugged program that
    /// only repeats what one before it did writes nothing.
    pub(crate) fn write(&self, to: Standard, octets: &[u8]) {
        let repeats = self.debug.as_ref().is_some_and(|debug| debug.replays());
        if !octets.is_empty() && !repeats {
            (*locked(&self.output))(to, octets);
        }
    }

    /// Writes nothing more, whatever still runs.
    pub(crate) fn hush(&self) {
        *locked(&self.output) = Box::new(|_, _| {});
    }

    /// Changes who runs next.
    pub(crate) fn schedule<T>(&self, change: impl FnOnce(&mut Scheduler) -> T) -> T {
        let mut scheduler = locked(&self.scheduler);
        let answer = change(&mut scheduler);
        let calls = scheduler.wants_help();
        self.calls.store(calls, Ordering::Relaxed);
        answer
    }

    /// Calls an idle worker, when there is one and something for it to do.
    pub(crate) fn call(&self, scheduler: &mut Scheduler) {
        if scheduler.wants_help() {
            scheduler.threads.call();
            self.work.notify_one();
        }
    }

    /// The one pointer to it that others share.
    pub(crate) fn is_shared_as(&self, this: &Shared<World>) {
        let _ = self.this.set(Shared::downgrade(this));
        self.stopper.starts(self.shared());
    }

    pub(crate) fn shared(&self) -> Weak<World> {
        self.this.get().cloned().unwrap_or_default()
    }

    /// Calls an idle worker for what a thread that is none has queued.
    pub(crate) fn call_for_help(&self) {
        self.schedule(|scheduler| self.call(scheduler));
    }

    /// The same, when what drives a debugged program may have to be told.
    pub(crate) fn call_from_outside(&self) {
        self.call_for_help();
        if let Some(debug) = &self.debug {
            debug.woken();
        }
    }

    /// Lets the other tasks go on while this one may take long.
    #[inline]
    pub(crate) fn may_block(&self) {
        if self.calls.load(Ordering::Relaxed) {
            self.call_for_help();
        }
    }

    /// Does what waits for the operating system without an end in sight.
    pub(crate) fn away<T>(&self, work: impl FnOnce() -> T) -> T {
        self.schedule(|scheduler| {
            scheduler.threads.goes_away();
            self.call(scheduler);
        });
        let done = work();
        self.schedule(|scheduler| scheduler.threads.comes_back());
        done
    }

    /// Waits until there is work, or the program is over.
    pub(crate) fn rest(&self) {
        let mut scheduler = locked(&self.scheduler);
        while !scheduler.has_work() {
            let time = scheduler.next_time();
            let time = scheduler.threads.rests(time);
            scheduler = match time {
                Some(at) => {
                    let most = at.saturating_duration_since(Instant::now());
                    let waited = self.work.wait_timeout(scheduler, most);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let waited = self.work.wait(scheduler);
                    waited.unwrap_or_else(PoisonError::into_inner)
                }
            };
            scheduler.threads.wakes(time);
        }
    }

    /// Tells every worker that the program is over.
    pub(crate) fn end(&self) {
        self.schedule(Scheduler::end);
        self.work.notify_all();
        self.over.notify_all();
    }

    /// A thread that worked is gone.
    pub(crate) fn leave(&self) {
        self.schedule(|scheduler| scheduler.threads.ends());
        self.over.notify_all();
    }

    /// Waits until the program is over and its threads are gone.
    pub(crate) fn wait_for_end(&self) {
        let goes_on =
            |scheduler: &mut Scheduler| !(scheduler.is_over() && scheduler.threads.are_gone());
        let over = self.over.wait_while(locked(&self.scheduler), goes_on);
        drop(over.unwrap_or_else(PoisonError::into_inner));
    }

    pub(crate) fn era(&self) -> u64 {
        locked(&self.scheduler).era()
    }

    /// Gives the main line what a call of it came to, or that the engine cannot
    /// go on, which a task of this era found.
    pub(crate) fn answer_main(
        &self,
        era: u64,
        of: Option<Shared<Task>>,
        ended: Result<Value, Stop>,
        own: Own,
    ) {
        let answer = (ended, own);
        locked(&self.answers).push(Answered { era, of, answer });
    }

    /// What the call that this task ran came to.
    pub(crate) fn take_answer(&self, task: &Shared<Task>) -> Option<Answer> {
        let era = self.era();
        let mut answers = locked(&self.answers);
        answers.retain(|answered| answered.era >= era);
        let is_its = |answered: &Answered| {
            let of = answered.of.as_ref();
            answered.era == era && of.is_none_or(|of| Shared::ptr_eq(of, task))
        };
        let at = answers.iter().position(is_its)?;
        Some(answers.remove(at).answer)
    }

    /// Fails the main line, since nothing can end its wait. False when it
    /// does not wait.
    pub(crate) fn report_deadlock(&self) -> bool {
        let scheduler = locked(&self.scheduler);
        let Some(main) = scheduler.main() else {
            return false;
        };
        let report = scheduler.deadlock(&self.program);
        drop(scheduler);
        self.wake(main, Err(Halt::Fault(Fault::new(report))));
        true
    }

    pub(crate) fn input(&self) -> MutexGuard<'_, Buffer> {
        locked(&self.input)
    }

    pub(crate) fn app(&self) -> Option<Shared<Record>> {
        locked(&self.app).clone()
    }

    pub(crate) fn publish(&self, app: Option<Shared<Record>>) {
        *locked(&self.app) = app;
    }

    pub(crate) fn boot_cleanup(&self) -> MutexGuard<'_, Vec<Deferred>> {
        locked(&self.boot_cleanup)
    }

    pub(crate) fn scope(&self) -> Shared<ConcurrentScope> {
        locked(&self.scope).clone()
    }

    /// The program's scope as a value.
    pub(crate) fn scope_value(&self) -> Value {
        Value::Handle(Handle::new(self.scope()))
    }

    /// Gives up every task there is, for the next program or test to start
    /// with none.
    pub(crate) fn abandon_tasks(&self) {
        let tasks = self.schedule(|scheduler| scheduler.clear());
        drop(tasks);
        for binding in &self.bindings {
            binding.abandon();
        }
        *locked(&self.scope) = Shared::new(ConcurrentScope::program());
    }

    /// Reports the failure of work that nothing waits for (`ReportFailure` in
    /// rt/programscope.go). No capture takes it.
    pub(crate) fn report(&self, what: &str, panicked: bool, message: &str) {
        let how = if panicked { "panicked" } else { "trapped" };
        let text = format!("nomi: {what} {how}: {message}\n");
        self.write(Standard::Error, text.as_bytes());
    }

    /// Starts a virtual clock at the date Go's starts at (testing/synctest),
    /// for a test that asks for one.
    pub(crate) fn start_in_2000(&self) {
        *locked(&self.date) = Some(YEAR_2000);
    }

    pub(crate) fn set_clock(&self, clock: Clock) {
        *locked(&self.date) = start_of(clock);
        if let Some(debug) = &self.debug {
            debug.clock_starts();
        }
        self.schedule(|scheduler| scheduler.set_clock(clock));
    }

    /// The program's time, in nanoseconds.
    pub(crate) fn now(&self) -> u64 {
        locked(&self.scheduler).now()
    }

    /// The wall clock, in nanoseconds since 1970.
    pub(crate) fn wall_clock(&self) -> i64 {
        match *locked(&self.date) {
            Some(start) => start.saturating_add_unsigned(self.now()),
            None => since_1970(),
        }
    }

    pub(crate) fn number_task(&self) -> u64 {
        locked(&self.scheduler).number()
    }

    /// Queues a run behind those that can go on.
    pub(crate) fn queue(&self, mut run: Box<Run>) {
        if let Some(debug) = &self.debug {
            debug.adopt(&mut run);
        }
        let late = self.schedule(|scheduler| scheduler.queue(run));
        drop(late);
    }

    /// Puts a run into what it waits for.
    pub(crate) fn park(&self, run: Box<Run>, wait: Wait) {
        let on = wait.on.clone();
        let stop = wait.stop.clone();
        let Ok(id) = self.schedule(|scheduler| scheduler.park(run, wait)) else {
            return;
        };
        // What has happened meanwhile wakes nothing by itself.
        if stop.as_ref().is_some_and(|t| !t.canceled.enlist(id)) {
            return self.wake(id, Err(Halt::Canceled));
        }
        if let Some(on) = &on {
            on.list(self, id);
        }
        // Another worker may have ended the wait before it was listed, and
        // then nothing takes it off a list.
        if !locked(&self.scheduler).waits(id) {
            unlist(id, on.as_ref(), stop.as_ref());
        }
    }

    /// Ends a wait with the answer of what it waits for, which has taken it
    /// off its list and may hold a lock of its own. False when something else
    /// has ended the wait.
    pub(crate) fn answer(&self, id: WaitId, value: Value) -> bool {
        let wait = self.schedule(|scheduler| scheduler.unpark(id, Ok(value)));
        let ended = wait.is_some();
        unlist(id, None, wait.and_then(|wait| wait.stop).as_ref());
        ended
    }

    /// Ends a wait for another reason, unless something else has.
    pub(crate) fn wake(&self, id: WaitId, with: Result<Value, Halt>) {
        let wait = self.schedule(|scheduler| scheduler.unpark(id, with));
        if let Some(wait) = wait {
            unlist(id, wait.on.as_ref(), wait.stop.as_ref());
        }
    }

    /// Puts a value on a queue when a time has passed.
    pub(crate) fn put_after(&self, delay: u64, queue: Shared<Queue>, value: Value) {
        self.schedule(|scheduler| scheduler.put_after(delay, queue, value));
    }

    /// A name no other walk of the run has.
    pub(crate) fn walk(&self) -> WalkId {
        self.walks.fetch_add(1, Ordering::Relaxed)
    }

    /// The handle of an embedded file: its place among those the run has
    /// named (rt/embedded.go).
    pub(crate) fn embed(&self, file: EmbeddedFile) -> usize {
        let mut embedded = locked(&self.embedded);
        let known = embedded.iter().position(|f| *f == file);
        known.unwrap_or_else(|| {
            embedded.push(file);
            embedded.len() - 1
        })
    }

    /// The embedded file a handle names.
    pub(crate) fn embedded(&self, handle: usize) -> Option<EmbeddedFile> {
        locked(&self.embedded).get(handle).cloned()
    }
}
