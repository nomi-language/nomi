//! What the linker is told of each module of WebAssembly that is made of the
//! engine, so that a plain `cargo build` makes the one that `nomi build`
//! writes: 16 MiB of stack, a memory of 1 GiB at most, and no names of
//! functions, which are half its size. It is the build script of each of their
//! packages. Rust gives the reactor the start of one itself
//! (`crt1-reactor.o`), as it gives a command its own.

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
}
