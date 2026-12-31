//! The `nomi` command (docs/tooling.md).
//!
//! [`COMMANDS`] is the one table of what it does: each command's name, its
//! usage, what `nomi` itself takes from its words and what runs it. What loads
//! a program is in `nomi_compile::command`, the servers are `nomi-lsp`,
//! `nomi-dap` and `nomi-mcp`, and `packages` runs those of
//! `nomi_project::packages`, and fetches what a program needs before it is
//! loaded. The others are each in the module of their name, but for `new` and
//! `init`, which are in `start`. A command that is not here is refused by its
//! name.
//!
//! # Words
//!
//! `--help` among a command's own words prints its usage and does nothing else.
//! After the path of a program every word is the program's, so `run` and `tool`
//! read flags only before it. With no path, `run` and `build` take the package
//! that the working directory is in, and `check` and `test` that directory.
//!
//! A workspace's root is no package. There `check`, `test`, `fmt` and `effects`
//! act on every member, and a command that is about one package is refused with
//! the members' names.
//!
//! # What a command loads
//!
//! The packages that a project needs are fetched before a command loads it, and
//! only then, so nothing that is loaded waits for the network. `--offline`
//! refuses what would have to be fetched.
//!
//! # Status
//!
//! What a command refuses is status 1. Where the compiler or the engine lacks
//! something, the status is 3, and 2 when the engine could not go on.

use std::process::ExitCode;

mod cache;
mod editor;
mod packages;
mod phrases;
mod repl;
mod start;
mod tool;
mod types;
mod version;

use nomi_compile::command::{
    build, build_vm, check, effects, fmt, is_flag, is_program, on_its_own_stack, refused, run, say,
    test, unknown_flag, Broken, Ended,
};
use nomi_text::quote::quote;
use nomi_vm::{write_standard, Standard};

struct Command {
    name: &'static str,
    /// Other spellings of it.
    aliases: &'static [&'static str],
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
    /// Is `ProgramAndItsWords`, for a command that has no `--offline`.
    ToolAndItsWords,
}

const COMMANDS: &[Command] = &[
    Command {
        name: "run",
        aliases: &[],
        usage: run::USAGE,
        takes: Takes::ProgramAndItsWords,
        run: run::run,
    },
    Command {
        name: "test",
        aliases: &[],
        usage: test::USAGE,
        takes: Takes::Program,
        run: test::test,
    },
    Command {
        name: "check",
        aliases: &[],
        usage: check::USAGE,
        takes: Takes::Program,
        run: check::check,
    },
    Command {
        name: "build",
        aliases: &[],
        usage: build::USAGE,
        takes: Takes::Program,
        run: build::build,
    },
    Command {
        name: "build-vm",
        aliases: &[],
        usage: build_vm::USAGE,
        takes: Takes::Words,
        run: build_vm::build_vm,
    },
    Command {
        name: "effects",
        aliases: &[],
        usage: effects::USAGE,
        takes: Takes::Program,
        run: effects::effects,
    },
    Command {
        name: "types",
        aliases: &[],
        usage: types::USAGE,
        takes: Takes::Program,
        run: types::types,
    },
    Command {
        name: "fmt",
        aliases: &[],
        usage: fmt::USAGE,
        takes: Takes::Words,
        run: fmt::fmt,
    },
    Command {
        name: "new",
        aliases: &[],
        usage: start::NEW,
        takes: Takes::Words,
        run: start::new,
    },
    Command {
        name: "init",
        aliases: &[],
        usage: start::INIT,
        takes: Takes::Words,
        run: start::init,
    },
    Command {
        name: "add",
        aliases: &[],
        usage: packages::ADD,
        takes: Takes::Words,
        run: |args| packages::run("add", args),
    },
    Command {
        name: "remove",
        aliases: &[],
        usage: packages::REMOVE,
        takes: Takes::Words,
        run: |args| packages::run("remove", args),
    },
    Command {
        name: "update",
        aliases: &[],
        usage: packages::UPDATE,
        takes: Takes::Words,
        run: |args| packages::run("update", args),
    },
    Command {
        name: "fetch",
        aliases: &[],
        usage: packages::FETCH,
        takes: Takes::Words,
        run: |args| packages::run("fetch", args),
    },
    Command {
        name: "outdated",
        aliases: &[],
        usage: packages::OUTDATED,
        takes: Takes::Words,
        run: |args| packages::run("outdated", args),
    },
    Command {
        name: "cache",
        aliases: &[],
        usage: cache::USAGE,
        takes: Takes::Words,
        run: cache::cache,
    },
    Command {
        name: "tool",
        aliases: &[],
        usage: tool::USAGE,
        takes: Takes::ToolAndItsWords,
        run: tool::tool,
    },
    Command {
        name: "phrases",
        aliases: &[],
        usage: phrases::USAGE,
        takes: Takes::Words,
        run: phrases::phrases,
    },
    Command {
        name: "lsp",
        aliases: &[],
        usage: LSP,
        takes: Takes::Words,
        run: lsp,
    },
    Command {
        name: "dap",
        aliases: &[],
        usage: DAP,
        takes: Takes::Words,
        run: dap,
    },
    Command {
        name: "editor",
        aliases: &[],
        usage: editor::USAGE,
        takes: Takes::Words,
        run: editor::editor,
    },
    Command {
        name: "mcp",
        aliases: &[],
        usage: MCP,
        takes: Takes::Words,
        run: mcp,
    },
    Command {
        name: nomi_dap::TERMINAL,
        aliases: &[],
        usage: TERMINAL,
        takes: Takes::Words,
        run: terminal,
    },
    // Go has it with no word at all.
    Command {
        name: "repl",
        aliases: &[],
        usage: repl::USAGE,
        takes: Takes::Words,
        run: repl::repl,
    },
    Command {
        name: "version",
        aliases: &["--version"],
        usage: version::USAGE,
        takes: Takes::Words,
        run: version::version,
    },
    Command {
        name: "help",
        aliases: &["--help", "-h"],
        usage: HELP,
        takes: Takes::Words,
        run: help,
    },
];

const LSP: &str = "usage: nomi lsp [--stdio]";
const DAP: &str = "usage: nomi dap";
const MCP: &str = "usage: nomi mcp";
const TERMINAL: &str = "usage: nomi dap-terminal <socket>";

/// The commands of `nomi` that are not here, each with the reason.
const ABSENT: &[(&str, &str)] = &[("upgrade", "it downloads a release")];

/// What `nomi help` says in Go, with an entry for each command.
const SUMMARY: &str = include_str!("help.txt");

const OFFLINE: &str = "--offline";
const HELP: &str = "usage: nomi help [command]";
const SEE_HELP: &str = "run `nomi help` for usage";

fn find(name: &str) -> Option<&'static Command> {
    let is_it = |x: &&Command| x.name == name || x.aliases.contains(&name);
    COMMANDS.iter().find(is_it)
}

/// The refusal of the command `name`, when it is one that is not here.
fn refuse_absent(name: &str) -> Result<(), String> {
    match ABSENT.iter().find(|x| x.0 == name) {
        Some((_, why)) => Err(refused("nomi", &format!("`nomi {name}`: {why}"))),
        None => Ok(()),
    }
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1);
    let args: Vec<String> = args.map(|x| x.to_string_lossy().into_owned()).collect();
    nomi_compile::compiler::register();
    nomi_cache::version::built_from(version::name());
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
        return repl::repl(&[]);
    };
    if let Some(command) = find(name) {
        let own = match command.takes {
            Takes::ProgramAndItsWords | Takes::ToolAndItsWords => {
                args.iter().take_while(|x| is_flag(x)).count()
            }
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
        let is_kept = |x: &&String| command.takes == Takes::ToolAndItsWords || *x != OFFLINE;
        let kept: Vec<String> = own.iter().filter(is_kept).cloned().collect();
        packages::fetch_before_a_load(kept.len() < own.len());
        return (command.run)(&[&kept, rest].concat());
    }
    refuse_absent(name)?;
    match &**name {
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

fn mcp(args: &[String]) -> Ended {
    if !args.is_empty() {
        return Err(MCP.to_string());
    }
    let options = nomi_mcp::Options {
        // The tools run `nomi check` and `nomi test` with this command.
        nomi: std::env::current_exe().map_err(|x| x.to_string())?,
        root: std::env::current_dir().map_err(|x| x.to_string())?,
        version: version::name(),
    };
    let (from, to) = (std::io::stdin().lock(), std::io::stdout());
    let served = nomi_mcp::serve(options, from, to);
    served.map_err(|x| x.to_string()).map(|()| 0)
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
    match args {
        [] => write_standard(Standard::Output, summary().as_bytes()),
        [name] => {
            refuse_absent(name)?;
            let Some(command) = find(name) else {
                let name = quote(name.as_bytes());
                return Err(format!("nomi help: unknown command {name}\n{SEE_HELP}"));
            };
            say(Standard::Output, command.usage);
        }
        _ => return Err(HELP.to_string()),
    }
    Ok(0)
}

/// [`SUMMARY`] without the entries of [`ABSENT`]. An entry
/// starts with its command, further left than the lines that go on with it.
fn summary() -> String {
    let mut out = String::new();
    let mut is_here = true;
    for line in SUMMARY.split_inclusive('\n') {
        if let Some(entry) = line.strip_prefix("  nomi ") {
            let name = entry.split(' ').next().unwrap_or_default();
            is_here = refuse_absent(name).is_ok();
        } else if line.starts_with("  --") {
            is_here = true;
        }
        if is_here {
            out += line;
        }
    }
    out
}
