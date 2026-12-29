//! The `nomi` command with no Go: what `cmd/nomi` does for the same words
//! (docs/tooling.md), with the same output and the same status. It is for
//! checking the Rust code against the Go code, and is not a user's command.
//!
//! [`COMMANDS`] is the one table of what it does. What loads a program is in
//! `nomi_compile::command`, the servers are `nomi-lsp` and `nomi-dap`, and
//! `packages` runs those of `nomi_project::packages`. A command that is not
//! here is refused by its name.
//!
//! What a command refuses is status 1, as the Go command has it. Where the
//! Rust compiler or the engine lacks something, the status is 3, and 2 when
//! the engine could not go on.

use std::process::ExitCode;

use nomi_compile::command::{
    build, check, fmt, is_flag, is_program, on_its_own_stack, refused, run, say, test,
    unknown_flag, Broken, Ended,
};
use nomi_text::quote::quote;
use nomi_vm::Standard;

struct Command {
    name: &'static str,
    usage: &'static str,
    /// The words after the first that is no flag are a program's own.
    is_of_a_program: bool,
    run: fn(&[String]) -> Ended,
}

const COMMANDS: &[Command] = &[
    Command {
        name: "run",
        usage: run::USAGE,
        is_of_a_program: true,
        run: run::run,
    },
    Command {
        name: "test",
        usage: test::USAGE,
        is_of_a_program: false,
        run: test::test,
    },
    Command {
        name: "check",
        usage: check::USAGE,
        is_of_a_program: false,
        run: check::check,
    },
    Command {
        name: "build",
        usage: build::USAGE,
        is_of_a_program: false,
        run: build::build,
    },
    Command {
        name: "fmt",
        usage: fmt::USAGE,
        is_of_a_program: false,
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
        let own = match command.is_of_a_program {
            true => args.iter().take_while(|x| is_flag(x)).count(),
            false => args.len(),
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
        name if !is_flag(name) && is_program(name) => run::program(name, args),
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
