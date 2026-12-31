//! What the linker is told of `nomi-engine-web.wasm`, so that a plain `cargo
//! build` makes the module that `nomi build --web` writes: 16 MiB of stack, a
//! memory of 1 GiB at most, and no names of functions, which are half its size.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let family = std::env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    if family.split(',').any(|x| x == "wasm") {
        for arg in [
            "-zstack-size=16777216",
            "--max-memory=1073741824",
            "--strip-all",
        ] {
            println!("cargo::rustc-link-arg-bins={arg}");
        }
    }
}
