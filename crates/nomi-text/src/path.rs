//! A path as Nomi writes it.

/// A path of Windows with `/` between its names, which Windows reads too, and
/// without the `\\?\` that it starts the whole path of a file with. Nothing
/// that starts so can have a `/` in it.
pub fn slashed(path: &str) -> String {
    let plain = path
        .strip_prefix(r"\\?\")
        .and_then(|rest| match has_drive(rest) {
            true => Some(rest.to_string()),
            false => rest.strip_prefix(r"UNC\").map(|x| format!(r"\\{x}")),
        });
    plain.as_deref().unwrap_or(path).replace('\\', "/")
}

/// Whether `path` starts with a drive of Windows.
pub fn has_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [x, b':', ..] if x.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_one_separator() {
        for (path, want) in [
            ("", ""),
            (r"a\b/c", "a/b/c"),
            (r"C:\a\b", "C:/a/b"),
            (r"C:\", "C:/"),
            (r"\\?\C:\a\b", "C:/a/b"),
            (r"\\?\UNC\host\share\a", "//host/share/a"),
            (r"\\host\share\a", "//host/share/a"),
            // One that has no other name.
            (r"\\?\Volume{0}\a", "//?/Volume{0}/a"),
            (r"\\?\é:\a", "//?/é:/a"),
        ] {
            assert_eq!(slashed(path), want);
        }
    }
}
