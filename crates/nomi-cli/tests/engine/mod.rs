//! The engine that `nomi-rs build` attaches a program to.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

/// The engine's binary for a build, by its variable or built here.
pub fn engine() -> &'static Path {
    static ENGINE: LazyLock<PathBuf> = LazyLock::new(|| {
        if let Some(engine) = std::env::var_os("NOMI_ENGINE_BIN") {
            return engine.into();
        }
        let made = Path::new(env!("CARGO_BIN_EXE_nomi-rs"));
        let target = made.ancestors().nth(2).expect("a target directory");
        let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .args(["build", "--quiet", "--manifest-path", manifest])
            .args(["-p", "nomi-vm", "-p", "nomi-compile", "--bins"])
            .arg("--target-dir")
            .arg(target);
        if !cfg!(debug_assertions) {
            cargo.arg("--release");
        }
        // What a test has from its own cargo. A build script asks to run again
        // when they change, and the next build without them would too.
        for (name, _) in std::env::vars_os() {
            let text = name.to_string_lossy();
            if ["CARGO_PKG_", "CARGO_MANIFEST_"]
                .iter()
                .any(|x| text.starts_with(x))
            {
                cargo.env_remove(name);
            }
        }
        let built = cargo.status().expect("cargo runs");
        assert!(built.success(), "the engine is built");
        made.with_file_name(format!("nomi-engine{}", std::env::consts::EXE_SUFFIX))
    });
    &ENGINE
}
