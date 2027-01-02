//! `file:` URIs, which is how the protocol names a file.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use nomi_project::files::slashed;
use nomi_text::path::has_drive;

const SCHEME: &str = "file://";

/// The file that `uri` names, or None for a URI of another scheme.
pub fn path(uri: &str) -> Option<PathBuf> {
    let path = unescaped(uri.strip_prefix(SCHEME)?);
    Some(match cfg!(windows) {
        true => windows_path(&path).into(),
        false => path.into(),
    })
}

/// The URI of the file at `path`, a path from the root of its file system.
pub fn of(path: &Path) -> String {
    let path = slashed(path);
    let path = match cfg!(windows) {
        true => after_scheme(&path),
        false => path,
    };
    let mut out = String::from(SCHEME);
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => out.push(byte.into()),
            b'/' | b'-' | b'.' | b'_' | b'~' | b':' | b'@' | b'+' | b',' | b'=' => {
                out.push(byte.into())
            }
            _ => _ = write!(out, "%{byte:02X}"),
        }
    }
    out
}

/// `text` with each `%` and two hexadecimal digits as the byte they stand
/// for. Any other `%` stands for itself.
fn unescaped(text: &str) -> String {
    let digit = |x: Option<&u8>| x.and_then(|&x| char::from(x).to_digit(16));
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let escape = digit(bytes.get(at + 1)).zip(digit(bytes.get(at + 2)));
        match escape.filter(|_| byte == b'%') {
            Some((high, low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            None => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `path` with its drive as a capital, when it starts with one: an editor
/// writes the same file with either.
fn with_drive(path: &str) -> Option<String> {
    has_drive(path).then(|| path[..1].to_ascii_uppercase() + &path[1..])
}

/// What is after the scheme for `path`, a path of Windows with `/` between its
/// names: `/C:/x` for `c:/x`, and `host/share/x` for `//host/share/x`.
fn after_scheme(path: &str) -> String {
    match (with_drive(path), path.strip_prefix("//")) {
        (Some(path), _) => format!("/{path}"),
        (None, Some(on_host)) => on_host.to_string(),
        (None, None) => path.to_string(),
    }
}

/// The path of Windows that `rest`, what is after the scheme, names: the
/// inverse of [`after_scheme`].
fn windows_path(rest: &str) -> String {
    let rest = rest.replace('\\', "/");
    let rest = rest
        .strip_prefix("localhost/")
        .map_or(rest.clone(), |x| format!("/{x}"));
    let path = match (
        with_drive(rest.strip_prefix('/').unwrap_or(&rest)),
        rest.starts_with('/'),
    ) {
        (Some(path), _) => path,
        (None, true) => rest,
        (None, false) => format!("//{rest}"),
    };
    path.replace('/', "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(windows))]
    fn a_uri_and_its_path() {
        for (uri, name) in [
            ("file:///a/b.nomi", "/a/b.nomi"),
            ("file:///my%20game/%C3%A9.nomi", "/my game/é.nomi"),
            ("file:///100%25/a.nomi", "/100%/a.nomi"),
        ] {
            assert_eq!(path(uri).as_deref(), Some(Path::new(name)));
            assert_eq!(of(Path::new(name)), uri);
        }
        // What a client that escapes nothing sends.
        let loose = path("file:///my game/50%/a.nomi");
        assert_eq!(loose.as_deref(), Some(Path::new("/my game/50%/a.nomi")));
        assert_eq!(path("untitled:Untitled-1"), None);
    }

    #[test]
    fn a_path_of_windows() {
        for (rest, name) in [
            ("/C:/Users/a.nomi", r"C:\Users\a.nomi"),
            ("/C:/", r"C:\"),
            ("host/share/a.nomi", r"\\host\share\a.nomi"),
            ("/a/b.nomi", r"\a\b.nomi"),
        ] {
            assert_eq!(windows_path(rest), name);
            assert_eq!(after_scheme(&nomi_text::path::slashed(name)), rest);
        }
        // What editors send besides.
        for rest in [
            "/c:/a.nomi",
            "c:/a.nomi",
            r"C:\a.nomi",
            "localhost/c:/a.nomi",
        ] {
            assert_eq!(windows_path(rest), r"C:\a.nomi");
        }
        assert_eq!(after_scheme("c:/a.nomi"), "/C:/a.nomi");
        let whole = nomi_text::path::slashed(r"\\?\C:\a.nomi");
        assert_eq!(after_scheme(&whole), "/C:/a.nomi");
    }
}
