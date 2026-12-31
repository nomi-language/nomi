//! The cache of what `nomi build` writes a program into. The Go command keeps
//! what it built there, each under a key, and both commands keep what came of a
//! release: `nomi-vm/<version>/<os>_<arch>/`, with the files of that release for
//! that target.

use std::path::{Path, PathBuf};

use super::{age, mark_pruned, mark_used, prune_entries, set, user_directory, DAY, MARK, UNUSED};

/// The variable that names the cache's directory.
pub const VARIABLE: &str = "NOMI_RUNNER_CACHE_ROOT";

/// The directory of what came of releases, one directory for each.
pub const RELEASES: &str = "nomi-vm";

/// The cache's directory.
pub fn root() -> Result<PathBuf, String> {
    if let Some(dir) = set(VARIABLE) {
        return Ok(dir.into());
    }
    let user = user_directory();
    let user = user.map_err(|why| format!("locating user cache dir: {why}"))?;
    Ok(user.join("nomi/builds"))
}

/// Notes that what the cache at `root` has of the release `version` was used,
/// and once a day removes what it has of each release that nothing has used
/// for two weeks.
pub fn used(root: &Path, version: &str) {
    let releases = root.join(RELEASES);
    mark_used(&releases.join(version));
    if age(&releases.join(MARK)).is_none_or(|x| x >= DAY) && mark_pruned(&releases) {
        prune_entries(&releases, UNUSED);
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, File};
    use std::time::SystemTime;

    use super::*;
    use crate::disk::Temporary;

    #[test]
    fn a_release_that_is_used_stays_and_an_old_one_goes() -> std::io::Result<()> {
        let dir = Temporary::new(&std::env::temp_dir(), "runners")?;
        let releases = dir.path().join(RELEASES);
        let [old, own] = ["v0.0.1", "v0.0.2"].map(|x| releases.join(x));
        for release in [&old, &own] {
            create_dir_all(release.join("linux_amd64"))?;
            File::open(release)?.set_modified(SystemTime::now() - 2 * UNUSED)?;
        }
        used(dir.path(), "v0.0.2");
        assert!(own.exists());
        assert!(!old.exists());
        Ok(())
    }
}
