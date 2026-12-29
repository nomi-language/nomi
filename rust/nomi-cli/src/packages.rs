//! The package commands of this process, and the fetch before a program is
//! loaded: `nomi_project::packages` over the client of `nomi-host` and the
//! parser.
//!
//! `nomi add` and `nomi update` also say in Go which effects the code of a
//! dependency has (`cmd/nomi/dependency_reach.go`). That is not here.

use std::io::IsTerminal;
use std::time::Duration;

use nomi_compile::command::{say, Ended};
use nomi_compile::load::fetch_with;
use nomi_compile::std::locale_data;
use nomi_project::packages::{command, fetch_locked, Answer, Host, Import, Session};
use nomi_project::Settings;
use nomi_syntax::parser::imported;
use nomi_vm::{write_standard, Standard};

pub use command::{ADD, FETCH, OUTDATED, REMOVE, UPDATE};

/// How long a server may take over a whole archive.
const ANSWERS: Duration = Duration::from_secs(10 * 60);

/// What this process does for a fetch.
struct Machine {
    /// Whether it says what is fetched.
    logs: bool,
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

    fn imports(&self, text: &str) -> Vec<Import> {
        let all = imported(text).into_iter();
        all.map(|(line, name)| Import { line, name }).collect()
    }
}

/// Runs the command `name` with `args`, the words after it.
pub fn run(name: &str, args: &[String]) -> Ended {
    let host = Machine { logs: true };
    let session = Session::of_command(Settings::of_command(locale_data), &host);
    let done = command::run(name, args, &session);
    let done = done.unwrap_or_else(|| Err(format!("nomi {name}: no such command")))?;
    write_standard(Standard::Output, done.text.as_bytes());
    Ok(0)
}

/// Has the packages of each project fetched before it is loaded, or refused
/// when nothing may be fetched. The output of a program that is kept has no
/// line of a fetch in it: only a terminal is told of one.
pub fn fetch_before_a_load(is_offline: bool) {
    let host = Machine {
        logs: std::io::stderr().is_terminal(),
    };
    fetch_with(Box::new(move |root| {
        let mut session = Session::of_command(Settings::of_command(locale_data), &host);
        session.is_offline = is_offline;
        fetch_locked(root, &session).map(|_| ())
    }));
}
