//! What the running command calls itself (internal/buildversion).
//!
//! The command alone knows, since cargo stamps it when it is built. It says so
//! when it starts ([`built_from`]), and whatever tells a version reads it here.

use std::sync::OnceLock;

static NAME: OnceLock<String> = OnceLock::new();

/// Has the command called `name`: its release with its commit after it,
/// `v1.2.3 (1a2b3c4)`, or its commit alone.
pub fn built_from(name: String) {
    let _ = NAME.set(name);
}

/// How a message names the command, which is `unknown` when that does not say.
pub fn name() -> &'static str {
    NAME.get().map_or("unknown", String::as_str)
}

/// The release that the command is, or None for one that is built from its
/// source.
pub fn release() -> Option<&'static str> {
    release_of(name())
}

fn release_of(name: &str) -> Option<&str> {
    let release = name.split(" (").next()?;
    is_release(release).then_some(release)
}

/// Whether `version`, as [`name`] has it, is a release's: `v1.2.3 (1a2b3c4)`.
pub fn is_release(version: &str) -> bool {
    let tag = version.split(" (").next().unwrap_or_default();
    let Some(tag) = tag.strip_prefix('v') else {
        return false;
    };
    let (numbers, before) = tag.split_once('-').unwrap_or((tag, "0"));
    let is_number = |x: &str| {
        let has_digits = !x.is_empty() && x.bytes().all(|x| x.is_ascii_digit());
        has_digits && (x == "0" || !x.starts_with('0'))
    };
    let may = |x: u8| x.is_ascii_alphanumeric() || matches!(x, b'.' | b'-');
    numbers.split('.').count() == 3
        && numbers.split('.').all(is_number)
        && !before.is_empty()
        && before.bytes().all(may)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_starts_with_its_release() {
        assert_eq!(release_of("v0.0.2 (0123456789ab)"), Some("v0.0.2"));
        assert_eq!(release_of("v0.1.0-rc.1"), Some("v0.1.0-rc.1"));
        assert_eq!(release_of("0123456789ab-dirty"), None);
        assert_eq!(release_of("unknown"), None);
    }

    #[test]
    fn the_versions_of_releases() {
        for version in ["v0.0.1", "v1.20.3 (1a2b3c4)", "v0.1.0-rc.1"] {
            assert!(is_release(version), "{version}");
        }
        for version in ["unknown", "1a2b3c4", "v1.2", "v1.02.3", "v1.2.3-", "1.2.3"] {
            assert!(!is_release(version), "{version}");
        }
    }
}
