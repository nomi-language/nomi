//! `std::wasm` where wasmtime does not build: there is none.

use nomi_rt::Halt;

use crate::Acting;

pub(crate) fn acting(name: &str) -> Option<Acting> {
    name.strip_prefix("wasm/host.")?;
    Some(|_, _| Err(Halt::unsupported("std::wasm in WebAssembly")))
}
