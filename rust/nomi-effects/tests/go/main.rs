//! What Go's effect walk answers (docs/contributing/harnesses.md, "Effects").
//!
//! `cases` holds a sample of it: `walks.txt` what the walk finds in the images
//! of nomi-image's cases, and `reports.txt` what each command says of the
//! projects in `projects.txt`. `NOMI_EFFECTS_EXPORT` names the directory of an
//! export instead, and `NOMI_IMAGES` the images that it walked.

mod programs;
mod reports;
mod walks;

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

use std::path::PathBuf;

/// The directory that `name` holds, or `None` where no export is named.
fn directory(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|x| panic!("{}: {x}", path.display()))
}
