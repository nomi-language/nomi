//! `--watch` of `nomi run` and `nomi test`: runs again whenever a file that the
//! run is made from changes (cmd/nomi/watch.go, cmd/nomi/watch_cmd.go).
//!
//! The files' times and sizes are read again and again, and no event of the
//! system is asked for, so a file that an editor replaces is seen too. A run
//! that goes on when one has changed is stopped ([`Stopper`]), and nothing it
//! writes after that is shown. SIGINT and SIGTERM stop it too, and then the
//! command is over.
//!
//! One thread reads the standard input for all the runs. Each run reads through
//! an [`InputOfRun`], which is at its end once the run is stopped. So a run that
//! waits for a line ends, and the next line is the next run's.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use nomi_vm::{drop_standard, hear_command_stops, Stopper};

use super::files::shown;
use super::{on_its_own_stack, say, Ended, Standard};

/// How often the files are looked at.
const POLL: Duration = Duration::from_millis(250);

/// How long they must stay as they are after a change, so that the writes of
/// one save are one change.
const SETTLES: Duration = Duration::from_millis(100);

/// Calls `run` until a signal stops the command, again after each change of a
/// file. The files are what `always` answers, which is asked at every look, and
/// what `made_from` answers, which is asked before each run.
pub(super) fn watch(
    always: impl Fn() -> Vec<PathBuf>,
    made_from: impl Fn() -> Vec<PathBuf>,
    run: impl Fn(&Stopper, Box<dyn Read + Send>) -> Ended + Sync,
) -> Ended {
    let input = Arc::new(Input::default());
    let mut made = made_from();
    let files = |made: &[PathBuf]| [always(), made.to_vec()].concat();
    let mut watcher = Watcher::over(files(&made))?;
    loop {
        let stopper = Stopper::default();
        let next = std::thread::scope(|scope| {
            let of_run = Box::new(InputOfRun {
                input: input.clone(),
                stopper: stopper.clone(),
            });
            let one = || {
                let ended = on_its_own_stack(|| run(&stopper, of_run));
                if let Ok(Err(why)) = ended {
                    say(Standard::Error, &why);
                }
            };
            let running = scope.spawn(one);
            let next = watcher.next(|| files(&made));
            drop_standard(true);
            stopper.stop();
            input.wake();
            // One that broke down has said why.
            let _ = running.join();
            drop_standard(false);
            next
        });
        match next {
            Next::Changed(names) => {
                let names = listed(&names);
                say(Standard::Error, &format!("{names} changed; running again"));
                made = made_from();
                watcher.look_at(files(&made));
            }
            Next::Signal(status) => return Ok(status),
        }
    }
}

pub(super) enum Next {
    /// These files have.
    Changed(Vec<PathBuf>),
    /// A signal stops the command, which ends with this status.
    Signal(u8),
}

/// When a file was written and its size, or None when it is not there.
type Stamp = Option<(Option<SystemTime>, u64)>;
type Stamps = BTreeMap<PathBuf, Stamp>;

fn stamps(files: Vec<PathBuf>) -> Stamps {
    let stamp = |file: &Path| {
        let found = file.metadata().ok()?;
        Some((found.modified().ok(), found.len()))
    };
    let all = files.into_iter().map(|x| {
        let stamp = stamp(&x);
        (x, stamp)
    });
    all.collect()
}

/// Some files as they were when it last looked, and the signals that stop the
/// command.
pub(super) struct Watcher {
    signals: Receiver<i32>,
    last: Stamps,
}

impl Watcher {
    pub(super) fn over(files: Vec<PathBuf>) -> Result<Watcher, String> {
        let signals = hear_command_stops();
        let signals = signals.map_err(|why| why.end().1.unwrap_or_default())?;
        Ok(Watcher {
            signals,
            last: stamps(files),
        })
    }

    /// Looks at these files from now on.
    pub(super) fn look_at(&mut self, files: Vec<PathBuf>) {
        let mut now = stamps(files);
        // A file that has changed again meanwhile keeps the stamp it had, for
        // the next look to see.
        for (file, stamp) in &mut now {
            if let Some(seen) = self.last.get(file) {
                *stamp = *seen;
            }
        }
        self.last = now;
    }

    /// Waits until one of `files` is another than it was, or until a signal
    /// comes.
    pub(super) fn next(&mut self, files: impl Fn() -> Vec<PathBuf>) -> Next {
        let mut seen = None;
        loop {
            let time = if seen.is_some() { SETTLES } else { POLL };
            match self.signals.recv_timeout(time) {
                Ok(status) => return Next::Signal(status as u8),
                Err(RecvTimeoutError::Timeout) => {}
                // The signals' own end of it lasts as long as the process.
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(time),
            }
            let now = stamps(files());
            match seen {
                None if now != self.last => seen = Some(now),
                None => {}
                Some(before) if before != now => seen = Some(now),
                // It may be as it was at first by now.
                Some(_) if now == self.last => seen = None,
                Some(_) => {
                    let changed = changed(&self.last, &now);
                    self.last = now;
                    return Next::Changed(changed);
                }
            }
        }
    }
}

fn changed(last: &Stamps, now: &Stamps) -> Vec<PathBuf> {
    let is_new = |x: &&PathBuf| last.get(*x) != now.get(*x);
    let gone = last.keys().filter(|x| !now.contains_key(*x));
    now.keys().filter(is_new).chain(gone).cloned().collect()
}

/// Files as a status line names them.
pub(super) fn listed(files: &[PathBuf]) -> String {
    let mut names: Vec<_> = files.iter().map(|x| shown(x)).collect();
    names.sort();
    names.join(", ")
}

/// The standard input that the runs share.
#[derive(Default)]
struct Input {
    read: Mutex<InputRead>,
    came: Condvar,
}

#[derive(Default)]
struct InputRead {
    /// A thread reads it, which the first read of a run starts.
    is_read: bool,
    /// What no run has taken yet.
    rest: Vec<u8>,
    is_over: bool,
}

impl Input {
    fn read(&self) -> MutexGuard<'_, InputRead> {
        self.read.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits on it for as long as `is_so`.
    fn wait(&self, is_so: impl Fn(&InputRead) -> bool) -> MutexGuard<'_, InputRead> {
        let waited = self.came.wait_while(self.read(), |x| is_so(x));
        waited.unwrap_or_else(PoisonError::into_inner)
    }

    /// Has a read that waits look again.
    fn wake(&self) {
        drop(self.read());
        self.came.notify_all();
    }

    fn start(self: &Arc<Input>) {
        if std::mem::replace(&mut self.read().is_read, true) {
            return;
        }
        let input = self.clone();
        // It is never waited for, since only the input ends it.
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            loop {
                let count = match std::io::stdin().read(&mut chunk) {
                    Err(why) if why.kind() == ErrorKind::Interrupted => continue,
                    count => count.unwrap_or(0),
                };
                let mut read = input.wait(|x| !x.rest.is_empty());
                read.rest.extend_from_slice(&chunk[..count]);
                read.is_over = count == 0;
                drop(read);
                input.came.notify_all();
                if count == 0 {
                    return;
                }
            }
        });
    }
}

struct InputOfRun {
    input: Arc<Input>,
    stopper: Stopper,
}

impl Read for InputOfRun {
    /// Answers one line at most, since what a run holds and has not read when it
    /// is stopped is lost to the next.
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        self.input.start();
        let is_stopped = || self.stopper.is_stopped();
        let waits = |x: &InputRead| x.rest.is_empty() && !x.is_over && !is_stopped();
        let mut read = self.input.wait(waits);
        if is_stopped() {
            return Ok(0);
        }
        let line = read.rest.iter().position(|&x| x == b'\n');
        let count = line.map_or(read.rest.len(), |at| at + 1).min(to.len());
        to[..count].copy_from_slice(&read.rest[..count]);
        read.rest.drain(..count);
        drop(read);
        self.input.came.notify_all();
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Sender};

    use super::{listed, stamps, Next, Watcher};

    /// A watcher of a file of its own, what sends it a signal, and the file.
    fn watches(name: &str) -> (Watcher, Sender<i32>, PathBuf) {
        let of = format!("nomi-watch-{}-{name}.nomi", std::process::id());
        let file = std::env::temp_dir().join(of);
        std::fs::write(&file, "1").unwrap();
        let (tell, signals) = channel();
        let last = stamps(vec![file.clone()]);
        (Watcher { signals, last }, tell, file)
    }

    /// The files that the watcher finds changed, when `at` is done at each look,
    /// which has a number from 1 on, and how many looks that took.
    fn changed(watcher: &mut Watcher, file: &Path, at: impl Fn(u32)) -> (String, u32) {
        let looks = Cell::new(0);
        let next = watcher.next(|| {
            looks.set(looks.get() + 1);
            at(looks.get());
            vec![file.to_path_buf()]
        });
        std::fs::remove_file(file).unwrap();
        let Next::Changed(files) = next else {
            panic!("a signal");
        };
        (listed(&files), looks.get())
    }

    /// The first build or run, for one, goes on before the first look.
    #[test]
    fn a_change_before_the_first_look_is_one() {
        let (mut watcher, _tell, file) = watches("early");
        std::fs::write(&file, "one more").unwrap();
        let (files, looks) = changed(&mut watcher, &file, |_| {});
        assert_eq!((files, looks), (listed(&[file]), 2));
    }

    /// It is one change once a look finds what the look before it did.
    #[test]
    fn the_writes_of_one_save_are_one_change() {
        let (mut watcher, _tell, file) = watches("save");
        let (_, looks) = changed(&mut watcher, &file, |look| {
            if look <= 3 {
                std::fs::write(&file, "x".repeat(look as usize + 1)).unwrap();
            }
        });
        assert_eq!(looks, 4);
    }

    #[test]
    fn a_signal_ends_the_wait() {
        let (mut watcher, tell, file) = watches("signal");
        tell.send(130).unwrap();
        let next = watcher.next(|| vec![file.clone()]);
        std::fs::remove_file(&file).unwrap();
        assert!(matches!(next, Next::Signal(130)));
    }
}
