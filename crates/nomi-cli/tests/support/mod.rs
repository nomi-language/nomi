//! What the tests of the builds for WebAssembly share: the engine's modules, and
//! a directory to build in.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nomi_project::files::real;

/// The module `file` of the engine, built from `package`, or the one that
/// `variable` names. There is none when it cannot be built here.
pub fn module(variable: &str, package: &str, file: &str) -> Option<PathBuf> {
    if let Some(named) = std::env::var_os(variable) {
        return Some(named.into());
    }
    let root = Command::new("rustc").args(["--print", "sysroot"]).output();
    let root = String::from_utf8(root.ok()?.stdout).ok()?;
    let target = Path::new(root.trim()).join("lib/rustlib/wasm32-wasip1");
    if !target.is_dir() {
        println!("no wasm32-wasip1 to build the engine for, so this checks nothing");
        return None;
    }
    let made = Path::new(env!("CARGO_BIN_EXE_nomi-rs"));
    let target = made.ancestors().nth(2).expect("a target directory");
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .args(["build", "--quiet", "--manifest-path"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"))
        .args(["-p", package, "--target", "wasm32-wasip1"])
        .arg("--target-dir")
        .arg(target);
    let mut profile = "debug";
    if cfg!(debug_assertions) {
        // With none of it, a program's frames are too many for the stack.
        cargo.env("CARGO_PROFILE_DEV_OPT_LEVEL", "1");
    } else {
        cargo.arg("--release");
        profile = "release";
    }
    assert!(cargo.status().expect("cargo runs").success());
    let dir = target.join("wasm32-wasip1").join(profile);
    Some(dir.join(file))
}

/// Whether there is a Node to run a module.
pub fn has_node() -> bool {
    let node = Command::new("node").arg("--version").output();
    let has = node.is_ok_and(|x| x.status.success());
    if !has {
        println!("no node on PATH, so this checks nothing");
    }
    has
}

/// A directory of a test's own, which is removed after it.
pub struct Dir(pub PathBuf, &'static str);

impl Dir {
    /// The commands that run in it are told of an engine by `variable`.
    pub fn new(variable: &'static str, name: &str) -> Dir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{variable}-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(real(&dir).unwrap(), variable)
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
    }

    pub fn nomi(&self, engine: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
        for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
            command.env(name, self.0.join(".home"));
        }
        command.env(self.1, engine);
        command.env("NOMI_ARTIFACT_CACHE", "off");
        command.env("NOMI_BROWSER", "none");
        command.env_remove("NAME").args(args).current_dir(&self.0);
        command
    }

    /// What a command prints to standard error, and its status.
    pub fn does(&self, engine: &Path, args: &[&str]) -> (i32, String) {
        let Output { status, stderr, .. } = self.nomi(engine, args).output().unwrap();
        let said = String::from_utf8(stderr).unwrap();
        (status.code().unwrap(), said)
    }

    /// The path of every file below `name`.
    pub fn files(&self, name: &str) -> BTreeSet<String> {
        let root = self.0.join(name);
        let (mut out, mut dirs) = (BTreeSet::new(), vec![root.clone()]);
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
                    out.insert(name.replace('\\', "/"));
                }
            }
        }
        out
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
