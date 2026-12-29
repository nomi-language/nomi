//! `nomi` with no arguments: the REPL (`runReplVM` in cmd/nomi/repl_vm.go).
//!
//! The session itself is `nomi_compile::repl`. A script on a pipe is read with
//! no prompt. At a terminal a line is edited as the terminal does it, and there
//! is no history.

use std::io::{stdin, BufReader, IsTerminal};

use nomi_compile::command::{say, Ended};
use nomi_compile::repl::{lines, run, Session, BANNER};
use nomi_vm::{write_standard, Standard};

use crate::version::version;

pub const USAGE: &str = "usage: nomi";

/// As much of a script as is read ahead of the program's own reads of the
/// same input.
const AHEAD: usize = 4096;

pub fn repl(args: &[String]) -> Ended {
    if let Some(word) = args.first() {
        return Err(crate::unexpected("repl", word, USAGE));
    }
    version(&[])?;
    say(Standard::Output, BANNER);
    let here = std::env::current_dir().map_err(|e| format!("nomi: {e}"))?;
    let mut session = Session::new(here, Box::new(stdin()), Box::new(write_standard))?;
    if !stdin().is_terminal() {
        run(
            &mut session,
            lines(BufReader::with_capacity(AHEAD, stdin())),
        );
        return Ok(0);
    }
    run(&mut session, |goes_on| {
        let prompt: &[u8] = if goes_on { b".. " } else { b">> " };
        write_standard(Standard::Output, prompt);
        // A program that reads takes the lines after its input, so nothing here
        // reads ahead.
        lines(stdin().lock())(goes_on)
    });
    say(Standard::Output, "exit\n");
    Ok(0)
}
