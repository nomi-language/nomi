//! The `nomi` command with no Go: `run`, `test`, `check`, `fmt` and `build`,
//! which do what `cmd/nomi` does for the same words (docs/tooling.md), with the same
//! output and the same status. The binary `nomi-rs` gives [`run`] its words
//! and exits with the status that comes back.
//!
//! Each command reads its own words, in the module of its name. `files` finds
//! the files that a path names, and `program` makes the image of one. A flag
//! or a command that is not here is refused by its name, and never ignored.
//!
//! What a command refuses is status 1, as the Go command has it. Where the
//! Rust compiler or the engine lacks something, the status is 3, and 2 when
//! the engine could not go on.

use nomi_text::quote::quote;
use nomi_vm::{write_standard, Standard};

mod build;
mod check;
mod files;
mod fmt;
mod program;
mod run;
mod test;

pub(crate) use files::{in_go, shown};

/// The status that a command ends the process with, or the error it ends
/// with, which is status 1.
type Ended = Result<u8, String>;

struct Command {
    name: &'static str,
    usage: &'static str,
    run: fn(&[String]) -> Ended,
}

const COMMANDS: &[Command] = &[
    Command {
        name: "run",
        usage: run::USAGE,
        run: run::run,
    },
    Command {
        name: "test",
        usage: test::USAGE,
        run: test::test,
    },
    Command {
        name: "check",
        usage: check::USAGE,
        run: check::check,
    },
    Command {
        name: "build",
        usage: build::USAGE,
        run: build::build,
    },
    Command {
        name: "fmt",
        usage: fmt::USAGE,
        run: fmt::fmt,
    },
];

/// The commands of `nomi` that are not here.
const ABSENT: &[&str] = &[
    "effects",
    "types",
    "new",
    "init",
    "add",
    "remove",
    "update",
    "fetch",
    "outdated",
    "cache",
    "build-vm",
    "lsp",
    "dap",
    "mcp",
    "tool",
    "editor",
    "upgrade",
    "phrases",
    "version",
    "--version",
];

const HELP: &str = "usage: nomi help [command]";
const SEE_HELP: &str = "run `nomi help` for usage";

/// The depth of an expression is the depth of the calls that read it.
const STACK: usize = 256 << 20;

/// Why nothing came of [`on_its_own_stack`].
pub(crate) enum Broken {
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
pub(crate) fn on_its_own_stack<T: Send>(work: impl FnOnce() -> T + Send) -> Result<T, Broken> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK);
        let thread = thread.spawn_scoped(scope, work).map_err(Broken::Thread)?;
        thread.join().map_err(|_| Broken::Panic)
    })
}

/// Runs the command that `args`, the words after the program's name, ask for,
/// over this process's streams, and answers the status to exit with.
pub fn run(args: Vec<String>) -> u8 {
    crate::compiler::register();
    let ended = match on_its_own_stack(|| command(&args)) {
        Ok(ended) => ended,
        Err(Broken::Panic) => return 2, // it has said why
        Err(Broken::Thread(why)) => Err(format!("nomi: {why}")),
    };
    ended.unwrap_or_else(|why| {
        say(Standard::Error, &why);
        1
    })
}

fn command(args: &[String]) -> Ended {
    let Some((name, args)) = args.split_first() else {
        return Err(refused("nomi", "the REPL"));
    };
    if let Some(command) = COMMANDS.iter().find(|x| x.name == name) {
        // The words after a program are its own.
        let own = match command.name {
            "run" => args.iter().take_while(|x| is_flag(x)).count(),
            _ => args.len(),
        };
        if args[..own].iter().any(|x| x == "--help" || x == "-h") {
            say(Standard::Output, command.usage);
            return Ok(0);
        }
        return (command.run)(args);
    }
    match &**name {
        "help" | "--help" | "-h" => help(args),
        name if ABSENT.contains(&name) => Err(refused("nomi", &format!("`nomi {name}`"))),
        name if !is_flag(name) && files::is_program(name) => run::program(name, args),
        name if is_flag(name) => Err(unknown_flag("nomi", name, SEE_HELP)),
        name => {
            let name = quote(name.as_bytes());
            Err(format!("nomi: unknown command {name}\n{SEE_HELP}"))
        }
    }
}

fn help(args: &[String]) -> Ended {
    let usage = match args {
        [] => {
            let all: Vec<&str> = COMMANDS.iter().map(|x| x.usage).collect();
            all.join("\n\n")
        }
        [name] => match COMMANDS.iter().find(|x| x.name == name) {
            Some(command) => command.usage.to_string(),
            None if name == "help" => HELP.to_string(),
            None if ABSENT.contains(&&**name) => {
                return Err(refused("nomi help", &format!("`nomi {name}`")))
            }
            None => {
                let name = quote(name.as_bytes());
                return Err(format!("nomi help: unknown command {name}\n{SEE_HELP}"));
            }
        },
        _ => return Err(HELP.to_string()),
    };
    say(Standard::Output, &usage);
    Ok(0)
}

/// Writes `text` and a line break.
fn say(on: Standard, text: &str) {
    write_standard(on, format!("{text}\n").as_bytes());
}

/// Whether a word is spelled as a flag.
fn is_flag(word: &str) -> bool {
    word.len() > 1 && word.starts_with('-')
}

fn unknown_flag(cmd: &str, word: &str, usage: &str) -> String {
    let word = quote(word.as_bytes());
    format!("{cmd}: unknown flag {word}\n{usage}")
}

/// The refusal of what the Go command does and this one does not.
fn refused(cmd: &str, what: &str) -> String {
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
