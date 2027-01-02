//! `nomi build --target wasip1/wasm`: writes a program as a module that a WASI
//! runtime runs, which is the engine's module with the program's image in its
//! memory.

use std::path::Path;

use nomi_effects::Class;
use nomi_image::Symbol;
use nomi_vm::attach_to_module;

use super::build::{beyond, bytes_of, image_of, write_whole, Caller};
use super::engine::{Engine, WASM};
use super::files::refusal;
use super::program::Unmade;
use super::refused;

/// What a WASI host cannot do.
const LACKS: [Class; 5] = [
    Class::Connect,
    Class::Display,
    Class::Listen,
    Class::Network,
    Class::Processes,
];

/// What runs a reactor from JavaScript, and its types, by their names.
const LOADER: [(&str, &str); 2] = [
    ("nomi-wasi.js", include_str!("../../assets/nomi-wasi.js")),
    (
        "nomi-wasi.d.ts",
        include_str!("../../assets/nomi-wasi.d.ts"),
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

/// The module of the program in the file at `entry`, and whether it is a
/// reactor, which one that exports a function is.
pub(super) fn module_of(entry: &Path, allowed: &[String]) -> Result<(Vec<u8>, bool), Unmade> {
    let own = |why: &str| Unmade::Other(format!("nomi build: {why}"));
    let (image, _) = image_of(entry, Caller::Host)?;
    let on = ("nomi build --target wasip1/wasm", WASM, &LACKS[..]);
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
    let of = match is_reactor {
        true => Engine::reactor(),
        false => Engine::wasi(),
    };
    let image = bytes_of(&image)?;
    let engine = of.read().map_err(|why| own(&why))?;
    let module = attach_to_module(&engine, &image);
    let why = || own("the engine has no room for the program");
    Ok((module.ok_or_else(why)?, is_reactor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::files::parse;

    /// The loader's comments show a signature as a reactor answers one: a
    /// Nomi function's, without its `fn`.
    #[test]
    fn a_signature_in_a_comment_is_nomis() {
        for (name, text) in LOADER {
            let found = text.split("signature").nth(1);
            let shown = found.and_then(|x| x.split('"').nth(1)).unwrap_or_default();
            let declared = format!("fn {shown}\n    todo\nend\n");
            assert!(
                shown.contains('(') && parse(declared.as_bytes()).is_ok(),
                "{name}: {shown}"
            );
        }
    }
}
