//! `nomi version` (cmd/nomi/version.go).
//!
//! Go stamps the commit that it builds a binary from into the binary, and a
//! release is stamped with its tag. Cargo stamps neither, and there is no
//! release of this command, so its version is what the Go command says of a
//! binary with neither: `unknown`.

use nomi_compile::command::{say, Ended};
use nomi_host::{arch, os};
use nomi_vm::Standard;

use crate::editor::from_releases;

pub const USAGE: &str = "usage: nomi version";

/// What a build without its commit is called.
pub const NAME: &str = "unknown";

pub fn version(_: &[String]) -> Ended {
    let line = format!("nomi {NAME} ({}/{})", os(), arch());
    say(Standard::Output, &line);
    for line in from_releases() {
        say(Standard::Output, &line);
    }
    Ok(0)
}
