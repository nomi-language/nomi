//! The `nomi` command with no Go: what `cmd/nomi` does for the same words
//! (docs/tooling.md), with the same output and the same status. It is for
//! checking the Rust code against the Go code, and is not a user's command.
//!
//! [`COMMANDS`] is the one table of what it does. What loads a program is in
//! `nomi_compile::command`, the servers are `nomi-lsp` and `nomi-dap`, and
//! `packages` runs those of `nomi_project::packages`, and fetches what a
//! program needs before it is loaded. A command that is not here is refused by
//! its name.
//!
//! What a command refuses is status 1, as the Go command has it. Where the
//! Rust compiler or the engine lacks something, the status is 3, and 2 when
//! the engine could not go on.

use std::process::ExitCode;

mod packages;

use nomi_compile::command::{
    build, check, effects, fmt, is_flag, is_program, on_its_own_stack, refused, run, say, test,
    unknown_flag, Broken, Ended,
};
use nomi_text::quote::quote;
use nomi_vm::Standard;

struct Command {
    name: &'static str,
    usage: &'static str,
    takes: Takes,
    run: fn(&[String]) -> Ended,
}

/// What `nomi` itself does with a command's words before the command has them.
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    /// Nothing.
    Words,
    /// The packages of the program that the command loads are fetched first,
    /// and not with `--offline`, which is taken from the words.
    Program,
    /// Is `Program`, and the words after the first that is no flag are the
    /// program's own.
    ProgramAndItsWords,
}

const COMMANDS: &[Command] = &[
    Command {
        name: "run",
        usage: run::USAGE,
        takes: Takes::ProgramAndItsWords,
        run: run::run,
    },
    Command {
        name: "test",
        usage: test::USAGE,
        takes: Takes::Program,
        run: test::test,
    },
    Command {
        name: "check",
        usage: check::USAGE,
        takes: Takes::Program,
        run: check::check,
    },
    Command {
        name: "build",
        usage: build::USAGE,
        takes: Takes::Program,
        run: build::build,
    },
    Command {
        name: "effects",
        usage: effects::USAGE,
        takes: Takes::Program,
        run: effects::effects,
    },
    Command {
        name: "fmt",
        usage: fmt::USAGE,
        takes: Takes::Words,
        run: fmt::fmt,
    },
    Command {
        name: "add",
        usage: packages::ADD,
        takes: Takes::Words,
        run: |args| packages::run("add", args),
    },
    Command {
        name: "remove",
        usage: packages::REMOVE,
        takes: Takes::Words,
        run: |args| packages::run("remove", args),
    },
    Command {
        name: "update",
        usage: packages::UPDATE,
        takes: Takes::Words,
        run: |args| packages::run("update", args),
    },
    Command {
        name: "fetch",
        usage: packages::FETCH,
        takes: Takes::Words,
        run: |args| packages::run("fetch", args),
    },
    Command {
        name: "outdated",
        usage: packages::OUTDATED,
        takes: Takes::Words,
        run: |args| packages::run("outdated", args),
    },
    Command {
        name: "lsp",
        usage: LSP,
        takes: Takes::Words,
        run: lsp,
    },
    Command {
        name: "dap",
        usage: DAP,
        takes: Takes::Words,
        run: dap,
    },
    Command {
        name: nomi_dap::TERMINAL,
        usage: TERMINAL,
        takes: Takes::Words,
        run: terminal,
    },
];

const LSP: &str = "usage: nomi lsp [--stdio]";
const DAP: &str = "usage: nomi dap";
const TERMINAL: &str = "usage: nomi dap-terminal <socket>";

/// The commands of `nomi` that are not here.
const ABSENT: &[&str] = &[
    "types",
    "new",
    "init",
    "cache",
    "build-vm",
    "mcp",
    "tool",
    "editor",
    "upgrade",
    "phrases",
    "version",
    "--version",
];

const OFFLINE: &str = "--offline";
const HELP: &str = "usage: nomi help [command]";
const SEE_HELP: &str = "run `nomi help` for usage";

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1);
    let args: Vec<String> = args.map(|x| x.to_string_lossy().into_owned()).collect();
    nomi_compile::compiler::register();
    let ended = match on_its_own_stack(|| command(&args)) {
        Ok(ended) => ended,
        Err(Broken::Panic) => return 2.into(), // it has said why
        Err(Broken::Thread(why)) => Err(format!("nomi: {why}")),
    };
    let status = ended.unwrap_or_else(|why| {
        say(Standard::Error, &why);
        1
    });
    status.into()
}

/// Does what `args`, the words after the program's name, ask for, and answers
/// the status to exit with.
fn command(args: &[String]) -> Ended {
    let Some((name, args)) = args.split_first() else {
        return Err(refused("nomi", "the REPL"));
    };
    if let Some(command) = COMMANDS.iter().find(|x| x.name == name) {
        let own = match command.takes {
            Takes::ProgramAndItsWords => args.iter().take_while(|x| is_flag(x)).count(),
            _ => args.len(),
        };
        let (own, rest) = args.split_at(own);
        if own.iter().any(|x| x == "--help" || x == "-h") {
            say(Standard::Output, command.usage);
            return Ok(0);
        }
        if command.takes == Takes::Words {
            return (command.run)(args);
        }
        let kept: Vec<String> = own.iter().filter(|x| *x != OFFLINE).cloned().collect();
        packages::fetch_before_a_load(kept.len() < own.len());
        return (command.run)(&[&kept, rest].concat());
    }
    match &**name {
        "help" | "--help" | "-h" => help(args),
        name if ABSENT.contains(&name) => Err(refused("nomi", &format!("`nomi {name}`"))),
        name if !is_flag(name) && is_program(name) => {
            packages::fetch_before_a_load(false);
            run::program(name, args)
        }
        name if is_flag(name) => Err(unknown_flag("nomi", name, SEE_HELP)),
        name => {
            let name = quote(name.as_bytes());
            Err(format!("nomi: unknown command {name}\n{SEE_HELP}"))
        }
    }
}

fn lsp(args: &[String]) -> Ended {
    // It is the one transport there is, and VS Code's client names it.
    if let Some(word) = args.iter().find(|x| *x != "--stdio") {
        return Err(unexpected("lsp", word, LSP));
    }
    nomi_lsp::serve().map_err(|why| format!("nomi lsp: {why}"))
}

fn dap(args: &[String]) -> Ended {
    if let Some(word) = args.first() {
        return Err(unexpected("dap", word, DAP));
    }
    let served = nomi_dap::serve();
    served.map_err(|why| format!("nomi dap: {why}")).map(|()| 0)
}

/// What a debugger has the client's terminal run ([`nomi_dap::carry`]).
fn terminal(args: &[String]) -> Ended {
    let [socket] = args else {
        return Err(TERMINAL.into());
    };
    let carried = nomi_dap::carry(socket);
    let failed = |why| format!("nomi {}: {why}", nomi_dap::TERMINAL);
    carried.map_err(failed).map(|()| 0)
}

fn unexpected(name: &str, word: &str, usage: &str) -> String {
    let word = quote(word.as_bytes());
    format!("nomi {name}: unexpected argument {word}\n{usage}")
}

fn help(args: &[String]) -> Ended {
    let usage = match args {
        [] => {
            // What a debugger has a terminal run is no command of a user's.
            let all = COMMANDS.iter().filter(|x| x.name != nomi_dap::TERMINAL);
            all.map(|x| x.usage).collect::<Vec<_>>().join("\n\n")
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
