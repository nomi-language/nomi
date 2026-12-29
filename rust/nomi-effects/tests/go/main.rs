//! What Go's effect walk answers, over the export that the harness guide
//! names (docs/contributing/harnesses.md, "Effects"). `NOMI_EFFECTS_EXPORT`
//! is the export's directory and `NOMI_IMAGES` the images that it walked.

mod programs;
mod reports;
mod walks;

use std::path::PathBuf;

/// The directory that `name` holds, or `None` where no export is named.
fn directory(name: &str) -> Option<PathBuf> {
    let found = std::env::var_os(name).map(PathBuf::from);
    if found.is_none() {
        eprintln!("{name} names no export, so nothing is compared");
    }
    found
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|x| panic!("{}: {x}", path.display()))
}
