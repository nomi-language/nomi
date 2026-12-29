//! This machine in Go's words, and what a command does on its disk.

use std::io::{self, ErrorKind};
use std::path::Path;

/// The operating system.
pub fn system() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    }
}

pub fn processor() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        arch => arch,
    }
}

/// What Go calls an error of the system: the system's words with a small
/// letter first, and no number.
pub fn in_go(why: &io::Error) -> String {
    let said = why.to_string();
    let said = said.split(" (os error").next().unwrap_or_default();
    let mut chars = said.chars();
    let first = chars.next().map(|x| x.to_ascii_lowercase());
    first.into_iter().chain(chars).collect()
}

/// Makes the directory `dir`, and those above it that are not there.
pub fn make_directory(dir: &Path) -> Result<(), String> {
    let mut above: Vec<&Path> = dir.ancestors().collect();
    above.retain(|x| !x.as_os_str().is_empty() && !x.is_dir());
    for path in above.into_iter().rev() {
        let why = match std::fs::create_dir(path) {
            Ok(()) => continue,
            Err(_) if path.is_dir() => continue,
            Err(why) if why.kind() == ErrorKind::AlreadyExists => "not a directory".to_string(),
            Err(why) => in_go(&why),
        };
        return Err(format!("mkdir {}: {why}", path.display()));
    }
    Ok(())
}
