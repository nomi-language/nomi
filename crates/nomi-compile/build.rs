//! Lists std's modules for `src/std.rs`, each with its text.

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .ok_or(name.to_string())
    };
    let std = var("CARGO_MANIFEST_DIR")?
        .join("../../std")
        .canonicalize()?;
    let mut table = String::from("[\n");
    modules(&std, "std", &mut table)?;
    table.push(']');
    std::fs::write(var("OUT_DIR")?.join("modules.rs"), table)?;
    println!("cargo::rerun-if-changed={}", std.display());
    Ok(())
}

/// Adds the modules in `dir`, in the order of their names.
fn modules(dir: &Path, module: &str, table: &mut String) -> Result<(), Box<dyn std::error::Error>> {
    let entries = std::fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    let mut paths: Vec<PathBuf> = entries.iter().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let module = format!("{module}/{name}");
        if path.is_dir() {
            // What std's own tests read.
            if name != "_fixtures" {
                modules(&path, &module, table)?;
            }
        } else if path.extension().is_some_and(|x| x == "nomi") {
            writeln!(table, "({module:?}, include_str!({path:?})),")?;
        }
    }
    Ok(())
}
