//! Decoding then encoding every image the Go compiler wrote gives back its
//! bytes.
//!
//! `NOMI_IMAGES` names a directory `TestIRImage_Export` (internal/vm) wrote.
//! Every `image*.bin` under it is checked. Without the variable the test
//! checks nothing and says so.

use std::path::{Path, PathBuf};

use nomi_image::{decode, encode, split_image};

#[test]
fn every_exported_image_round_trips() {
    let Some(dir) = std::env::var_os("NOMI_IMAGES") else {
        println!("skipped: NOMI_IMAGES names no directory of images");
        return;
    };
    let mut paths = Vec::new();
    images(Path::new(&dir), &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no image*.bin under {}", dir.display());

    let failures: Vec<String> = paths
        .iter()
        .filter_map(|p| Some(format!("{}: {}", p.display(), check(p).err()?)))
        .collect();
    println!("{} images checked, {} differ", paths.len(), failures.len());
    assert!(
        failures.is_empty(),
        "{} of {} images do not round trip:\n{}",
        failures.len(),
        paths.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

fn images(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            images(&path, out);
        } else if name.starts_with("image") && name.ends_with(".bin") {
            out.push(path);
        }
    }
}

fn check(path: &Path) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (code, _) = split_image(&bytes).map_err(|e| e.to_string())?;
    let written = encode(&decode(&bytes).map_err(|e| e.to_string())?);
    if written == code {
        return Ok(());
    }
    let at = code
        .iter()
        .zip(&written)
        .take_while(|(a, b)| a == b)
        .count();
    Err(format!(
        "differs from byte {at}; {} bytes read, {} written",
        code.len(),
        written.len()
    ))
}
