//! Lists the files that `nomi editor` writes for `src/editor/files.rs`, each
//! with what is in it, and tells `src/version.rs` which commit and which release
//! this is.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Each table, with the directory of the repository that its paths are from and
/// what it has of it.
const TABLES: [(&str, &str, &[&str]); 4] = [
    (
        "HELIX",
        "editors/helix",
        &["languages.toml", "runtime/queries"],
    ),
    (
        "NVIM",
        "editors/nvim",
        &[
            "README.md",
            "ftdetect",
            "ftplugin",
            "lsp",
            "lua",
            "plugin",
            "queries",
        ],
    ),
    (
        "GRAMMAR",
        "tree-sitter-nomi",
        &[
            "src/parser.c",
            "src/scanner.c",
            "src/tree_sitter",
            "tree-sitter-nomi.wasm",
        ],
    ),
    (
        "ZED",
        "editors/zed",
        &["debug_adapter_schemas", "extension.toml", "languages"],
    ),
];

/// What only a release carries, since it is built with other tools: each with
/// the variable that names the file when this is built.
const BUILT: [(&str, &str); 2] = [
    // editors/vscode/nomi.vsix, which npm builds.
    ("VSIX", "NOMI_BUILD_VSIX"),
    // The WebAssembly of editors/zed, which cargo builds for wasm32-wasip2.
    ("ZED_WASM", "NOMI_BUILD_ZED_WASM"),
];

/// The variable that names the release that this is built as. It is for the build
/// of a release's archive alone: `nomi upgrade` replaces a `nomi` that has it.
const RELEASE: &str = "NOMI_BUILD_RELEASE";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .ok_or(name.to_string())
    };
    let own = var("CARGO_MANIFEST_DIR")?;
    // `canonicalize` writes a path on Windows that not every program can have as
    // its directory, and git runs in this one.
    let repository = own.ancestors().nth(2).ok_or("no repository")?.to_path_buf();
    let mut out = String::new();
    for (name, dir, parts) in TABLES {
        writeln!(out, "pub const {name}: &[File] = &[")?;
        let dir = repository.join(dir);
        for part in parts {
            println!("cargo::rerun-if-changed={}", dir.join(part).display());
            add(&dir, part, &mut out)?;
        }
        writeln!(out, "];")?;
    }
    for (name, variable) in BUILT {
        println!("cargo::rerun-if-env-changed={variable}");
        let held = match var(variable).ok().filter(|x| !x.as_os_str().is_empty()) {
            Some(path) => {
                let path = path.canonicalize()?;
                println!("cargo::rerun-if-changed={}", path.display());
                format!("Some(include_bytes!({path:?}))")
            }
            None => "None".to_string(),
        };
        writeln!(out, "pub const {name}: Option<&[u8]> = {held};")?;
    }
    std::fs::write(var("OUT_DIR")?.join("editors.rs"), out)?;
    println!("cargo::rerun-if-env-changed={RELEASE}");
    let release = std::env::var(RELEASE).unwrap_or_default();
    println!("cargo::rustc-env={RELEASE}={release}");
    stamp(&repository)
}

/// Sets what `nomi --version` reads: `NOMI_COMMIT`, the commit and whether
/// anything was changed since, and `NOMI_TAGS`, the tags of a commit that
/// nothing was changed since, the latest version first. Both are empty outside
/// a checkout.
///
/// It is found again when the commit or a tag is another and when Rust code or
/// std changes, which each make the binary another. A change to anything else
/// is seen by the next build after one of those.
fn stamp(repository: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        // A hook that builds has these, and they are for its own directory.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            git.env_remove(name);
        }
        // Looking at what changed writes nothing.
        git.args(["--no-optional-locks", "-c", "versionsort.suffix=-"]);
        let ran = git.args(args).current_dir(repository).output().ok()?;
        let said = ran.status.success().then_some(ran.stdout)?;
        Some(String::from_utf8(said).ok()?.trim().to_string())
    };
    let (mut commit, mut tags) = (String::new(), String::new());
    if let Some(whole) = git(&["rev-parse", "HEAD"]) {
        let is_same = git(&["status", "--porcelain"]).is_some_and(|x| x.is_empty());
        commit = whole.chars().take(12).collect();
        if is_same {
            let of_it = ["tag", "--points-at", "HEAD", "--sort=-version:refname"];
            tags = git(&of_it).unwrap_or_default().replace('\n', " ");
        } else {
            commit.push_str("-dirty");
        }
        // In a worktree `.git` is a file, and git knows where each of these is.
        let branch = git(&["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
        for of_git in ["HEAD", "logs/HEAD", "packed-refs", "refs/tags", &branch] {
            let path = git(&["rev-parse", "--git-path", of_git]).filter(|_| !of_git.is_empty());
            let path = path.map(|x| repository.join(x)).filter(|x| x.exists());
            if let Some(path) = path {
                println!("cargo::rerun-if-changed={}", path.display());
            }
        }
        for entry in std::fs::read_dir(repository.join("rust"))? {
            let of_crate = entry?.path().join("src");
            if of_crate.exists() {
                println!("cargo::rerun-if-changed={}", of_crate.display());
            }
        }
        for path in ["std", "rust/Cargo.lock"] {
            println!(
                "cargo::rerun-if-changed={}",
                repository.join(path).display()
            );
        }
    }
    println!("cargo::rustc-env=NOMI_COMMIT={commit}");
    println!("cargo::rustc-env=NOMI_TAGS={tags}");
    Ok(())
}

/// Adds the file at `path` below `dir`, or each one below it in the order of
/// their names. A name that starts with `.` or `_` is left out.
fn add(dir: &Path, path: &str, out: &mut String) -> Result<(), Box<dyn std::error::Error>> {
    let full = dir.join(path);
    if !full.is_dir() {
        writeln!(
            out,
            "File {{ path: {path:?}, held: include_bytes!({full:?}) }},"
        )?;
        return Ok(());
    }
    let entries = std::fs::read_dir(&full)?.collect::<Result<Vec<_>, _>>()?;
    let mut names: Vec<String> = entries
        .iter()
        .map(|x| x.file_name().to_string_lossy().into_owned())
        .filter(|x| !x.starts_with(['.', '_']))
        .collect();
    names.sort();
    for name in names {
        add(dir, &format!("{path}/{name}"), out)?;
    }
    Ok(())
}
