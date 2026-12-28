//! What every task of a program's run reaches and none owns.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nomi_host::{Buffer, Display, FileSystem, Standard};
use nomi_rt::{Fault, Halt, Handle, Record, Shared, Str, Value};

use crate::frame::{Deferred, WalkId};
use crate::once::Cell;
use crate::output::Sink;
use crate::program::Program;
use crate::queue::Queue;
use crate::schedule::{Clock, Scheduler, Stop};
use crate::served::ConcurrentScope;
use crate::task::{Own, Run, Source, Wait, WaitId};

/// What a program finds around it.
pub struct Host {
    /// Its standard input. A read that waits for it holds up every task.
    pub input: Box<dyn Read + Send>,
    pub files: Shared<FileSystem>,
    /// What it draws on.
    pub display: Option<Shared<Display>>,
    /// What takes the text it writes. Without one the run keeps it all and
    /// answers it at its end ([`Ran::output`](crate::Ran::output)).
    pub output: Option<Sink>,
}

/// No input, the disk, and nothing to draw on.
impl Default for Host {
    fn default() -> Host {
        Host {
            input: Box::new(std::io::empty()),
            files: FileSystem::disk(None),
            display: None,
            output: None,
        }
    }
}

pub(crate) struct World {
    pub(crate) program: Shared<Program>,
    /// The module-level bindings, by their place among the program's.
    pub(crate) bindings: Vec<Cell>,
    output: Mutex<Sink>,
    /// What the last call of the main line came to, until that takes it.
    answer: Mutex<Option<Answered>>,
    /// The program's standard input, which no task reads in the middle of
    /// another's read.
    input: Mutex<Buffer>,
    /// The file system it reaches.
    pub(crate) files: Shared<FileSystem>,
    /// What it draws on.
    pub(crate) display: Option<Shared<Display>>,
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
    /// The scope the program's tasks run on, until it is over.
    scope: Mutex<Shared<ConcurrentScope>>,
    pub(crate) scheduler: Mutex<Scheduler>,
}

/// The answer of a call of the main line, and what the next takes up.
type Answered = (Result<Value, Stop>, Own);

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

impl World {
    /// The world of a program that may take `steps` steps. What it writes is
    /// dropped when `host` has no output.
    pub(crate) fn new(program: Shared<Program>, steps: u64, clock: Clock, host: Host) -> World {
        World {
            bindings: (0..program.bindings()).map(|_| Cell::default()).collect(),
            program,
            output: Mutex::new(host.output.unwrap_or_else(|| Box::new(|_, _| {}))),
            answer: Mutex::default(),
            input: Mutex::new(Buffer::standard_input(host.input)),
            files: host.files,
            display: host.display,
            date: Mutex::new(start_of(clock)),
            app: Mutex::default(),
            boot_cleanup: Mutex::default(),
            embedded: Mutex::default(),
            walks: AtomicU64::new(0),
            scope: Mutex::new(Shared::new(ConcurrentScope::program())),
            scheduler: Mutex::new(Scheduler::new(clock, steps)),
        }
    }

    /// Writes a text to a standard stream, whole.
    pub(crate) fn write(&self, to: Standard, text: &str) {
        if !text.is_empty() {
            (*locked(&self.output))(to, text);
        }
    }

    /// Gives the main line what its call came to.
    pub(crate) fn answer_main(&self, answer: Result<Value, Stop>, own: Own) {
        locked(&self.answer).get_or_insert((answer, own));
    }

    pub(crate) fn take_answer(&self) -> Option<Answered> {
        locked(&self.answer).take()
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
        let tasks = locked(&self.scheduler).clear();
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
        self.write(Standard::Error, &text);
    }

    /// Starts a virtual clock at the date Go's starts at (testing/synctest),
    /// for a test that asks for one.
    pub(crate) fn start_in_2000(&self) {
        *locked(&self.date) = Some(YEAR_2000);
    }

    pub(crate) fn set_clock(&self, clock: Clock) {
        *locked(&self.date) = start_of(clock);
        locked(&self.scheduler).set_clock(clock);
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
    pub(crate) fn queue(&self, run: Box<Run>) {
        locked(&self.scheduler).queue(run);
    }

    /// Puts a run into what it waits for.
    pub(crate) fn park(&self, run: Box<Run>, wait: Wait) {
        let on = wait.on.clone();
        let stop = wait.stop.clone();
        let id = locked(&self.scheduler).park(run, wait);
        // What has happened meanwhile wakes nothing by itself.
        if stop.is_some_and(|token| !token.canceled.enlist(id)) {
            self.wake(id, Err(Halt::Canceled));
        } else if let Some(on) = on {
            on.list(self, id);
        }
    }

    /// Ends a wait with the answer of what it waits for, which has taken it
    /// off its list and may hold a lock of its own. False when something else
    /// has ended the wait.
    pub(crate) fn answer(&self, id: WaitId, value: Value) -> bool {
        let ended = locked(&self.scheduler).unpark(id, Ok(value));
        let Some((run, wait)) = ended else {
            return false;
        };
        if let Some(token) = &wait.stop {
            token.canceled.unlist(id);
        }
        self.queue(run);
        true
    }

    /// Ends a wait for another reason, unless something else has.
    pub(crate) fn wake(&self, id: WaitId, with: Result<Value, Halt>) {
        let Some((run, wait)) = locked(&self.scheduler).unpark(id, with) else {
            return;
        };
        if let Some(on) = &wait.on {
            on.unlist(id);
        }
        if let Some(token) = &wait.stop {
            token.canceled.unlist(id);
        }
        self.queue(run);
    }

    /// Puts a value on a queue when a time has passed.
    pub(crate) fn put_after(&self, delay: u64, queue: Shared<Queue>, value: Value) {
        locked(&self.scheduler).put_after(delay, queue, value);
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
