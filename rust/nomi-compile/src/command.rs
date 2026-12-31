//! The commands of `nomi` that load a program or format one: `run`, `test`,
//! `check`, `build`, `build-vm`, `effects` and `fmt`. Each does what `cmd/nomi` does for the same
//! words (docs/tooling.md), with the same output and the same status. The
//! binary `nomi-rs` (`nomi-cli`) has the table of every command.
//!
//! Each command reads its own words, in the module of its name. `files` finds
//! the files that a path names, and `program` makes the image of one. A flag
//! that is not here is refused by its name, and never ignored. `watch` runs a
//! program or tests again on every change. `kept` is how `check` and `test` know
//! a program that they found nothing wrong with before.

use nomi_text::quote::quote;
use nomi_vm::{write_standard, Standard};

mod ahead;
pub mod build;
pub mod build_vm;
pub mod check;
pub mod effects;
mod engine;
pub mod files;
pub mod fmt;
mod kept;
pub mod passes;
pub mod program;
pub use program::programs_checked;
pub(crate) use program::{missing, Needs};
pub mod run;
pub mod test;
mod wasi;
pub mod watch;
mod web;

pub use engine::on_path;
pub use files::is_program;
pub(crate) use files::shown;

const ALL_CALLS: &str = "--all-calls";

/// The status that a command ends the process with, or the error it ends
/// with, which is status 1.
pub type Ended = Result<u8, String>;

/// The depth of an expression is the depth of the calls that read it.
const STACK: usize = 256 << 20;

/// Why nothing came of [`on_its_own_stack`].
pub enum Broken {
    Panic,
    Thread(std::io::Error),
}

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Broken::Panic => f.write_str("the compiler broke down"),
            Broken::Thread(why) => why.fmt(f),
        }
    }
}

/// Does what reads expressions of any depth, on a thread with room for it.
pub fn on_its_own_stack<T: Send>(work: impl FnOnce() -> T + Send) -> Result<T, Broken> {
    if cfg!(target_family = "wasm") {
        // There are no threads, and the size of the one stack is in its build.
        return Ok(work());
    }
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK);
        let thread = thread.spawn_scoped(scope, work).map_err(Broken::Thread)?;
        thread.join().map_err(|_| Broken::Panic)
    })
}

/// Writes `text` and a line break.
pub fn say(on: Standard, text: &str) {
    write_standard(on, format!("{text}\n").as_bytes());
}

/// Whether a word is spelled as a flag.
pub fn is_flag(word: &str) -> bool {
    word.len() > 1 && word.starts_with('-')
}

/// The refusal of a flag that `cmd` does not take.
pub fn unknown_flag(cmd: &str, word: &str, usage: &str) -> String {
    let word = quote(word.as_bytes());
    format!("{cmd}: unknown flag {word}\n{usage}")
}

/// Has every call that the lists refuse printed, and not the first of each
/// effect, when `word` is the flag for that. Answers whether it is.
fn takes_all_calls(word: &str) -> bool {
    let is_it = word == ALL_CALLS;
    if is_it {
        std::env::set_var(nomi_effects::ALL_CALLS, "1");
    }
    is_it
}

/// The refusal of what the Go command does and this one does not.
pub fn refused(cmd: &str, what: &str) -> String {
    format!("{cmd}: nomi-rs does not support {what}")
}

/// The words of a command, from the first.
struct Words<'a>(std::slice::Iter<'a, String>);

impl<'a> Words<'a> {
    fn of(args: &'a [String]) -> Words<'a> {
        Words(args.iter())
    }

    /// The value of the flag `name`, when `word` is that flag: what follows
    /// its `=`, or the next word. The inner `None` is for a flag that nothing
    /// follows.
    fn value(&mut self, word: &'a str, name: &str) -> Option<Option<&'a str>> {
        let rest = word.strip_prefix(name)?;
        match rest.strip_prefix('=') {
            Some(value) => Some(Some(value)),
            None if rest.is_empty() => Some(self.next()),
            None => None,
        }
    }
}

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        self.0.next().map(|x| &**x)
    }
}
