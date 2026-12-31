//! `nomi build --target wasip1/wasm`: writes a program as a module that a WASI
//! runtime runs, which is the engine's module with the program's image in its
//! memory. The engine's modules are found here for every build.

use std::path::Path;

use nomi_effects::Class;
use nomi_image::Symbol;
use nomi_vm::attach_to_module;

use super::build::{beyond, bytes_of, found, image_of, write_whole};
use super::files::refusal;
use super::program::Unmade;
use super::refused;

/// The target, as Go names it.
pub(super) const TARGET: &str = "wasip1/wasm";

/// What a WASI host cannot do.
const LACKS: [Class; 5] = [
    Class::Connect,
    Class::Display,
    Class::Listen,
    Class::Network,
    Class::Processes,
];

/// A module of the engine, which a build writes a program into.
pub(super) struct Module {
    /// Names it in the environment.
    pub variable: &'static str,
    pub file: &'static str,
    /// The package that it is built from.
    pub package: &'static str,
    /// What needs it.
    pub what: &'static str,
}

/// The engine as a command.
pub(super) const ENGINE: Module = Module {
    variable: "NOMI_ENGINE_WASI",
    file: "nomi-engine.wasm",
    package: "nomi-vm",
    what: "--target wasip1/wasm",
};

/// The engine as a module that its host calls (`nomi-reactor`).
pub(super) const REACTOR: Module = Module {
    variable: "NOMI_ENGINE_REACTOR",
    file: "nomi_engine_reactor.wasm",
    package: "nomi-reactor",
    what: "a program with an `export fn` for wasip1/wasm",
};

/// What runs a reactor from JavaScript, and its types, by their names.
const LOADER: [(&str, &str); 2] = [
    (
        "nomi-wasi.js",
        include_str!("../../../../cmd/nomi/wasi/nomi-wasi.js"),
    ),
    (
        "nomi-wasi.d.ts",
        include_str!("../../../../cmd/nomi/wasi/nomi-wasi.d.ts"),
    ),
];

/// Writes [`LOADER`] beside the reactor `out`.
pub(super) fn write_loader(out: &Path) -> Result<(), String> {
    for (name, text) in LOADER {
        let to = out.with_file_name(name);
        let wrote = write_whole(&to, &[text.as_bytes()], false);
        wrote.map_err(|e| refusal("open", &to, &e))?;
    }
    Ok(())
}

impl Module {
    /// Its octets, or why there are none.
    pub(super) fn read(&self) -> Result<Vec<u8>, String> {
        let Module {
            variable,
            file,
            package,
            what,
        } = self;
        let path = found(variable, file, Path::is_file)?;
        let path = path.ok_or_else(|| {
            format!("no {file} beside nomi-rs or on PATH, which {what} needs; {variable} can name it, or build it in a checkout of Nomi with `cargo build --release --manifest-path rust/Cargo.toml --target wasm32-wasip1 -p {package}`, which needs `rustup target add wasm32-wasip1`, and put it beside nomi")
        })?;
        let module = std::fs::read(&path).map_err(|e| refusal("open", &path, &e))?;
        match module.starts_with(b"\0asm") {
            true => Ok(module),
            false => Err(format!("{} is not a WebAssembly module", path.display())),
        }
    }
}

/// The module of the program in the file at `entry`, and whether it is a
/// reactor, which one that exports a function is.
pub(super) fn module_of(entry: &Path, allowed: &[String]) -> Result<(Vec<u8>, bool), Unmade> {
    let own = |why: &str| Unmade::Other(format!("nomi build: {why}"));
    let (image, _) = image_of(entry, true)?;
    let on = ("nomi build --target wasip1/wasm", TARGET, &LACKS[..]);
    if let Some(why) = beyond(on, &image, entry, allowed) {
        return Err(why.into());
    }
    if !image.image[image.image.root].is_empty() {
        let what = "--target wasip1/wasm for a program that uses std::compiler";
        return Err(refused("nomi build", what).into());
    }
    let of_wasm = |x: &Symbol| image.image[x.name].starts_with(b"wasm/host.");
    if image.image.symbols.iter().any(of_wasm) {
        return Err(own("this program uses WebAssembly modules, which no runner for wasip1/wasm has; build it for another target"));
    }
    let is_reactor = !image.image.exports.is_empty();
    let of = if is_reactor { REACTOR } else { ENGINE };
    let image = bytes_of(&image)?;
    let engine = of.read().map_err(|why| own(&why))?;
    let module = attach_to_module(&engine, &image);
    let why = || own(&format!("{} has no room for the program", of.file));
    Ok((module.ok_or_else(why)?, is_reactor))
}
