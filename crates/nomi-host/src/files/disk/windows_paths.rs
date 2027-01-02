//! Windows' paths as text. A path of a program has either separator, and the
//! answers of this module have `/` alone, which Windows takes too.

/// `path` with `/` between its names, and without the `\\?\` that Windows
/// answers the whole path of a file with.
pub(in crate::files) fn slashed(path: &str) -> String {
    let path = match path.strip_prefix(r"\\?\") {
        Some(rest) if rest[..volume(rest)].ends_with(':') => rest.to_owned(),
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!("//{share}"),
            None => path.to_owned(),
        },
        None => path.to_owned(),
    };
    path.replace('\\', "/")
}

/// How much of a path says which drive or share it is on.
fn volume(path: &str) -> usize {
    if let [letter, b':', ..] = path.as_bytes() {
        return if letter.is_ascii_alphabetic() { 2 } else { 0 };
    }
    let Some(named) = path.strip_prefix("//") else {
        return 0;
    };
    let mut slashes = named.match_indices('/').map(|(at, _)| at + 2);
    slashes.nth(1).unwrap_or(path.len())
}

/// Whether a path starts at the root of a drive.
pub(in crate::files) fn is_rooted(path: &str) -> bool {
    path.starts_with('/') || path[volume(path)..].starts_with('/')
}

/// `path` from the directory `cwd`. One that starts with a slash is on the
/// drive of `cwd`, and one of a drive that does not (`C:a`) is from where
/// Windows is on that drive.
pub(in crate::files) fn join(cwd: &str, path: &str) -> String {
    match (volume(path), path.starts_with('/')) {
        (0, true) => format!("{}{path}", &cwd[..volume(cwd)]),
        (0, false) => format!("{}/{path}", cwd.trim_end_matches('/')),
        _ => path.to_owned(),
    }
}

/// The shortest path to the same place. Windows takes a `..` off so itself,
/// whatever the name before it is.
pub(in crate::files) fn clean(path: &str) -> String {
    let (volume, rest) = path.split_at(volume(path));
    match (volume, rest) {
        ("", _) => crate::path::clean(rest),
        (_, "") => volume.to_owned(),
        _ => format!("{volume}{}", crate::path::clean(rest)),
    }
}

/// What is left of `path` after the directory `root`, when it starts with it.
/// Windows does not tell a letter from its capital.
pub(in crate::files) fn after<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    let mut left = path.chars();
    for want in root.chars() {
        let found = left.next()?;
        if found != want && !found.to_lowercase().eq(want.to_lowercase()) {
            return None;
        }
    }
    Some(left.as_str())
}

/// A path without the slashes at its end, and whether it has any. Those of a
/// drive's root belong to it.
pub(super) fn trimmed(path: &str) -> (&str, bool) {
    let kept = path.trim_end_matches('/');
    match kept.len() <= volume(path) {
        true => (path, false),
        false => (kept, kept.len() < path.len()),
    }
}

/// The names of a path beneath a directory, as Windows reads them: a `..`
/// takes the name before it off, whatever that is, and a name has no dot and
/// no space at its end. `None` when one of them leads to a device, to another
/// drive or to a stream of a file, which are in no directory.
pub(super) fn names(names: Vec<Vec<u8>>) -> Option<Vec<Vec<u8>>> {
    let mut kept: Vec<Vec<u8>> = Vec::new();
    for name in names {
        if name == b".." {
            match kept.last() {
                Some(last) if last != b".." => drop(kept.pop()),
                _ => kept.push(name),
            }
            continue;
        }
        let is_end = |octet: &u8| !matches!(octet, b'.' | b' ');
        let length = name.iter().rposition(is_end).map_or(0, |last| last + 1);
        let name = &name[..length];
        if name.contains(&b':') || is_device(name) {
            return None;
        }
        if !name.is_empty() {
            kept.push(name.to_vec());
        }
    }
    if kept.is_empty() {
        kept.push(b".".to_vec());
    }
    Some(kept)
}

/// Whether Windows takes a name, with any ending, for a device of its own.
fn is_device(name: &[u8]) -> bool {
    let Ok(name) = std::str::from_utf8(name) else {
        return false;
    };
    let name = name.split('.').next().unwrap_or_default();
    let name = name.trim_end_matches(' ').to_ascii_uppercase();
    let numbered = ["COM", "LPT"].iter().find_map(|x| name.strip_prefix(x));
    let mut number = numbered.unwrap_or_default().chars();
    let is_port = matches!(number.next(), Some('1'..='9' | '¹' | '²' | '³'));
    matches!(&*name, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || is_port && number.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_one_separator() {
        for (path, want) in [
            (r"a\b/c", "a/b/c"),
            (r"C:\a\b", "C:/a/b"),
            (r"\\?\C:\a\b", "C:/a/b"),
            (r"\\?\UNC\host\share\a", "//host/share/a"),
            (r"\\host\share\a", "//host/share/a"),
            // One that has no other name.
            (r"\\?\Volume{0}\a", "//?/Volume{0}/a"),
        ] {
            assert_eq!(slashed(path), want);
        }
    }

    #[test]
    fn a_path_is_from_a_directory_or_from_a_root() {
        for (path, rooted, want) in [
            ("a", false, "C:/here/a"),
            ("../a", false, "C:/here/../a"),
            ("/a", true, "C:/a"),
            ("D:/a", true, "D:/a"),
            ("D:a", false, "D:a"),
            ("//host/share/a", true, "//host/share/a"),
        ] {
            assert_eq!(is_rooted(path), rooted, "{path}");
            assert_eq!(join("C:/here", path), want);
        }
        assert_eq!(join("C:/", "a"), "C:/a");
        assert_eq!(join("//host/share/b", "/a"), "//host/share/a");
    }

    #[test]
    fn a_cleaned_path_keeps_its_drive() {
        for (path, want) in [
            ("C:/a/./b//../c/", "C:/a/c"),
            ("C:/../a", "C:/a"),
            ("C:/", "C:/"),
            ("C:", "C:"),
            ("//host/share/a/../..", "//host/share/"),
            ("//host/share", "//host/share"),
            ("a/../../b", "../b"),
        ] {
            assert_eq!(clean(path), want, "{path}");
        }
    }

    #[test]
    fn a_path_is_after_its_directory_in_any_case() {
        for (path, want) in [
            ("C:/Site/a", Some("/a")),
            ("c:/SITE", Some("")),
            ("C:/Sites", Some("s")),
            ("C:/Si", None),
            ("D:/Site/a", None),
        ] {
            assert_eq!(after("C:/site", path), want, "{path}");
        }
    }

    #[test]
    fn a_slash_at_the_end_is_of_a_name_or_of_a_root() {
        for (path, want) in [
            ("a", ("a", false)),
            ("a//", ("a", true)),
            ("C:/a/", ("C:/a", true)),
            ("C:/", ("C:/", false)),
            ("/", ("/", false)),
            ("//host/share/", ("//host/share/", false)),
        ] {
            assert_eq!(trimmed(path), want);
        }
    }

    #[test]
    fn names_are_read_as_windows_reads_them() {
        let read = |path: &str| {
            let all = path.split('/').map(|name| name.as_bytes().to_vec());
            let all = names(all.collect())?;
            Some(String::from_utf8(all.join(&b'/')).unwrap())
        };
        for (path, want) in [
            ("a/b", "a/b"),
            ("a/../b", "b"),
            ("a/..", "."),
            ("a/../../b", "../b"),
            ("../../b", "../../b"),
            ("a./b. .", "a/b"),
            ("a/...", "a"),
            ("console/com10/nul1", "console/com10/nul1"),
        ] {
            assert_eq!(read(path).as_deref(), Some(want), "{path}");
        }
        for path in [
            "C:", "C:a", "a:stream", "a/nul", "NUL.txt", "con .a", "COM1", "lpt9.", "com¹",
            "a/conin$",
        ] {
            assert_eq!(read(path), None, "{path}");
        }
    }
}
