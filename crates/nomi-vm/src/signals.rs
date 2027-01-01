//! The signals a process receives.
//!
//! SIGINT and SIGTERM ask a program to stop, when it is the one its process is
//! for ([`Host::stops_on_signals`](crate::Host::stops_on_signals)). The first
//! drains the program's scope while `main` goes on, as the end of `main` does,
//! and `run.rs` then runs what the boot deferred. The second ends the process.
//! They ask it of a command instead when its process runs one program after
//! another ([`hear_command_stops`]).
//!
//! Windows sends neither, and its console tells a program of five events. Ctrl-C
//! and Ctrl-Break are SIGINT here. That the console closes, that the user logs
//! off and that the machine shuts down are SIGTERM, after which Windows gives a
//! process about five seconds whatever it still does. It has none of the signals
//! below, and std says so before it asks for one.
//!
//! SIGHUP, SIGUSR1, SIGUSR2 and SIGWINCH are values of a queue that a task
//! subscribed with (`std::signals`). A [`Feed`] is one signal for one queue. A
//! queue holds a feed's value once: an arrival is dropped while the value of
//! the one before is still to be taken. A feed ends with its task. The drain
//! closes its queue and leaves the signal caught, so one that comes during the
//! shutdown does not end the program early.
//!
//! Signals are the process's, so what wants them is listed in one place. One
//! thread hears them all, or one for each of the two on Windows, and starts when
//! something first wants one. A signal
//! that was wanted and is no longer keeps its handler, and the thread then does
//! what the system would have done (`watch::default_action`).

use std::future::Future;
use std::pin::pin;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, Weak};
use std::task::Poll;

use nomi_image::Pos;
use nomi_rt::{Halt, Handle, Shared, Value, Values};

use crate::frame::Stack;
use crate::native::{Answer, Cx};
use crate::queue::Queue;
use crate::run::Outcome;
use crate::schedule::{drain_call, main_task, Stop};
use crate::task::{Due, Event, Own, Run, Task, Token, Who};
use crate::world::{locked, World};

/// What wants the process's signals.
static WANTED: Mutex<Wanted> = Mutex::new(Wanted {
    feeds: Vec::new(),
    stops: None,
});

struct Wanted {
    feeds: Vec<Feed>,
    /// What SIGINT and SIGTERM stop.
    stops: Option<Stops>,
}

enum Stops {
    Program(Weak<World>),
    Command {
        /// Is given the status that the process is to end with.
        tell: Sender<i32>,
        told: Option<i32>,
    },
}

struct Feed {
    signal: i32,
    /// What each arrival puts on the queue.
    value: Value,
    queue: Shared<Queue>,
    world: Weak<World>,
    /// What cancels the task that subscribed, and its end.
    token: Shared<Token>,
    ended: Shared<Event>,
    /// The program shuts down. The queue is closed, and the signal is dropped.
    drains: bool,
}

impl Feed {
    fn is_of(&self, world: &World) -> bool {
        std::ptr::eq(self.world.as_ptr(), world)
    }

    fn is_live(&self) -> bool {
        let goes_on = || !self.token.is_canceled() && !self.ended.has_happened();
        self.world.strong_count() > 0 && (self.drains || goes_on())
    }
}

/// `signals/host.subscribe(values, names)`: a queue that each arrival of the
/// signal `names[i]` puts `values[i]` on.
pub(crate) fn subscribe(cx: &mut Cx<'_>, _: Pos, args: Values) -> Result<Answer, Halt> {
    let [Value::List(values), Value::List(names)] = &args[..] else {
        return Err(Halt::malformed(format!("signals subscribed with {args:?}")));
    };
    let mut signals = Vec::new();
    for (value, name) in values.iter().zip(names.iter()) {
        let signal = name.as_str().and_then(|name| watch::numbered(name));
        match signal {
            Some(signal) => signals.push((signal, value.clone())),
            None if !watch::HEARS => {}
            None => return Err(Halt::malformed(format!("no signal is named {name:?}"))),
        }
    }
    let queue = Shared::new(Queue::fed());
    let answer = Value::Handle(Handle::new(queue.clone()));
    let mut wanted = locked(&WANTED);
    let scope = cx.world.scope();
    let is_over = scope.on.draining().is_some_and(|e| e.has_happened());
    if is_over || signals.is_empty() {
        drop(wanted);
        queue.close(cx.world);
        return Ok(Answer::Value(answer));
    }
    // The thread that hears of a signal takes the lock this holds, so one that
    // comes before its feed is listed waits for it.
    for (signal, value) in signals {
        watch::catch(signal)?;
        wanted.feeds.push(Feed {
            signal,
            value,
            queue: queue.clone(),
            world: cx.world.shared(),
            token: cx.own.token.clone(),
            ended: cx.task.ended.clone(),
            drains: false,
        });
    }
    Ok(Answer::Value(answer))
}

/// The program begins to shut down, which ends its streams of signals and its
/// hold on the terminal.
pub(crate) fn drain(world: &World) {
    if world.standard {
        nomi_host::restore_terminal();
    }
    let mut wanted = locked(&WANTED);
    wanted.feeds.retain(Feed::is_live);
    let feeds = wanted.feeds.iter_mut().filter(|feed| feed.is_of(world));
    let closing: Vec<_> = feeds
        .map(|feed| {
            feed.drains = true;
            feed.queue.clone()
        })
        .collect();
    drop(wanted);
    for queue in closing {
        queue.close(world);
    }
}

/// Another program begins in the place of the one before it, which wants no
/// signal any more.
pub(crate) fn release(world: &World) {
    locked(&WANTED).feeds.retain(|feed| !feed.is_of(world));
}

/// How far a program has come that SIGINT and SIGTERM stop.
#[derive(Default)]
pub(crate) enum Stopping {
    /// They end the process: the program does not hear them, has not booted,
    /// or its `main` is over.
    #[default]
    Unheard,
    /// They will stop the program.
    Heard,
    /// One has. The program's scope is drained in this task, and this is the
    /// status it ends with.
    Begun(Shared<Task>, i32),
}

/// SIGINT and SIGTERM stop the program from now on.
pub(crate) fn hear_stops(world: &World) -> Result<(), Halt> {
    if !watch::HEARS {
        return Ok(());
    }
    locked(&WANTED).stops = Some(Stops::Program(world.shared()));
    *locked(&world.stopping) = Stopping::Heard;
    watch::STOPS.into_iter().try_for_each(watch::catch)
}

/// SIGINT and SIGTERM stop the command that calls this, which is given the
/// status to end the process with. A second one ends the process at once.
pub fn hear_command_stops() -> Result<Receiver<i32>, Outcome> {
    let (tell, told) = channel();
    locked(&WANTED).stops = Some(Stops::Command { tell, told: None });
    watch::STOPS.into_iter().try_for_each(watch::catch)?;
    Ok(told)
}

/// Goes on with what `main` does until it is over, or until the drain of a
/// signal is, which is `None`.
pub(crate) async fn unless_stopped<T>(
    world: &World,
    main: impl Future<Output = Result<T, Stop>>,
) -> Result<Option<T>, Stop> {
    let mut main = pin!(main);
    std::future::poll_fn(|cx| {
        if let Poll::Ready(ended) = main.as_mut().poll(cx) {
            return Poll::Ready(ended.map(Some));
        }
        let drained = match &*locked(&world.stopping) {
            Stopping::Begun(task, _) => world.take_answer(task),
            _ => None,
        };
        match drained {
            Some((drained, _)) => Poll::Ready(drained.map(|_| None)),
            None => Poll::Pending,
        }
    })
    .await
}

/// `main` is over, after which no signal stops the program. Answers the task
/// that drains its scope and the status it ends with, when one has.
pub(crate) fn main_is_over(world: &World) -> Option<(Shared<Task>, i32)> {
    let mut stopping = locked(&world.stopping);
    match &*stopping {
        Stopping::Begun(task, status) => Some((task.clone(), *status)),
        _ => {
            *stopping = Stopping::Unheard;
            None
        }
    }
}

/// Begins to stop a program. False when it does not hear of such signals.
fn stop(world: &World, status: i32) -> bool {
    let mut stopping = locked(&world.stopping);
    match &*stopping {
        Stopping::Unheard => false,
        Stopping::Begun(_, first) => std::process::exit(*first),
        Stopping::Heard => {
            let task = main_task(Who::Main);
            *stopping = Stopping::Begun(task.clone(), status);
            drop(stopping);
            world.queue(Box::new(Run {
                era: world.era(),
                task,
                member_of: None,
                stack: Stack::default(),
                own: Own::default(),
                due: Due::Start(drain_call()),
                turn: 0,
            }));
            world.call_for_help();
            true
        }
    }
}

/// A signal has come. Only the watch's threads call this.
#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
fn came(signal: i32) {
    let mut wanted = locked(&WANTED);
    if watch::STOPS.contains(&signal) {
        // The status a shell gives a process that the signal ended.
        let status = 128 + signal;
        let is_heard = match &mut wanted.stops {
            Some(Stops::Command {
                told: Some(first), ..
            }) => std::process::exit(*first),
            Some(Stops::Command { tell, told }) => {
                *told = Some(status);
                tell.send(status).is_ok()
            }
            Some(Stops::Program(world)) => {
                let world = world.upgrade();
                drop(wanted);
                world.is_some_and(|world| stop(&world, status))
            }
            None => false,
        };
        if !is_heard {
            watch::default_action(signal);
        }
        return;
    }
    wanted.feeds.retain(Feed::is_live);
    let feeds = wanted.feeds.iter().filter(|feed| feed.signal == signal);
    let to: Vec<_> = feeds
        .map(|feed| (feed.world.clone(), feed.queue.clone(), feed.value.clone()))
        .collect();
    drop(wanted);
    if to.is_empty() {
        watch::default_action(signal);
    }
    for (world, queue, value) in to {
        if let Some(world) = world.upgrade() {
            queue.feed(&world, value);
            world.call_for_help();
        }
    }
}

/// The thread that hears of signals.
#[cfg(unix)]
mod watch {
    use std::io;
    use std::sync::Mutex;

    use nomi_rt::Halt;
    use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGTERM, SIGUSR1, SIGUSR2, SIGWINCH};
    use signal_hook::iterator::{Handle, Signals};

    use crate::world::locked;

    pub(super) const HEARS: bool = true;
    pub(super) const STOPS: [i32; 2] = [SIGINT, SIGTERM];

    pub(super) fn numbered(name: &str) -> Option<i32> {
        Some(match name {
            "SIGHUP" => SIGHUP,
            "SIGUSR1" => SIGUSR1,
            "SIGUSR2" => SIGUSR2,
            "SIGWINCH" => SIGWINCH,
            _ => return None,
        })
    }

    /// Has the thread hear of a signal from now on.
    pub(super) fn catch(signal: i32) -> Result<(), Halt> {
        static THREAD: Mutex<Option<Handle>> = Mutex::new(None);
        let mut thread = locked(&THREAD);
        let caught = match &*thread {
            Some(thread) => thread.add_signal(signal),
            None => start(signal).map(|handle| *thread = Some(handle)),
        };
        caught.map_err(|error| Halt::unsupported(format!("no thread to hear a signal on: {error}")))
    }

    fn start(signal: i32) -> io::Result<Handle> {
        let mut signals = Signals::new([signal])?;
        let handle = signals.handle();
        let thread = std::thread::Builder::new().name("signals".to_owned());
        thread.spawn(move || signals.forever().for_each(super::came))?;
        Ok(handle)
    }

    /// Does what the system does with a signal that nothing handles.
    pub(super) fn default_action(signal: i32) {
        // It fails for a signal it does not know, which is none of these.
        let _ = signal_hook::low_level::emulate_default_handler(signal);
    }
}

/// The threads that hear of the console's events.
#[cfg(windows)]
mod watch {
    use std::future::poll_fn;
    use std::io;
    use std::sync::Mutex;
    use std::task::{Context, Poll};

    use nomi_rt::Halt;
    use tokio::runtime::Builder;
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_logoff, ctrl_shutdown};

    use crate::world::locked;

    /// As Unix numbers them, which the status of a program that one stopped is
    /// made of.
    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;

    pub(super) const HEARS: bool = true;
    pub(super) const STOPS: [i32; 2] = [SIGINT, SIGTERM];

    /// Is ready when the event has come.
    type Event = Box<dyn FnMut(&mut Context<'_>) -> Poll<Option<()>> + Send>;

    pub(super) fn numbered(_: &str) -> Option<i32> {
        None
    }

    /// Has a thread hear of a signal from now on.
    pub(super) fn catch(signal: i32) -> Result<(), Halt> {
        static CAUGHT: Mutex<Vec<i32>> = Mutex::new(Vec::new());
        let mut caught = locked(&CAUGHT);
        if !caught.contains(&signal) {
            start(signal).map_err(|error| {
                Halt::unsupported(format!("no thread to hear a signal on: {error}"))
            })?;
            caught.push(signal);
        }
        Ok(())
    }

    fn start(signal: i32) -> io::Result<()> {
        let mut events = events(signal)?;
        let runtime = Builder::new_current_thread().build()?;
        let thread = std::thread::Builder::new().name("signals".to_owned());
        thread.spawn(move || loop {
            runtime.block_on(poll_fn(|cx| {
                match events.iter_mut().any(|event| event(cx).is_ready()) {
                    true => Poll::Ready(()),
                    false => Poll::Pending,
                }
            }));
            super::came(signal);
        })?;
        Ok(())
    }

    /// The console's events that are a signal.
    fn events(signal: i32) -> io::Result<Vec<Event>> {
        if signal == SIGINT {
            let (mut typed, mut broke) = (ctrl_c()?, ctrl_break()?);
            return Ok(vec![
                Box::new(move |cx| typed.poll_recv(cx)),
                Box::new(move |cx| broke.poll_recv(cx)),
            ]);
        }
        let (mut closes, mut logs_off) = (ctrl_close()?, ctrl_logoff()?);
        let mut shuts_down = ctrl_shutdown()?;
        Ok(vec![
            Box::new(move |cx| closes.poll_recv(cx)),
            Box::new(move |cx| logs_off.poll_recv(cx)),
            Box::new(move |cx| shuts_down.poll_recv(cx)),
        ])
    }

    /// Does what the system does with an event that nothing handles.
    pub(super) fn default_action(_: i32) {
        /// `STATUS_CONTROL_C_EXIT`.
        const ENDED: u32 = 0xC000_013A;
        std::process::exit(ENDED.cast_signed());
    }
}

/// A system that sends a program none of these signals.
#[cfg(not(any(unix, windows)))]
mod watch {
    use nomi_rt::Halt;

    pub(super) const HEARS: bool = false;
    pub(super) const STOPS: [i32; 0] = [];

    pub(super) fn numbered(_: &str) -> Option<i32> {
        None
    }

    pub(super) fn catch(_: i32) -> Result<(), Halt> {
        Err(Halt::unsupported("signals on this operating system"))
    }

    pub(super) fn default_action(_: i32) {}
}

#[cfg(all(test, unix))]
mod tests;
