//! Where a program's time goes, by function: `--profile` and `NOMI_PROFILE`
//! (internal/vm/profile.go).
//!
//! A thread adds a tick for each millisecond. The machine takes the ticks that
//! have come and charges them to the calls in progress:
//!
//! - every few steps, since it gives a program that is profiled its steps a few
//!   at a time;
//! - after a call of the engine itself that ticks came in, such as `Map.get`.
//!   They are charged to that call, and those from before it to its caller;
//! - after a wait, to the call that waited.
//!
//! What the machine runs is not changed by it: a program is linked for its
//! profile, as for a debugger, and one that has none asks for nothing.
//!
//! A function that ends in a call of the library's (`Iter.sum`) has left its
//! frame to that. It is shown below it all the same.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nomi_image::{FuncId, Pos, StrId};
use nomi_rt::Str;

use crate::debug::{shown, Doing, Shown};
use crate::frame::Stack;
use crate::intrinsics::Intrinsic;
use crate::native::Answer;
use crate::program::Program;
use crate::task::{Request, Wait};
use crate::world::{locked, since_1970};

mod report;

/// The time that a tick stands for.
const TICK: Duration = Duration::from_millis(1);

/// How many calls of a stack are told apart, from the innermost on.
const DEEPEST: usize = 512;

/// What is known of where one run's time goes.
pub(crate) struct Profile {
    /// The file it is written to beside its table, when it is.
    file: Option<String>,
    /// How its table shows a file of the program's.
    shown: Shows,
    /// The ticks that have come and are charged to nothing yet.
    pending: Arc<AtomicU64>,
    strides: AtomicU64,
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Seen {
    clock: Option<Ticking>,
    stacks: HashMap<Standing, u64>,
}

struct Ticking {
    began: Instant,
    /// When it began, in nanoseconds since 1970.
    date: i64,
    /// The thread ends once this is gone.
    _until: Sender<()>,
}

/// How a file is shown, by its path in the image.
type Shows = fn(&str) -> &str;

/// Where a run stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Standing {
    /// The calls in progress, the innermost first.
    calls: Vec<Called>,
    /// The file and the line that the innermost is at, and whether that is one
    /// of std's.
    at: (StrId, i32, bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Called {
    Nomi(FuncId),
    /// The engine itself, by the name of what it does.
    Engine(String),
}

/// A call of the engine itself that ticks came in or before.
pub(crate) struct Crossing {
    name: Str,
    before: u64,
    during: u64,
}

impl Profile {
    /// What the value of `NOMI_PROFILE` asks for: 1 for a table, and any other
    /// for a file too.
    pub(crate) fn asked(how: &str, shown: Shows) -> Option<Profile> {
        if matches!(how, "" | "0") {
            return None;
        }
        Some(Profile {
            file: (how != "1").then(|| how.to_owned()),
            shown,
            pending: Arc::default(),
            strides: AtomicU64::new(0),
            seen: Mutex::default(),
        })
    }

    pub(crate) fn start(&self) {
        let (until, over) = channel();
        let began = Instant::now();
        let pending = self.pending.clone();
        std::thread::spawn(move || {
            let mut given = 0;
            // One that slept for longer than it asked makes up for it.
            while over.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
                let all = (began.elapsed().as_nanos() / TICK.as_nanos()) as u64;
                pending.fetch_add(all - given, Ordering::Relaxed);
                given = all;
            }
        });
        locked(&self.seen).clock = Some(Ticking {
            began,
            date: since_1970(),
            _until: until,
        });
    }

    /// The ticks that have come since they were last taken.
    pub(crate) fn takes(&self) -> u64 {
        match self.pending.load(Ordering::Relaxed) {
            0 => 0,
            _ => self.pending.swap(0, Ordering::Relaxed),
        }
    }

    /// How many steps the machine takes before it looks again, 1 to 16. It
    /// changes, so that no loop is always looked at in the same place.
    pub(crate) fn stride(&self) -> u64 {
        let at = self.strides.fetch_add(1, Ordering::Relaxed);
        1 + (at.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 60)
    }

    pub(crate) fn charge(&self, standing: Standing, ticks: u64) {
        if ticks > 0 && !standing.calls.is_empty() {
            *locked(&self.seen).stacks.entry(standing).or_default() += ticks;
        }
    }

    /// Charges what came of a call of the engine itself, which the innermost
    /// call of `stack` made.
    pub(crate) fn crossed(&self, program: &Program, stack: &Stack, crossing: Crossing) {
        let mut standing = Standing::of(program, stack, None);
        self.charge(standing.clone(), crossing.before);
        let name = Called::Engine(crossing.name.to_string());
        standing.calls.insert(0, name);
        self.charge(standing, crossing.during);
    }

    /// Ends it, and answers what is printed of it.
    pub(crate) fn finish(&self, program: &Program) -> String {
        let mut seen = locked(&self.seen);
        let Some(clock) = seen.clock.take() else {
            return String::new();
        };
        let taken = report::Taken {
            began: clock.date,
            elapsed: clock.began.elapsed(),
            stacks: std::mem::take(&mut seen.stacks),
        };
        drop(seen);
        let table = taken.table(program, self.shown);
        let Some(file) = &self.file else {
            return format!("\n{table}");
        };
        let said = match std::fs::write(Path::new(file), taken.pprof(program)) {
            Ok(()) => format!("\nwrote {file} in pprof's format, a gzipped profile.proto, which any pprof viewer reads; `pprof -http=: {file}` shows it as a graph and a flame graph\n"),
            Err(why) => {
                let why = nomi_host::words(&why);
                format!("nomi: the profile was not written: open {file}: {why}\n")
            }
        };
        format!("\n{table}{said}")
    }
}

impl Standing {
    /// Where the run with this stack stands, which starts to wait or has its
    /// turn later.
    pub(crate) fn of(program: &Program, stack: &Stack, waits: Option<&Wait>) -> Standing {
        let doing = waits.map_or(Doing::Later, Doing::Waits);
        let mut calls = Vec::new();
        let mut innermost = None;
        for frame in shown(program, stack, &doing) {
            match frame {
                Shown::Call { at, point, .. } => {
                    innermost.get_or_insert(point.pos);
                    calls.push(Called::Nomi(at.func));
                    calls.extend(at.entered.map(|(func, _)| Called::Nomi(func)));
                }
                // The Go engine does these in the function that asks for them.
                Shown::Native { name, .. } if name.starts_with("Iter.") => {}
                Shown::Native { name, pos } => {
                    innermost.get_or_insert(pos);
                    calls.push(Called::Engine(name));
                }
            }
            if calls.len() >= DEEPEST {
                break;
            }
        }
        let Pos {
            file, line, stdlib, ..
        } = innermost.unwrap_or_default();
        Standing {
            calls,
            at: (file, line, stdlib),
        }
    }
}

impl Program {
    /// The program with its run profiled, as the value of `NOMI_PROFILE` asks:
    /// not for nothing or 0, 1 for a table on standard error when it ends, and
    /// any other names a file that the profile is written to beside that. `shown`
    /// is how the table shows a file of the program's, by its path in the image.
    pub fn profiled(mut self, how: &str, shown: fn(&str) -> &str) -> Program {
        self.profile = Profile::asked(how, shown);
        self.unlink();
        self
    }
}

/// Has the ticks that come in a call of the engine itself be charged to it.
pub(crate) fn measured(name: &Str, native: Intrinsic) -> Intrinsic {
    let name = name.clone();
    Arc::new(move |cx, pos, args| {
        let Some(profile) = &cx.program.profile else {
            return native(cx, pos, args);
        };
        let before = profile.takes();
        let answer = native(cx, pos, args);
        let during = profile.takes();
        match answer {
            Ok(Answer::Value(value)) if before + during > 0 => {
                let crossing = Crossing {
                    name: name.clone(),
                    before,
                    during,
                };
                Ok(Answer::Ask(Request::Took(Box::new((crossing, value)))))
            }
            // One that waits or calls a function is seen in the stack.
            answer => {
                profile
                    .pending
                    .fetch_add(before + during, Ordering::Relaxed);
                answer
            }
        }
    })
}

#[cfg(test)]
mod tests;
