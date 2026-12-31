//! `nomi version` (cmd/nomi/version.go, internal/buildversion).
//!
//! Go stamps the commit that it builds a binary from into the binary, and the
//! tag of it. Cargo stamps neither, so `build.rs` does. A build outside a
//! checkout has no commit and is called `unknown`. The build of a release's
//! archive is told which release it is too.

use nomi_cache::version::is_release;
use nomi_compile::command::{say, Ended};
use nomi_host::{arch, os};
use nomi_vm::Standard;

use crate::editor::stale_lines;

pub const USAGE: &str = "usage: nomi version";

/// The commit that this was built from, with `-dirty` after it when something
/// was changed since.
fn token() -> &'static str {
    match env!("NOMI_COMMIT") {
        "" => "unknown",
        commit => commit,
    }
}

/// The release that this is, which is none when it was built as none and is of
/// no release's commit.
pub fn release() -> Option<&'static str> {
    let tags = env!("NOMI_TAGS").split_whitespace();
    let mut all = std::iter::once(BUILT_AS).chain(tags);
    all.find(|x| is_release(x))
}

/// The release that `build.rs` was told of, or nothing.
const BUILT_AS: &str = env!("NOMI_BUILD_RELEASE");

/// Whether this is of a release's archive, with what a release has beside it.
pub fn is_of_an_archive() -> bool {
    !BUILT_AS.is_empty()
}

/// What a message calls this build: its release with its commit after it, or
/// its commit.
pub fn name() -> String {
    match release() {
        Some(release) => format!("{release} ({})", token()),
        None => token().to_string(),
    }
}

/// What it prints of a build and where that runs.
fn line(release: Option<&str>, token: &str, platform: &str) -> String {
    match release {
        Some(release) => format!("nomi {release} ({token}, {platform})"),
        None => format!("nomi {token} ({platform})"),
    }
}

pub fn version(_: &[String]) -> Ended {
    let platform = format!("{}/{}", os(), arch());
    say(Standard::Output, &line(release(), token(), &platform));
    for line in stale_lines() {
        say(Standard::Output, &line);
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_named_before_its_commit() {
        let at = "darwin/arm64";
        let commit = "0123456789ab";
        assert_eq!(line(None, commit, at), "nomi 0123456789ab (darwin/arm64)");
        let released = line(Some("v0.0.14"), commit, at);
        assert_eq!(released, "nomi v0.0.14 (0123456789ab, darwin/arm64)");
    }

    /// What `build.rs` stamped is what git says of this checkout. Only the
    /// commit is compared, since a file may have changed after the build.
    #[test]
    fn it_is_of_the_commit_that_it_was_built_from() {
        let here = env!("CARGO_MANIFEST_DIR");
        let git = std::process::Command::new("git")
            .args(["-C", here, "rev-parse", "HEAD"])
            .output();
        let commit = git.ok().filter(|x| x.status.success());
        let commit = commit.map(|x| String::from_utf8(x.stdout).unwrap());
        let built = token().trim_end_matches("-dirty");
        match commit {
            Some(commit) => assert_eq!(built, &commit[..12]),
            None => assert_eq!(built, "unknown"),
        }
    }
}
