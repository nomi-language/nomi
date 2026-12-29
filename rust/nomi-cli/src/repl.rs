//! `nomi` with no arguments: the REPL (`runReplVM` in cmd/nomi/repl_vm.go).
//!
//! The session itself is `nomi_compile::repl`. A script on a pipe is read with
//! no prompt. At a terminal [`editor`] reads the lines, with a prompt and the
//! [`history`] of earlier sessions. Ctrl-C at a prompt ends the REPL, as Ctrl-D
//! on an empty line does. While an input runs, the terminal is as it was found, and
//! the input's program has an empty standard input.

use std::io::{empty, stdin, IsTerminal};
use std::path::Path;

use nomi_compile::command::{say, Ended};
use nomi_compile::repl::{lines, run, Session, BANNER};
use nomi_host::{columns, raw_mode, suspend, Held};
use nomi_vm::{write_standard, Standard};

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
    let mut session = Session::new(here, Box::new(empty()), Box::new(write_standard))?;
    if !stdin().is_terminal() {
        run(&mut session, lines(stdin().lock()));
        return Ok(0);
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    let history = History::open(Path::new(&home).join(".nomi_history"));
    let mut editor = Editor::new(history);
    run(&mut session, |goes_on| {
        let prompt = if goes_on { ".. " } else { ">> " };
        let mut terminal = Standing { raw: raw_mode() };
        if terminal.raw.is_none() {
            // The terminal's own editing is all there is.
            write_standard(Standard::Output, prompt.as_bytes());
            return lines(stdin().lock())(goes_on);
        }
        match editor.read(prompt, &mut stdin().lock(), &mut terminal) {
            Line::Entered(line) => Some(line),
            Line::End | Line::Interrupted => None,
        }
    });
    say(Standard::Output, "");
    Ok(0)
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
