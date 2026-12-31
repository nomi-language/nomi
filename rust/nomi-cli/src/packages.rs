//! The package commands of this process, and the fetch before a program is
//! loaded: `nomi_project::packages` over the client of `nomi-host` and the
//! parser.
//!
//! `nomi add` and `nomi update` then say which effects the code of a dependency
//! has, for which `nomi_compile::command::effects` checks the project's
//! programs.

use std::io::IsTerminal;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use nomi_compile::command::effects::{self, Reach};
use nomi_compile::command::{say, Ended};
use nomi_compile::load::fetch_with;
use nomi_compile::release::{self, ANSWERS};
use nomi_compile::std::locale_data;
use nomi_project::packages::{command, fetch_locked, Answer, Host, Import, Session};
use nomi_project::Settings;
use nomi_syntax::parser::imported;
use nomi_vm::{write_standard, Standard};

pub use command::{ADD, FETCH, OUTDATED, REMOVE, UPDATE};

/// What this process does for a fetch.
#[derive(Default)]
struct Machine {
    /// Whether it says what is fetched.
    logs: bool,
    /// What the project reached before an update, when it checked.
    before: Mutex<Option<Reach>>,
}

impl Host for Machine {
    fn get(&self, url: &str) -> Result<Answer, String> {
        let page = nomi_host::get(url, ANSWERS)?;
        Ok(Answer {
            code: page.code,
            status: page.status,
            body: page.body,
        })
    }

    fn log(&self, line: &str) {
        if self.logs {
            say(Standard::Error, line);
        }
    }

    fn updating(&self, root: &Path) {
        let mut before = self.before.lock().unwrap_or_else(PoisonError::into_inner);
        *before = effects::reach(root).ok();
    }

    fn imports(&self, text: &str) -> Vec<Import> {
        let all = imported(text).into_iter();
        all.map(|(line, name)| Import { line, name }).collect()
    }
}

/// Runs the command `name` with `args`, the words after it.
pub fn run(name: &str, args: &[String]) -> Ended {
    // The project is loaded too, to say what a dependency can do.
    fetch_before_a_load(name == "add" && args.iter().any(|x| x == "--offline"));
    let host = Machine {
        logs: true,
        ..Machine::default()
    };
    let session = Session::of_command(Settings::of_command(locale_data), &host);
    let done = command::run(name, args, &session);
    let done = done.unwrap_or_else(|| Err(format!("nomi {name}: no such command")))?;
    write_standard(Standard::Output, done.text.as_bytes());
    let before = host.before.lock().unwrap_or_else(PoisonError::into_inner);
    let text = match &done.entries[..] {
        [added] if name == "add" => effects::added(&done.root, added),
        entries => effects::updated(&done.root, entries, before.as_ref()),
    };
    write_standard(Standard::Output, text.as_bytes());
    Ok(0)
}

/// Has the packages of each project fetched before it is loaded, or refused
/// when nothing may be fetched, which a build's engine is then not either. The output of a program that is kept has no
/// line of a fetch in it: only a terminal is told of one.
pub fn fetch_before_a_load(is_offline: bool) {
    if is_offline {
        release::forbid();
    }
    let host = Machine {
        logs: std::io::stderr().is_terminal(),
        ..Machine::default()
    };
    fetch_with(Box::new(move |root| {
        let mut session = Session::of_command(Settings::of_command(locale_data), &host);
        session.is_offline = is_offline;
        fetch_locked(root, &session).map(|_| ())
    }));
}
