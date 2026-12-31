//! What the linker is told of each module of WebAssembly that is made of the
//! engine, so that a plain `cargo build` makes the one that `nomi build`
//! writes: 16 MiB of stack, a memory of 1 GiB at most, and no names of
//! functions, which are half its size. It is the build script of each of their
//! packages.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=../link-wasm.rs");
    let var = |name| std::env::var(name).unwrap_or_default();
    if !var("CARGO_CFG_TARGET_FAMILY")
        .split(',')
        .any(|x| x == "wasm")
    {
        return;
    }
    for arg in [
        "-zstack-size=16777216",
        "--max-memory=1073741824",
        "--strip-all",
    ] {
        println!("cargo::rustc-link-arg={arg}");
    }
    // Rust links a command with the start of one, and a library with none.
    if var("CARGO_PKG_NAME") == "nomi-reactor" {
        let said = Command::new(var("RUSTC"))
            .args(["--print", "sysroot"])
            .output();
        let root = said.map_or_else(|_| Vec::new(), |x| x.stdout);
        let root = String::from_utf8_lossy(&root);
        let start = Path::new(root.trim())
            .join("lib/rustlib")
            .join(var("TARGET"))
            .join("lib/self-contained/crt1-reactor.o");
        println!("cargo::rustc-link-arg-cdylib={}", start.display());
    }
}
