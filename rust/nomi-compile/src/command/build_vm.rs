//! `nomi build-vm`: writes the engine with no program in it, which runs the
//! compiled one (`.nomic`) that it is given (cmd/nomi/build_vm.go).

use std::path::{Path, PathBuf};

use super::build::{system, target_of, write_whole};
use super::engine::{host, suffix, Engine, WASM};
use super::files::refusal;
use super::wasi::write_loader;
use super::{is_flag, refused, unknown_flag, Ended, Words};

pub const USAGE: &str =
    "usage: nomi build-vm [--target <os>/<arch>] [--compiler | --no-network] [-o <out>]
       nomi build-vm --reactor [--compiler | --no-network] [-o <out>]";

const CMD: &str = "nomi build-vm";

/// Which engine is written.
#[derive(PartialEq, Eq)]
enum Of {
    /// The one of this system.
    System(String),
    /// A command of a WASI runtime.
    Wasi,
    /// A module whose host loads a program and calls it.
    Reactor,
}

struct Options {
    out: PathBuf,
    of: Of,
    compiles: bool,
}

fn options(args: &[String]) -> Result<Options, String> {
    let (mut out, mut target) = (None, None);
    let (mut compiles, mut no_network) = (false, false);
    let is_reactor = args.iter().any(|x| x == "--reactor");
    let mut words = Words::of(args);
    while let Some(word) = words.next() {
        let needs = || format!("{CMD}: {word} needs a value\n{USAGE}");
        match word {
            "--reactor" => {}
            "--compiler" => compiles = true,
            "--no-network" => no_network = true,
            "--target" => target = Some(target_of(CMD, words.next().ok_or_else(needs)?)?),
            _ => {
                if let Some(to) = words.value(word, "-o") {
                    out = Some(to.ok_or_else(needs)?.to_string());
                } else if is_flag(word) {
                    return Err(unknown_flag(CMD, word, USAGE));
                } else if is_reactor {
                    return Err(format!("{CMD}: the reactor carries no program, so it takes no file ({word}). A program with an `export fn` already builds a reactor: nomi build {word} --target wasip1/wasm\n{USAGE}"));
                } else {
                    return Err(format!("{CMD}: the VM carries no program, so it takes no file ({word}). nomi build {word} writes the program with the VM\n{USAGE}"));
                }
            }
        }
    }
    let of = match target {
        Some(x) if is_reactor && x != WASM => {
            return Err(format!("{CMD} --reactor: the reactor is a WASI module, so it builds for wasip1/wasm, not {x}\n{USAGE}"));
        }
        _ if is_reactor => Of::Reactor,
        Some(x) if x == WASM => Of::Wasi,
        Some(x) => Of::System(system(CMD, x)?),
        None => Of::System(host()),
    };
    if no_network {
        let what = "--no-network: the Rust engine has one build, which has the network where its target does";
        return Err(refused(CMD, what));
    }
    if compiles && !matches!(of, Of::System(_)) {
        let what = "--compiler for wasip1/wasm: its modules have no compiler in them";
        return Err(refused(CMD, what));
    }
    let name = match &of {
        Of::System(target) => format!("nomi-vm{}", suffix(target)),
        Of::Wasi => "nomi-vm.wasm".to_string(),
        Of::Reactor => "nomi-vm-reactor.wasm".to_string(),
    };
    Ok(Options {
        out: out.unwrap_or(name).into(),
        of,
        compiles,
    })
}

pub fn build_vm(args: &[String]) -> Ended {
    let Options { out, of, compiles } = options(args)?;
    let cmd = match of {
        Of::Reactor => "nomi build-vm --reactor",
        _ => CMD,
    };
    let own = |why: String| format!("{cmd}: {why}");
    let engine = match &of {
        Of::System(target) => Engine::of(target, compiles),
        Of::Wasi => Engine::wasi(),
        Of::Reactor => Engine::reactor(),
    };
    let octets = engine.read().map_err(own)?;
    let dir = out.parent().unwrap_or(Path::new(""));
    if of == Of::Reactor {
        let made = std::fs::create_dir_all(dir);
        made.map_err(|e| own(refusal("mkdir", dir, &e)))?;
    }
    let wrote = write_whole(&out, &[&octets], true);
    wrote.map_err(|e| own(refusal("open", &out, &e)))?;
    if of == Of::Reactor {
        write_loader(&out).map_err(own)?;
    }
    Ok(0)
}
