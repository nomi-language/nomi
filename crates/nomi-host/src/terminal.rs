//! std's `terminal/host` and what `io.terminal?` asks: whether a standard
//! stream is a terminal, its size, and the mode that standard input's is in.
//!
//! The terminal is the process's, so the modes it was found in are kept in one
//! place, the last first. The engine puts the first back when its program
//! begins to shut down ([`restore`]). `machine` is what the system does of it:
//! `termios` on Unix, a console on Windows, and nothing in WebAssembly.

#[cfg(windows)]
#[path = "terminal/windows.rs"]
mod machine;
#[cfg(any(windows, test))]
#[path = "terminal/windows_rules.rs"]
mod windows_rules;

use std::io::{IsTerminal, Read};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Halt, Value};

use crate::ask::{begin, Operation, Turn, Wants};
use crate::io_error::{reply, settle, text, Did, IoError};
use crate::streams::{locked, STANDARD};
use crate::system::variable;
use crate::value::Answer;
use crate::{argument, Acting, Context, Got, Pure, Reply, Standard};

/// Whether this process's standard input (0), output (1) or error (2) is a
/// terminal.
pub fn is_terminal(stream: i64) -> bool {
    match stream {
        0 => std::io::stdin().is_terminal(),
        1 => std::io::stdout().is_terminal(),
        _ => std::io::stderr().is_terminal(),
    }
}

/// What a terminal does with what is typed at it.
#[derive(Clone, Copy)]
enum Mode {
    /// It gives each byte as it comes and shows none.
    #[cfg_attr(target_family = "wasm", allow(dead_code))] // None is put in it there.
    Raw {
        signals: bool,
        /// Enter ends a line, as it does out of this mode. It is a carriage
        /// return otherwise.
        #[cfg_attr(windows, allow(dead_code))] // A console keeps keys, not octets.
        lines: bool,
        /// It makes what is written lines, which a console of Windows does in
        /// every mode.
        #[cfg_attr(windows, allow(dead_code))]
        output: bool,
    },
    /// It gives lines and does not show them.
    Hidden,
}

/// A mode that the program holds, and the one before it.
struct Change {
    token: i64,
    before: machine::Settings,
}

struct Modes {
    last: i64,
    changes: Vec<Change>,
}

static MODES: Mutex<Modes> = Mutex::new(Modes {
    last: 0,
    changes: Vec::new(),
});

/// Puts standard input's terminal in a mode. Answers what [`leave`] takes.
fn enter(mode: Mode, operation: &'static str) -> Result<Did<i64>, Halt> {
    let mut modes = locked(&MODES);
    let before = match machine::change(mode)? {
        Ok(before) => before,
        Err(error) => return Ok(Err(IoError::of(operation, STANDARD, &error))),
    };
    modes.last += 1;
    let token = modes.last;
    modes.changes.push(Change { token, before });
    Ok(Ok(token))
}

/// Ends the hold on a mode. One held since then stays, and ends in the mode
/// from before this one.
fn leave(token: i64) {
    let changes = &mut locked(&MODES).changes;
    let Some(at) = changes.iter().position(|c| c.token == token) else {
        return;
    };
    let Change { before, .. } = changes.remove(at);
    match changes.get_mut(at) {
        Some(newer) => newer.before = before,
        // One that is gone needs no mode.
        None => _ = machine::set(&before),
    }
}

/// Puts back the mode the program found, if it holds another.
pub fn restore() {
    if let Some(first) = locked(&MODES).changes.drain(..).next() {
        let _ = machine::set(&first.before);
    }
}

/// A mode that ends with what holds it.
pub struct Held(i64);

/// Has the terminal give each key as it is typed, Ctrl-C and Ctrl-Z too, and
/// show none, for the command to edit a line. Answers None when standard input
/// cannot be put in that mode.
pub fn raw_mode() -> Option<Held> {
    let mode = Mode::Raw {
        signals: false,
        // What is typed ahead may be for a program to read.
        lines: true,
        output: true,
    };
    enter(mode, "raw_mode").ok()?.ok().map(Held)
}

/// How many columns the terminal has that standard output or standard error is,
/// or 0 when neither is one.
pub fn columns() -> usize {
    let of = |stream| machine::size(stream).map_or(0, |(columns, _)| columns.into());
    [1, 2].into_iter().map(of).find(|&x| x > 0).unwrap_or(0)
}

/// What is known of this process's standard input before it is read.
struct Known {
    /// What was read and is there again ([`unread`]).
    back: Vec<u8>,
    /// Whether it has said that it is at its end.
    is_over: bool,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    back: Vec::new(),
    is_over: false,
});

struct KnownInput<'a, R> {
    from: R,
    known: &'a Mutex<Known>,
}

impl<R: Read> Read for KnownInput<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut known = locked(self.known);
        if !known.back.is_empty() {
            let count = known.back.len().min(into.len());
            into[..count].copy_from_slice(&known.back[..count]);
            known.back.drain(..count);
            return Ok(count);
        }
        if known.is_over {
            return Ok(0);
        }
        // The read may wait, and another asks whether there is something.
        drop(known);
        let count = self.from.read(into)?;
        if count == 0 && !into.is_empty() {
            locked(self.known).is_over = true;
        }
        Ok(count)
    }
}

/// This process's standard input, for a program or a command that may have the
/// terminal give each key. None of it is read ahead. Its end is for good, unless
/// [`reopen`] says that there is more.
pub fn standard_input() -> Box<dyn Read + Send> {
    Box::new(KnownInput {
        from: machine::input(),
        known: &KNOWN,
    })
}

/// Puts back what was read last of this process's standard input, for the next
/// read of it.
pub fn unread(octets: &[u8]) {
    locked(&KNOWN).back.splice(..0, octets.iter().copied());
}

/// Has a read of this process's standard input ask for more after its end. At a
/// terminal Ctrl-D, or Ctrl-Z on Windows, ends it for the program that runs and for
/// no other.
pub fn reopen() {
    locked(&KNOWN).is_over = false;
}

/// Stops this process as Ctrl-Z does, until its shell has it go on.
pub fn suspend() {
    machine::suspend();
}

impl Drop for Held {
    fn drop(&mut self) {
        leave(self.0);
    }
}

#[cfg(unix)]
mod machine {
    use std::io::{stdin, Error, Read};
    use std::time::Duration;

    use nomi_rt::Halt;
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    use rustix::process::{getpid, kill_process, Signal};
    use rustix::termios::{
        tcgetattr, tcgetwinsize, tcsetattr, ControlModes, InputModes, LocalModes, OptionalActions,
        OutputModes, SpecialCodeIndex, Termios,
    };

    use super::Mode;

    pub(super) type Settings = Termios;

    /// Puts the terminal in a mode, and answers the one it was in.
    pub(super) fn change(mode: Mode) -> Result<Result<Settings, Error>, Halt> {
        let changed = || -> Result<Settings, Error> {
            let before = tcgetattr(stdin())?;
            set(&of(mode, before.clone()))?;
            Ok(before)
        };
        Ok(changed())
    }

    pub(super) fn set(to: &Settings) -> Result<(), Error> {
        Ok(tcsetattr(stdin(), OptionalActions::Now, to)?)
    }

    fn of(mode: Mode, mut set: Settings) -> Settings {
        let local = &mut set.local_modes;
        let Mode::Raw {
            signals,
            lines,
            output,
        } = mode
        else {
            local.remove(LocalModes::ECHO);
            local.insert(LocalModes::ICANON | LocalModes::ISIG);
            set.input_modes.insert(InputModes::ICRNL);
            return set;
        };
        local.remove(
            LocalModes::ECHO | LocalModes::ECHONL | LocalModes::ICANON | LocalModes::IEXTEN,
        );
        if !signals {
            local.remove(LocalModes::ISIG);
        }
        if !output {
            set.output_modes.remove(OutputModes::OPOST);
        }
        set.input_modes.set(InputModes::ICRNL, lines);
        set.input_modes.remove(
            InputModes::IGNBRK
                | InputModes::BRKINT
                | InputModes::PARMRK
                | InputModes::ISTRIP
                | InputModes::INLCR
                | InputModes::IGNCR
                | InputModes::IXON,
        );
        set.control_modes
            .remove(ControlModes::CSIZE | ControlModes::PARENB);
        set.control_modes.insert(ControlModes::CS8);
        set.special_codes[SpecialCodeIndex::VMIN] = 1;
        set.special_codes[SpecialCodeIndex::VTIME] = 0;
        set
    }

    /// The columns and rows, or none when they cannot be read.
    pub(super) fn size(stream: i64) -> Result<(u16, u16), Halt> {
        let size = match stream {
            0 => tcgetwinsize(stdin()),
            1 => tcgetwinsize(std::io::stdout()),
            _ => tcgetwinsize(std::io::stderr()),
        };
        Ok(size.map_or((0, 0), |size| (size.ws_col, size.ws_row)))
    }

    /// A terminal does what sequences say.
    pub(super) fn takes_sequences(_: i64) -> bool {
        true
    }

    pub(super) fn suspend() {
        let _ = kill_process(getpid(), Signal::TSTP);
    }

    /// Standard input with nothing read ahead, which [`is_ready`] would not see.
    pub(super) struct Input;

    pub(super) fn input() -> Input {
        Input
    }

    impl Read for Input {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            Ok(rustix::io::read(stdin(), into)?)
        }
    }

    /// Whether a read of standard input would answer at once, or does within
    /// this time.
    pub(super) fn is_ready(within: Duration) -> bool {
        let input = stdin();
        let mut polled = [PollFd::new(&input, PollFlags::IN)];
        let within = Timespec::try_from(within).ok();
        // An error is the read's to tell. One that was interrupted asks again.
        match poll(&mut polled, within.as_ref()) {
            Ok(count) => count > 0,
            Err(error) => error != rustix::io::Errno::INTR,
        }
    }
}

#[cfg(target_family = "wasm")]
mod machine {
    use std::io::Error;
    use std::time::Duration;

    pub(super) use std::io::stdin as input;

    use nomi_rt::Halt;

    use super::Mode;

    pub(super) struct Settings;

    pub(super) fn change(_: Mode) -> Result<Result<Settings, Error>, Halt> {
        let what = "the mode of a terminal on this operating system";
        Err(Halt::unsupported(what))
    }

    pub(super) fn set(_: &Settings) -> Result<(), Error> {
        Ok(())
    }

    pub(super) fn size(_: i64) -> Result<(u16, u16), Halt> {
        let what = "the size of a terminal on this operating system";
        Err(Halt::unsupported(what))
    }

    pub(super) fn takes_sequences(_: i64) -> bool {
        true
    }

    pub(super) fn suspend() {}

    /// A read waits as long as it takes.
    pub(super) fn is_ready(_: Duration) -> bool {
        true
    }
}

/// Whether a read of this process's standard input would answer at once, or
/// does within this time.
pub fn input_is_ready(within: Duration) -> bool {
    let is_known = {
        let known = locked(&KNOWN);
        known.is_over || !known.back.is_empty()
    };
    is_known || machine::is_ready(within)
}

/// Whether what this process writes to `on` is colored: as its environment says,
/// and else when that is a terminal.
pub fn is_colored(on: Standard) -> bool {
    let stream = match on {
        Standard::Output => 1,
        Standard::Error => 2,
    };
    let shows = shows_color(stream, is_terminal(stream));
    color().ok().flatten().unwrap_or(shows)
}

/// Whether a stream shows color, which a terminal does when it takes sequences.
/// A console of Windows is told to, and is left so, as its shell expects.
fn shows_color(stream: i64, is_terminal: bool) -> bool {
    is_terminal && machine::takes_sequences(stream)
}

/// Whether the environment wants color, unless it does not say.
fn color() -> Result<Option<bool>, Halt> {
    let lower = |name| Ok::<_, Halt>(variable(name)?.unwrap_or_default().to_lowercase());
    Ok(match &lower("NOMI_COLOR")?[..] {
        "always" | "1" | "true" | "yes" | "force" => Some(true),
        "never" | "0" | "false" | "no" => Some(false),
        _ if variable("NO_COLOR")?.is_some() || lower("TERM")? == "dumb" => Some(false),
        _ if variable("CLICOLOR_FORCE")?.is_some() => Some(true),
        _ => None,
    })
}

/// Waits for standard input to have something, at most until `until`. The
/// wait takes the thread for a moment at a time, so that a byte is seen as it
/// comes and the program's other tasks go on.
fn wait(cx: &mut dyn Context, until: Option<Instant>) -> Option<Turn<()>> {
    const MOMENT: Duration = Duration::from_millis(2);
    let left = until.map(|until| until.saturating_duration_since(Instant::now()));
    if cx.input_is_ready(left.unwrap_or(MOMENT).min(MOMENT)) {
        return Some(Turn::Done(()));
    }
    let is_late = until.is_some_and(|until| until <= Instant::now());
    (!is_late).then_some(Turn::Wait(Wants::Time(0)))
}

/// `terminal/host.read_byte`: the next byte of standard input, -1 when none
/// came in time, or -2 at its end.
struct ReadByte {
    until: Option<Instant>,
}

impl Operation for ReadByte {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let byte: Did<i64> = match wait(cx, self.until) {
            Some(Turn::Wait(wants)) => return Ok(Turn::Wait(wants)),
            None => Ok(-1),
            Some(Turn::Done(())) => match cx.read_chunk(1)? {
                Got::Octets(octets) => Ok(octets.first().map_or(-2, |&b| b.into())),
                Got::End => Ok(-2),
                Got::Failed(error) => Err(IoError::Made(error)),
                Got::Ask | Got::Later => return Err(Halt::malformed("a byte yet to come")),
            },
        };
        settle(byte).map(Turn::Done)
    }
}

fn read_byte(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    // Input that a capture or a test gives has none.
    if cx.terminal(0).is_none() {
        return reply(Ok(-2i64));
    }
    let within: &Int = argument(a, 0)?;
    let within = u64::try_from(within.saturated()).ok();
    let until = within.and_then(|within| Instant::now().checked_add(Duration::from_nanos(within)));
    begin(cx, ReadByte { until })
}

/// `terminal/host.read_password`: a line that the terminal does not show.
struct ReadPassword {
    hidden: Option<Held>,
}

impl Operation for ReadPassword {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        // A terminal has something when it has a whole line.
        if let Some(Turn::Wait(wants)) = wait(cx, None) {
            return Ok(Turn::Wait(wants));
        }
        let line = cx.read_line();
        self.hidden = None;
        cx.write(Standard::Error, b"\n");
        let line = match line? {
            Got::Octets(line) => text(STANDARD, line).map(Some),
            Got::End => Ok(None),
            Got::Failed(error) => Err(IoError::Made(error)),
            Got::Ask | Got::Later => return Err(Halt::malformed("a line yet to come")),
        };
        settle(line).map(Turn::Done)
    }
}

fn read_password(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    if cx.terminal(0) != Some(true) {
        return reply(Err::<(), _>(no_terminal("read_password")));
    }
    let prompt: &str = argument(a, 0)?;
    cx.write(Standard::Error, prompt.as_bytes());
    match enter(Mode::Hidden, "read_password")? {
        Ok(token) => {
            let hidden = Some(Held(token));
            begin(cx, ReadPassword { hidden })
        }
        Err(error) => reply(Err::<(), _>(error)),
    }
}

fn enter_raw(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    if cx.terminal(0) != Some(true) {
        return reply(Err::<(), _>(no_terminal("raw_mode")));
    }
    let (signals, output) = (argument(a, 0)?, argument(a, 1)?);
    let mode = Mode::Raw {
        signals,
        lines: false,
        output,
    };
    reply(enter(mode, "raw_mode")?)
}

fn no_terminal(operation: &'static str) -> IoError {
    IoError::other(operation, STANDARD, "ENOTTY")
}

pub(crate) fn pure(name: &str) -> Option<Pure> {
    Some(match name {
        "terminal/host.leave_raw" => |a| {
            leave(argument::<&Int>(a, 0)?.saturated());
            Ok(Value::Unit)
        },
        _ => return None,
    })
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "io.stream_is_terminal?" => |cx, a| {
            let terminal = cx.terminal(argument(a, 0)?) == Some(true);
            Ok(Reply::Value(terminal.answer()))
        },
        "terminal/host.size" => |cx, a| {
            let stream = argument(a, 0)?;
            let (columns, rows) = match cx.terminal(stream) {
                Some(true) => machine::size(stream)?,
                _ => (0, 0),
            };
            let cells = |count: u16| Int::from(i64::from(count));
            Ok(Reply::Value((cells(columns), cells(rows)).answer()))
        },
        "terminal/host.supports_color?" => |cx, a| {
            let stream = argument(a, 0)?;
            let color = match cx.terminal(stream) {
                None => false,
                Some(terminal) => {
                    let shows = shows_color(stream, terminal);
                    color()?.unwrap_or(shows)
                }
            };
            Ok(Reply::Value(color.answer()))
        },
        "terminal/host.read_password" => read_password,
        "terminal/host.enter_raw" => enter_raw,
        "terminal/host.read_byte" => read_byte,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::{Known, KnownInput, Mutex};
    use crate::testing::{shown, Caller};
    use crate::value::Answer;

    /// What a terminal gives, one of these for each read.
    struct Given(Vec<&'static str>);

    impl Read for Given {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            self.0.remove(0).as_bytes().read(into)
        }
    }

    #[test]
    fn an_input_ends_for_good_until_it_is_open_again() {
        let known = Mutex::new(Known {
            back: b"back".to_vec(),
            is_over: false,
        });
        let mut input = KnownInput {
            from: Given(vec!["a", "", "b"]),
            known: &known,
        };
        let mut read = || {
            let mut into = [0; 3];
            let count = input.read(&mut into).unwrap();
            String::from_utf8(into[..count].to_vec()).unwrap()
        };
        assert_eq!([(); 5].map(|()| read()), ["bac", "k", "a", "", ""]);
        known.lock().unwrap().is_over = false;
        assert_eq!(read(), "b");
    }

    /// The tests' streams are no files of the process's, as a capture's are
    /// not. The modes themselves are the terminal's that runs the tests.
    #[test]
    fn a_stream_that_is_no_terminal_has_no_size_key_or_password() {
        let mut caller = Caller::default();
        let size = caller.call("terminal/host.size", &[1i64.answer()]);
        assert_eq!(shown(&size), "(0, 0)");
        let color = caller.call("terminal/host.supports_color?", &[1i64.answer()]);
        assert_eq!(shown(&color), "false");
        let byte = caller.must("terminal/host.read_byte", &[(-1i64).answer()]);
        assert_eq!(shown(&byte), "-2");
        let password = caller.call("terminal/host.read_password", &["word: ".answer()]);
        let raw = caller.call("terminal/host.enter_raw", &[false.answer(), true.answer()]);
        for failed in [password, raw] {
            let failed = shown(&failed);
            assert!(failed.contains("ENOTTY"), "{failed}");
        }
        assert_eq!(caller.printed, b"");
        // One that is not held is left as it is.
        caller.call("terminal/host.leave_raw", &[7i64.answer()]);
    }
}
