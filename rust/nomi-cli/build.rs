//! Lists the files that `nomi editor` writes for `src/editor/files.rs`, each
//! with what is in it.

use std::fmt::Write;
use std::path::{Path, PathBuf};

/// Each table, with the directory of the repository that its paths are from
/// and what it has of it: what the `embed.go` there gives the Go command.
const TABLES: [(&str, &str, &[&str]); 3] = [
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
        &["src/parser.c", "src/scanner.c", "src/tree_sitter"],
    ),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .ok_or(name.to_string())
    };
    let repository = var("CARGO_MANIFEST_DIR")?.join("../..").canonicalize()?;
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
    std::fs::write(var("OUT_DIR")?.join("editors.rs"), out)?;
    Ok(())
}

/// Adds the file at `path` below `dir`, or each one below it in the order of
/// their names. As in Go, a name that starts with `.` or `_` is left out.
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
