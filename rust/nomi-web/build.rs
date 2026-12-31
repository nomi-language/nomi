//! Lists the packages that the site links, for `src/packages.rs`, each with
//! the files that a program which imports it reads
//! (internal/tourpackages/packages.go).

use std::error::Error;
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// The directories of the packages below `lib/`.
const PACKAGES: [&str; 5] = [
    "sql/postgres",
    "sql/sqlite",
    "sql/migrate",
    "sql/sqlkit",
    "play",
];

fn main() -> Result<(), Box<dyn Error>> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).ok_or("not set");
    let lib = var("CARGO_MANIFEST_DIR")?
        .join("../../lib")
        .canonicalize()?;
    let mut table = String::from("[\n");
    for dir in PACKAGES {
        let root = lib.join(dir);
        let mut files = vec![root.join("nomi.toml")];
        add_files(&root, &root, &mut files)?;
        files.sort();
        let name = root.file_name().and_then(|x| x.to_str());
        writeln!(table, "({:?}, &[", name.unwrap_or_default())?;
        for file in files {
            let below = file.strip_prefix(&root)?.display().to_string();
            writeln!(table, "({below:?}, include_bytes!({file:?})),")?;
        }
        table.push_str("]),\n");
        println!("cargo::rerun-if-changed={}", root.display());
    }
    table.push(']');
    std::fs::write(var("OUT_DIR")?.join("packages.rs"), table)?;
    Ok(())
}

/// Adds the Nomi files below `dir` that are no tests, and what they embed, each
/// of which is a path from the package's root. A directory with a manifest is
/// another package.
fn add_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), Box<dyn Error>> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|x| x.to_str());
        let name = name.unwrap_or_default().to_string();
        if path.is_dir() {
            let is_left_out = name.starts_with('.') || name == "testdata";
            if !is_left_out && !path.join("nomi.toml").exists() {
                add_files(root, &path, out)?;
            }
        } else if name.ends_with(".nomi") && !name.ends_with("_test.nomi") {
            let text = std::fs::read_to_string(&path)?;
            for line in text.lines().filter(|x| x.starts_with("embed ")) {
                let named = line.split('`').nth(1).ok_or("an embed of no path")?;
                let file = root.join(named);
                if !file.is_file() {
                    return Err(format!("{line}: {} has no such file", root.display()).into());
                }
                out.push(file);
            }
            out.push(path);
        }
    }
    Ok(())
}
