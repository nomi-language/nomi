//! `std::wasm` where wasmtime does not build: there is none.

use std::path::PathBuf;

use nomi_rt::Halt;

use crate::Acting;

/// There is no machine code to keep.
pub fn keep_modules_in(_: fn() -> Option<PathBuf>) {}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    name.strip_prefix("wasm/host.")?;
    Some(|_, _| Err(Halt::unsupported("std::wasm in WebAssembly")))
}
