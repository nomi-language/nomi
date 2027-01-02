//! A console of Windows as a terminal.
//!
//! In raw mode it is asked to give an arrow or a function key as the sequence
//! that a terminal of Unix sends, and to do what the sequences say that a
//! program writes, so std reads and writes one language on every system. A key
//! comes from a console as an event, and so do the mouse and a window that
//! changes its size. A read of the octets that waits for one of those to be a
//! key could not be given up. So while a console gives keys, [`Input`] takes the
//! events and keeps what was typed (`windows_rules`).

use std::io::{stderr, stdin, stdout, Error, Read};
use std::sync::Mutex;
use std::time::Duration;

use crossterm_winapi::{Console, Handle, InputRecord};
use nomi_rt::Halt;
use winapi_util::console::{mode, screen_buffer_info, set_mode};

use super::windows_rules::{self as rules, gives_keys, Key, Typed};
use super::Mode;
use crate::streams::locked;

static TYPED: Mutex<Typed> = Mutex::new(Typed::NOTHING);

/// The mode of standard input, and that of standard output where it is changed
/// too.
pub(super) struct Settings {
    input: u32,
    output: Option<u32>,
}

/// Puts the console in a mode, and answers the one it was in.
pub(super) fn change(to: Mode) -> Result<Result<Settings, Error>, Halt> {
    let changed = || -> Result<Settings, Error> {
        let before = Settings {
            input: mode(stdin())?,
            output: match to {
                Mode::Raw { .. } => mode(stdout()).ok(),
                Mode::Hidden => None,
            },
        };
        let wanted = Settings {
            input: rules::input(to, before.input),
            output: before.output.map(rules::output),
        };
        set(&wanted).inspect_err(|_| _ = set(&before))?;
        Ok(before)
    };
    Ok(changed())
}

pub(super) fn set(to: &Settings) -> Result<(), Error> {
    let output = to.output.map_or(Ok(()), |to| set_mode(stdout(), to));
    set_mode(stdin(), to.input).and(output)
}

/// The columns and rows of the window, or none when they cannot be read. They
/// are of a console's output, so standard input has none.
pub(super) fn size(stream: i64) -> Result<(u16, u16), Halt> {
    let screen = match stream {
        1 => screen_buffer_info(stdout()),
        2 => screen_buffer_info(stderr()),
        _ => return Ok((0, 0)),
    };
    let cells =
        |first: i16, last: i16| u16::try_from(i32::from(last) - i32::from(first) + 1).unwrap_or(0);
    Ok(screen.map_or((0, 0), |screen| {
        let window = screen.window_rect();
        (
            cells(window.left, window.right),
            cells(window.top, window.bottom),
        )
    }))
}

/// Has the console do what sequences say. Answers whether it does.
pub(super) fn takes_sequences(stream: i64) -> bool {
    let on = |before: Result<u32, Error>, set: fn(u32) -> Result<(), Error>| {
        before.is_ok_and(|before| {
            let wanted = rules::output(before);
            before == wanted || set(wanted).is_ok()
        })
    };
    match stream {
        1 => on(mode(stdout()), |to| set_mode(stdout(), to)),
        2 => on(mode(stderr()), |to| set_mode(stderr(), to)),
        // Nothing is written to standard input.
        _ => false,
    }
}

/// A console does not stop a program so that it can go on.
pub(super) fn suspend() {}

/// Whether standard input is a console that gives keys.
fn is_by_key() -> bool {
    mode(stdin()).is_ok_and(gives_keys)
}

/// Takes events until something was typed, or those that are there.
fn gather(typed: &mut Typed, waits: bool) -> Result<(), Error> {
    let console = Console::from(Handle::input_handle()?);
    while typed.is_empty() && (waits || console.number_of_console_input_events()? > 0) {
        if let InputRecord::KeyEvent(key) = console.read_single_input_event()? {
            typed.add(&Key {
                is_down: key.key_down,
                code: key.virtual_key_code,
                unit: key.u_char,
                count: key.repeat_count,
            });
        }
    }
    Ok(())
}

/// Whether a read of standard input would answer at once, or does within this
/// time. One of a whole line, a file or a pipe waits as long as it takes: what is
/// typed of a line is shown only once a read has begun, and no call here looks at
/// an event without taking it from that read.
pub(super) fn is_ready(within: Duration) -> bool {
    let is_typed = || {
        let mut typed = locked(&TYPED);
        // An error is the read's to tell.
        gather(&mut typed, false).is_err() || !typed.is_empty()
    };
    !is_by_key() || is_typed() || {
        std::thread::sleep(within);
        is_typed()
    }
}

pub(super) struct Input;

/// This process's standard input.
pub(super) fn input() -> Input {
    Input
}

impl Read for Input {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut typed = locked(&TYPED);
        if typed.is_empty() {
            if !is_by_key() {
                drop(typed);
                return stdin().read(into);
            }
            gather(&mut typed, true)?;
        }
        Ok(typed.take(into))
    }
}
