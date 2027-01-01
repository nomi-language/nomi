//! A process that a test talks to while it runs.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child as Process, Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nomi_project::files::real;
#[cfg(unix)]
pub use rustix::process::Signal;

use crate::interrupt::{interrupt, start};

/// How long a test waits for what is to come.
pub const LONGEST: Duration = Duration::from_secs(60);

/// The status of what Ctrl-C ended that does not handle it: a shell's for it on
/// Unix, and `STATUS_CONTROL_C_EXIT` on Windows.
pub const CTRL_C_STATUS: i32 = if cfg!(windows) {
    0xC000_013A_u32.cast_signed()
} else {
    130
};

/// The one signal that a console of Windows has for a process that a test
/// started ([`interrupt`]).
#[cfg(windows)]
#[derive(Clone, Copy)]
pub struct Signal;

#[cfg(windows)]
impl Signal {
    pub const INT: Signal = Signal;
}

/// How long between two looks at what no event tells of.
const LOOK: Duration = Duration::from_millis(5);

/// Waits until `is_so`. False when it has not come.
pub fn until(is_so: impl FnMut() -> bool) -> bool {
    within(LONGEST, is_so)
}

fn within(time: Duration, mut is_so: impl FnMut() -> bool) -> bool {
    let began = Instant::now();
    while !is_so() {
        if began.elapsed() > time {
            return false;
        }
        std::thread::sleep(LOOK);
    }
    true
}

/// A directory of the test `name`'s own, with `files` in it.
pub fn directory(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("live");
    let dir = dir.join(name);
    // One that an earlier run left.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    real(&dir).unwrap()
}

/// `nomi-rs` with these words, in `dir`, with no setting of this process's.
pub fn nomi(dir: &Path, words: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    command.args(words);
    settled(command, dir)
}

/// `command` in `dir`, with a home there and no setting of this process's.
pub fn settled(mut command: Command, dir: &Path) -> Command {
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("NOMI_") {
            command.env_remove(name);
        }
    }
    for name in ["NO_COLOR", "CLICOLOR_FORCE"] {
        command.env_remove(name);
    }
    let of_unix = ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"];
    let of_windows = ["USERPROFILE", "APPDATA", "LOCALAPPDATA"];
    for name in of_unix.into_iter().chain(of_windows) {
        command.env(name, dir);
    }
    command.env("NOMI_ARTIFACT_CACHE", "off");
    command.env("TERM", "xterm").current_dir(dir);
    command
}

/// A process whose output comes by a pipe. It is killed when it is dropped.
pub struct Child {
    process: Process,
    lines: Receiver<String>,
    errors: Option<JoinHandle<String>>,
}

impl Child {
    /// Starts `command` with a pipe on each stream.
    pub fn start(mut command: Command) -> Child {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        command.stderr(Stdio::piped());
        Child::of(command)
    }

    /// Starts `command`, whose output is on a pipe.
    pub fn of(mut command: Command) -> Child {
        let mut process = start(&mut command).unwrap();
        let from = BufReader::new(process.stdout.take().unwrap());
        let (tell, lines) = channel();
        std::thread::spawn(move || {
            let mut each = from.lines().map_while(Result::ok);
            each.try_for_each(|line| tell.send(line))
        });
        let errors = process.stderr.take().map(|mut from| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = from.read_to_string(&mut text);
                text
            })
        });
        Child {
            process,
            lines,
            errors,
        }
    }

    /// Requires the next line of its output to be `want`.
    #[track_caller]
    pub fn says(&mut self, want: &str) {
        match self.lines.recv_timeout(LONGEST) {
            Ok(line) => assert_eq!(line, want),
            Err(_) => {
                // One that is over is not there to kill.
                let _ = self.process.kill();
                panic!("it did not say {want:?}: {}", self.errors());
            }
        }
    }

    /// The next line of its output.
    #[track_caller]
    pub fn line(&mut self) -> String {
        let line = self.lines.recv_timeout(LONGEST);
        line.unwrap_or_else(|why| panic!("no line: {why}"))
    }

    pub fn types(&mut self, text: &str) {
        let to = self.process.stdin.as_mut().unwrap();
        to.write_all(text.as_bytes()).unwrap();
    }

    /// Ends its standard input.
    pub fn closes_input(&mut self) {
        self.process.stdin = None;
    }

    pub fn is_over(&mut self) -> bool {
        self.process.try_wait().unwrap().is_some()
    }

    fn errors(&mut self) -> String {
        let errors = self.errors.take().map(|x| x.join());
        errors.and_then(Result::ok).unwrap_or_default()
    }

    /// Waits for its end. Answers how it ended, the lines that no
    /// [`Child::says`] took, and what it wrote to standard error.
    #[track_caller]
    pub fn ended(mut self) -> (ExitStatus, Vec<String>, String) {
        if !until(|| self.is_over()) {
            let _ = self.process.kill();
            panic!("it did not end: {}", self.errors());
        }
        let status = self.process.wait().unwrap();
        (status, self.lines.iter().collect(), self.errors())
    }

    /// Requires it to end with the status `code` and nothing more to say.
    #[track_caller]
    pub fn exits(self, code: i32) {
        let (status, rest, errors) = self.ended();
        assert_eq!((status.code(), &*errors), (Some(code), ""), "{status}");
        assert_eq!(rest, [""; 0]);
    }
}

impl Child {
    #[cfg(unix)]
    pub fn send(&self, signal: Signal) {
        use rustix::process::{kill_process, Pid};
        match signal {
            Signal::INT => interrupt(&self.process).unwrap(),
            _ => kill_process(Pid::from_child(&self.process), signal).unwrap(),
        }
    }

    #[cfg(windows)]
    pub fn send(&self, _: Signal) {
        interrupt(&self.process).unwrap();
    }

    /// Closes the pipe of its output, once a line comes that nothing takes.
    #[cfg(unix)]
    pub fn closes_output(&mut self) {
        self.lines = channel().1;
    }

    /// Requires `signal` to end it as it ends what does not handle it.
    #[cfg(unix)]
    #[track_caller]
    pub fn dies_of(self, signal: Signal) {
        use std::os::unix::process::ExitStatusExt;
        let (status, rest, errors) = self.ended();
        let by = (status.signal(), &*errors);
        assert_eq!(by, (Some(signal.as_raw()), ""), "{status}");
        assert_eq!(rest, [""; 0]);
    }

    #[cfg(windows)]
    #[track_caller]
    pub fn dies_of(self, _: Signal) {
        self.exits(CTRL_C_STATUS);
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
