//! What a release holds, and how it is installed: `scripts/release.sh`,
//! `scripts/homebrew-formula.sh` and `scripts/install.sh`.
//!
//! | Module | What it holds |
//! |---|---|
//! | [`host`] | a server that has releases, on this machine alone |
//! | [`run`] | a run of `install.sh` in a home of its own |
//! | [`layout`] | the platforms of a release are those that the workflow builds and that `nomi build` asks for |
//! | [`formula`] | the formula of Homebrew has the sums of the archives |
//! | [`install`] | what the script downloads, checks, writes and refuses |
//! | [`profiles`] | the profile that it adds its directory to |
//! | [`others`] | what it does with another `nomi` on PATH |
//! | [`whole`] | a release that `release.sh` built installs, runs, builds and upgrades |
//!
//! `scripts/install.ps1` needs PowerShell and an executable to install, and
//! `TestInstallPowerShellScript` (`cmd/nomi`) runs it.

#![cfg(unix)]

mod formula;
mod host;
mod install;
mod layout;
mod others;
mod profiles;
mod run;
mod whole;

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.ancestors().nth(2).unwrap().to_path_buf()
}

fn read(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    let text = std::fs::read(path).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
    String::from_utf8_lossy(&text).into_owned()
}
