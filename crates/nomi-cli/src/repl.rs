//! `nomi` with no arguments: the REPL.
//!
//! The session itself is `nomi_compile::repl`. A script on a pipe is read with
//! no prompt. At a terminal [`editor`] reads the lines, with a prompt and the
//! [`history`] of earlier sessions. Ctrl-C at a prompt ends the REPL, as Ctrl-D
//! on an empty line does. While an input runs, the terminal is as it was found, and
//! the input's program reads what is typed there. In a script, which is the
//! standard input itself, a program's is empty.

use std::io::{empty, stdin, ErrorKind, IsTerminal, Read};
use std::time::Duration;

use nomi_compile::command::{say, Ended};
use nomi_compile::repl::{lines, run, Session, BANNER};
use nomi_host::{columns, input_is_ready, raw_mode, reopen, standard_input, suspend, unread, Held};
use nomi_vm::{write_standard, Standard};

use crate::system::home;
use crate::version::version;
use editor::{Editor, Line, Terminal};
use history::History;

mod editor;
mod history;
mod keys;
mod screen;

pub const USAGE: &str = "usage: nomi";

pub fn repl(args: &[String]) -> Ended {
    if let Some(word) = args.first() {
        return Err(crate::unexpected("repl", word, USAGE));
    }
    version(&[])?;
    say(Standard::Output, BANNER);
    let here = std::env::current_dir().map_err(|e| format!("nomi: {e}"))?;
    let is_typed = stdin().is_terminal();
    let input: Box<dyn Read + Send> = match is_typed {
        true => Box::new(Typed(standard_input())),
        false => Box::new(empty()),
    };
    let mut session = Session::new(here, input, Box::new(write_standard))?;
    if !is_typed {
        run(&mut session, lines(stdin().lock()));
        return Ok(0);
    }
    let home = home().unwrap_or_default();
    let history = History::open(home.join(".nomi_history"));
    let mut editor = Editor::new(history);
    run(&mut session, |goes_on| {
        let prompt = if goes_on { ".. " } else { ">> " };
        // An end that was typed was for the program that ran.
        reopen();
        let mut terminal = Standing { raw: raw_mode() };
        if terminal.raw.is_none() {
            // The terminal's own editing is all there is.
            write_standard(Standard::Output, prompt.as_bytes());
            return lines(stdin().lock())(goes_on);
        }
        match editor.read(prompt, &mut standard_input(), &mut terminal) {
            Line::Entered(line) => Some(line),
            Line::End | Line::Interrupted => None,
        }
    });
    say(Standard::Output, "");
    Ok(0)
}

/// What is typed for an input's program. A read never waits for it, since one
/// that its program gave up would take what is typed at the next prompt, but at a
/// console of Windows, where it goes on until Enter ([`input_is_ready`]). It has
/// a line at most, as what comes after may be for that prompt.
struct Typed(Box<dyn Read + Send>);

impl Read for Typed {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if !input_is_ready(Duration::ZERO) {
            return Err(ErrorKind::WouldBlock.into());
        }
        let count = self.0.read(into)?;
        let end = into[..count].iter().position(|&octet| octet == b'\n');
        let line = end.map_or(count, |end| end + 1);
        unread(&into[line..count]);
        Ok(line)
    }
}

/// The terminal of this process, which is in raw mode while a line is read.
struct Standing {
    raw: Option<Held>,
}

impl Terminal for Standing {
    fn write(&mut self, octets: &[u8]) {
        write_standard(Standard::Output, octets);
    }

    fn columns(&self) -> usize {
        columns()
    }

    fn suspend(&mut self) {
        self.raw = None;
        suspend();
        self.raw = raw_mode();
    }
}
