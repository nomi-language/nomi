//! A pseudo-terminal, with this process at the side of whoever types.
//!
//! A shell that SIGINT does not end leads the terminal's session, runs the
//! command, says how it exited and waits for a line. The command has the
//! signal's default action. So the terminal is there after the command, as it
//! is in a shell, and its mode can be read, and Ctrl-C reaches the command as
//! the terminal sends it.
//!
//! A process takes a terminal as its session's only from inside, which takes
//! `unsafe` code between a fork and an exec. So this binary runs itself:
//! `leads_a_session` is a test that does nothing, but in the process that
//! [`Pty::start`] makes, where it takes the terminal and then the shell takes its
//! place.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child as Process, Command};
use std::sync::{Arc, Mutex};

use rustix::fs::{open, Mode, OFlags};
use rustix::process::{ioctl_tiocsctty, setsid};
use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
use rustix::termios::{
    tcgetattr, tcsetwinsize, InputModes, LocalModes, OutputModes, SpecialCodeIndex, Termios,
    Winsize,
};

use crate::child::{settled, until};

/// Says in the environment that this process is to lead a terminal's session.
const LEADS: &str = "LIVE_TEST_LEADS";

const SHELL: &str = r#"trap : INT; "$@"; echo "[exited $?]"; read line"#;

#[test]
fn leads_a_session() {
    if std::env::var_os(LEADS).is_none() {
        return;
    }
    setsid().unwrap();
    ioctl_tiocsctty(std::io::stdin()).unwrap();
    let words = std::env::args_os().skip_while(|x| x != "--").skip(1);
    let mut shell = Command::new("/bin/sh");
    // The words of the command are after what the shell calls itself.
    shell
        .args(["-c", SHELL, "sh"])
        .args(words)
        .env_remove(LEADS);
    panic!("no shell: {}", shell.exec());
}

/// A command at a terminal of 40 rows and 100 columns.
pub struct Pty {
    leader: Process,
    typed: File,
    terminal: OwnedFd,
    original: Termios,
    /// What was written to the terminal and no wait has taken.
    shown: Arc<Mutex<Vec<u8>>>,
}

impl Pty {
    /// `nomi-rs` with these words and variables, in `dir`.
    pub fn start(dir: &Path, words: &[&str], variables: &[(&str, &str)]) -> Pty {
        let typed = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&typed).unwrap();
        unlockpt(&typed).unwrap();
        let name = ptsname(&typed, Vec::new()).unwrap();
        let name = std::ffi::OsString::from_vec(name.into_bytes());
        let open = || open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
        let terminal = open();
        let size = Winsize {
            ws_row: 40,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&terminal, size).unwrap();
        let mut leader = Command::new(std::env::current_exe().unwrap());
        leader.args(["--exact", "pty::leads_a_session", "--nocapture", "--"]);
        leader.arg(env!("CARGO_BIN_EXE_nomi-rs")).args(words);
        let mut leader = settled(leader, dir);
        leader.env(LEADS, "1").envs(variables.iter().copied());
        leader.stdin(open()).stdout(open()).stderr(open());
        let shown = Arc::new(Mutex::new(Vec::new()));
        let mut from = File::from(typed.try_clone().unwrap());
        let to = shown.clone();
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut chunk) {
                to.lock().unwrap().extend_from_slice(&chunk[..count]);
            }
        });
        Pty {
            leader: leader.spawn().unwrap(),
            typed: typed.into(),
            original: tcgetattr(&terminal).unwrap(),
            terminal,
            shown,
        }
    }

    /// Waits until the terminal has shown `text`, and takes what it has shown to
    /// its end. Answers what came before it.
    #[track_caller]
    pub fn shows(&mut self, text: &str) -> String {
        let mut before = None;
        until(|| {
            let mut shown = self.shown.lock().unwrap();
            let mut places = shown.windows(text.len());
            if let Some(at) = places.position(|x| x == text.as_bytes()) {
                let rest = shown.split_off(at + text.len());
                shown.truncate(at);
                before = Some(String::from_utf8_lossy(&shown).into_owned());
                *shown = rest;
            }
            before.is_some()
        });
        before.unwrap_or_else(|| {
            let shown = self.shown.lock().unwrap();
            panic!("no {text:?} in {:?}", String::from_utf8_lossy(&shown))
        })
    }

    pub fn types(&mut self, text: &str) {
        self.typed.write_all(text.as_bytes()).unwrap();
    }

    pub fn mode(&self) -> Termios {
        tcgetattr(&self.terminal).unwrap()
    }

    /// The process group of the shell and what it runs.
    pub fn group(&self) -> rustix::process::Pid {
        rustix::process::Pid::from_child(&self.leader)
    }

    /// Requires the terminal's mode to be the one that it was found in.
    #[track_caller]
    pub fn is_as_it_was(&self) {
        assert_eq!(Seen::of(&self.mode()), Seen::of(&self.original));
    }

    /// Requires the command to have exited with `code`, and the terminal to be
    /// as it was.
    #[track_caller]
    pub fn exits(&mut self, code: i32) -> String {
        let before = self.shows(&format!("[exited {code}]"));
        self.is_as_it_was();
        before
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // The end of the session's leader takes the terminal from the rest.
        let _ = self.leader.kill();
        let _ = self.leader.wait();
    }
}

/// The part of a terminal's mode that a program changes.
#[derive(Debug, PartialEq, Eq)]
pub struct Seen {
    /// It shows what is typed.
    pub echo: bool,
    /// It gives whole lines.
    pub lines: bool,
    /// Ctrl-C sends a signal.
    pub signals: bool,
    /// It gives a line feed for a carriage return.
    pub returns: bool,
    /// It writes a carriage return with a line feed.
    pub output: bool,
    least: u8,
    time: u8,
}

impl Seen {
    pub fn of(mode: &Termios) -> Seen {
        let has = |x| mode.local_modes.contains(x);
        Seen {
            echo: has(LocalModes::ECHO),
            lines: has(LocalModes::ICANON),
            signals: has(LocalModes::ISIG),
            returns: mode.input_modes.contains(InputModes::ICRNL),
            output: mode.output_modes.contains(OutputModes::OPOST),
            least: mode.special_codes[SpecialCodeIndex::VMIN],
            time: mode.special_codes[SpecialCodeIndex::VTIME],
        }
    }

    pub fn is_raw(&self) -> bool {
        !self.echo && !self.lines && !self.returns
    }
}
