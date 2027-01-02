//! A pseudo-terminal, with this process at the side of whoever types.
//!
//! A leader that an interrupt does not end has the terminal, runs the command,
//! says how it exited and waits for a line. So the terminal is there after the
//! command, as it is in a shell, and its mode can be read, and a key that
//! interrupts reaches the command as the terminal sends it. The leader is this
//! binary, which runs itself: `leads_a_session` is a test that does nothing, but
//! in the process that [`Pty::start`] makes.
//!
//! On Unix a process takes a terminal as its session's only from inside, which
//! takes `unsafe` code between a fork and an exec. So the leader takes it, and
//! then a shell takes the leader's place.
//!
//! On Windows the terminal is a pseudoconsole (`portable-pty`), and only a
//! process at it can read its modes. So the leader stays, and answers this
//! process each time that it asks for them. What the console shows is not what the
//! command wrote: it draws its screen, with its own sequences for color and for
//! where a text goes. A test waits for a text that is within a line.

use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use crate::child::{settled, until};
use system::Terminal;

/// Says in the environment that this process is to lead a terminal's session.
const LEADS: &str = "LIVE_TEST_LEADS";

const ROWS: u16 = 40;
const COLUMNS: u16 = 100;

#[test]
fn leads_a_session() {
    if let Some(how) = std::env::var_os(LEADS) {
        let mut words = std::env::args_os().skip_while(|x| x != "--").skip(1);
        let mut command = Command::new(words.next().unwrap());
        command.args(words).env_remove(LEADS);
        system::leads(&command, &how);
    }
}

type Writes = Arc<Mutex<Box<dyn Write + Send>>>;

/// A command at a terminal of 40 rows and 100 columns.
pub struct Pty {
    terminal: Terminal,
    typed: Writes,
    original: Seen,
    /// What was written to the terminal and no wait has taken.
    shown: Arc<Mutex<Vec<u8>>>,
}

impl Pty {
    /// `nomi-rs` with these words and variables, in `dir`.
    pub fn start(dir: &Path, words: &[&str], variables: &[(&str, &str)]) -> Pty {
        let mut leader = Command::new(std::env::current_exe().unwrap());
        leader.args(["--exact", "pty::leads_a_session", "--nocapture", "--"]);
        leader.arg(env!("CARGO_BIN_EXE_nomi-rs")).args(words);
        let mut leader = settled(leader, dir);
        leader.envs(variables.iter().copied());
        let (terminal, mut from, to) = Terminal::start(leader);
        let typed: Writes = Arc::new(Mutex::new(to));
        let shown = Arc::new(Mutex::new(Vec::new()));
        let (to, answers) = (shown.clone(), typed.clone());
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut chunk) {
                let chunk = &chunk[..count];
                to.lock().unwrap().extend_from_slice(chunk);
                // A pseudoconsole asks where the cursor is, and shows nothing
                // until it knows.
                if cfg!(windows) && chunk.windows(4).any(|x| x == b"\x1b[6n") {
                    answers.lock().unwrap().write_all(b"\x1b[1;1R").unwrap();
                }
            }
        });
        Pty {
            original: terminal.mode(),
            terminal,
            typed,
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
        let mut typed = self.typed.lock().unwrap();
        typed.write_all(text.as_bytes()).unwrap();
        typed.flush().unwrap();
    }

    /// Types the key that sends SIGINT in a mode that has signals.
    pub fn interrupts(&mut self) {
        self.types(system::INTERRUPTS);
    }

    /// Types the key that ends the input of a program that reads lines.
    pub fn ends_input(&mut self) {
        self.types(system::ENDS_INPUT);
    }

    pub fn mode(&self) -> Seen {
        self.terminal.mode()
    }

    /// The process group of the shell and what it runs.
    #[cfg(unix)]
    pub fn group(&self) -> rustix::process::Pid {
        self.terminal.group()
    }

    /// Requires the terminal's mode to be the one that it was found in.
    #[track_caller]
    pub fn is_as_it_was(&self) {
        assert_eq!(self.mode(), self.original);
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

/// The part of a terminal's mode that a program changes.
#[derive(Debug, PartialEq, Eq)]
pub struct Seen {
    /// It shows what is typed.
    pub echo: bool,
    /// It gives whole lines.
    pub lines: bool,
    /// Ctrl-C sends a signal.
    pub signals: bool,
    /// It gives each key as a terminal sends it: a carriage return stays one on
    /// Unix, and an arrow is a sequence on Windows.
    pub keys: bool,
    /// It writes a carriage return with a line feed.
    pub output: bool,
    /// What else there is of it: how much a read waits for and how long on Unix,
    /// and the whole modes of input and output on Windows.
    rest: [u32; 2],
}

impl Seen {
    pub fn is_raw(&self) -> bool {
        !self.echo && !self.lines && self.keys
    }
}

#[cfg(unix)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    use rustix::fs::{open, Mode, OFlags};
    use rustix::process::{ioctl_tiocsctty, setsid, Pid};
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use rustix::termios::{
        tcgetattr, tcsetwinsize, InputModes, LocalModes, OutputModes, SpecialCodeIndex, Winsize,
    };

    use super::{Seen, COLUMNS, LEADS, ROWS};

    /// Ctrl-C.
    pub(super) const INTERRUPTS: &str = "\x03";

    /// Ctrl-D.
    pub(super) const ENDS_INPUT: &str = "\x04";

    /// The command has the signal's default action.
    const SHELL: &str = r#"trap : INT; "$@"; echo "[exited $?]"; read line"#;

    pub(super) fn leads(command: &Command, _: &OsStr) {
        setsid().unwrap();
        ioctl_tiocsctty(std::io::stdin()).unwrap();
        let mut shell = Command::new("/bin/sh");
        // The words of the command are after what the shell calls itself.
        shell
            .args(["-c", SHELL, "sh"])
            .arg(command.get_program())
            .args(command.get_args())
            .env_remove(LEADS);
        panic!("no shell: {}", shell.exec());
    }

    pub(super) struct Terminal {
        leader: Child,
        terminal: OwnedFd,
    }

    impl Terminal {
        pub(super) fn start(
            mut leader: Command,
        ) -> (Terminal, Box<dyn Read + Send>, Box<dyn Write + Send>) {
            let typed = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
            grantpt(&typed).unwrap();
            unlockpt(&typed).unwrap();
            let name = ptsname(&typed, Vec::new()).unwrap();
            let name = OsString::from_vec(name.into_bytes());
            let open = || open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
            let terminal = open();
            let size = Winsize {
                ws_row: ROWS,
                ws_col: COLUMNS,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            tcsetwinsize(&terminal, size).unwrap();
            leader.env(LEADS, "1");
            leader.stdin(open()).stdout(open()).stderr(open());
            let leader = leader.spawn().unwrap();
            let typed = File::from(typed);
            let shown = typed.try_clone().unwrap();
            let terminal = Terminal { leader, terminal };
            (terminal, Box::new(shown), Box::new(typed))
        }

        pub(super) fn mode(&self) -> Seen {
            let mode = tcgetattr(&self.terminal).unwrap();
            let has = |x| mode.local_modes.contains(x);
            let code = |x| mode.special_codes[x].into();
            Seen {
                echo: has(LocalModes::ECHO),
                lines: has(LocalModes::ICANON),
                signals: has(LocalModes::ISIG),
                keys: !mode.input_modes.contains(InputModes::ICRNL),
                output: mode.output_modes.contains(OutputModes::OPOST),
                rest: [code(SpecialCodeIndex::VMIN), code(SpecialCodeIndex::VTIME)],
            }
        }

        pub(super) fn group(&self) -> Pid {
            Pid::from_child(&self.leader)
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            // The end of the session's leader takes the terminal from the rest.
            let _ = self.leader.kill();
            let _ = self.leader.wait();
        }
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::OsStr;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::Command;
    use std::sync::OnceLock;

    use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
    use winapi_util::console::mode;
    use winapi_util::HandleRef;

    use super::{Seen, COLUMNS, LEADS, ROWS};
    use crate::child::{until, LONGEST};

    /// Ctrl-Break going down, as a terminal gives a pseudoconsole a key: its
    /// number, its scan code, no character, that it is down, that the left Ctrl
    /// is too, and once. Ctrl-C can be off for this process, as it is for one
    /// that is made with a process group of its own, and is then off for what it
    /// starts. Ctrl-Break never is, and `nomi_vm` takes it as the same signal.
    pub(super) const INTERRUPTS: &str = "\x1b[3;70;0;1;8;1_";

    /// Ctrl-Z, at which a console ends a read at once, with no Enter. Ctrl-D is a
    /// character of the line there.
    pub(super) const ENDS_INPUT: &str = "\x1a";

    /// Runs the command, and answers each octet that comes from the address `to`
    /// with the modes of the console's input and output.
    pub(super) fn leads(command: &Command, to: &OsStr) {
        // Ctrl-Break comes to each process at the console, and this one hears it
        // as a command that goes on.
        let _stops = nomi_vm::hear_command_stops().unwrap();
        let mut asked = TcpStream::connect(to.to_str().unwrap()).unwrap();
        let mut answer = move || {
            let asks = asked.read_exact(&mut [0]);
            let modes = [HandleRef::stdin(), HandleRef::stdout()].map(|x| mode(x).unwrap());
            asks.and_then(|()| asked.write_all(&modes.map(u32::to_le_bytes).concat()))
        };
        // The first is the mode that the command finds.
        answer().unwrap();
        std::thread::spawn(move || while answer().is_ok() {});
        let mut runs = Command::new(command.get_program());
        runs.args(command.get_args()).env_remove(LEADS);
        let status = runs.status().unwrap();
        println!("[exited {}]", status.code().unwrap());
        let _ = std::io::stdin().read_line(&mut String::new());
    }

    pub(super) struct Terminal {
        leader: Box<dyn Child + Send + Sync>,
        /// The pseudoconsole, which ends with this.
        _console: Box<dyn MasterPty + Send>,
        listener: TcpListener,
        /// Where the leader answers, once it was asked.
        modes: OnceLock<TcpStream>,
    }

    impl Terminal {
        pub(super) fn start(
            leader: Command,
        ) -> (Terminal, Box<dyn Read + Send>, Box<dyn Write + Send>) {
            let size = PtySize {
                rows: ROWS,
                cols: COLUMNS,
                pixel_width: 0,
                pixel_height: 0,
            };
            let pair = native_pty_system().openpty(size).unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            // The same command, as the crate has one.
            let mut made = CommandBuilder::new(leader.get_program());
            made.args(leader.get_args());
            made.env_clear();
            for (name, value) in std::env::vars_os() {
                made.env(name, value);
            }
            for (name, value) in leader.get_envs() {
                match value {
                    Some(value) => made.env(name, value),
                    None => made.env_remove(name),
                }
            }
            made.env(LEADS, listener.local_addr().unwrap().to_string());
            made.cwd(leader.get_current_dir().unwrap());
            let shown = pair.master.try_clone_reader().unwrap();
            let typed = pair.master.take_writer().unwrap();
            let terminal = Terminal {
                leader: pair.slave.spawn_command(made).unwrap(),
                _console: pair.master,
                listener,
                modes: OnceLock::new(),
            };
            (terminal, shown, typed)
        }

        pub(super) fn mode(&self) -> Seen {
            let mut modes = self.modes.get_or_init(|| {
                let mut came = None;
                until(|| {
                    came = self.listener.accept().ok();
                    came.is_some()
                });
                let (modes, _) = came.expect("the leader has started");
                modes.set_nonblocking(false).unwrap();
                modes.set_read_timeout(Some(LONGEST)).unwrap();
                modes
            });
            modes.write_all(&[0]).unwrap();
            let mut read = || {
                let mut mode = [0; 4];
                modes.read_exact(&mut mode).unwrap();
                u32::from_le_bytes(mode)
            };
            let (input, output) = (read(), read());
            Seen {
                echo: input & 0x4 != 0,
                lines: input & 0x2 != 0,
                signals: input & 0x1 != 0,
                keys: input & 0x200 != 0,
                output: output & 0x1 != 0,
                rest: [input, output],
            }
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            let _ = self.leader.kill();
            let _ = self.leader.wait();
        }
    }
}
