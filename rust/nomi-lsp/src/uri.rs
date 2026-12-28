//! `file:` URIs, which is how the protocol names a file.

use std::fmt::Write;
use std::path::{Path, PathBuf};

const SCHEME: &str = "file://";

/// The file that `uri` names, or None for a URI of another scheme.
pub fn path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix(SCHEME)?;
    let path = unescaped(rest);
    Some(
        match cfg!(windows) {
            true => windows_path(&path),
            false => path,
        }
        .into(),
    )
}

/// The URI of the file at `path`, a path from the root of its file system.
pub fn of(path: &Path) -> String {
    let path = path.to_string_lossy();
    let path = match cfg!(windows) {
        true => format!("/{}", path.replace('\\', "/")),
        false => path.into_owned(),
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

/// `/c:/x` as `C:\x`.
fn windows_path(path: &str) -> String {
    let path = path.strip_prefix('/').unwrap_or(path);
    let (drive, rest) = path.split_at_checked(1).unwrap_or(("", path));
    format!("{}{}", drive.to_uppercase(), rest.replace('/', "\\"))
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
    fn a_drive() {
        assert_eq!(windows_path("/c:/Users/a.nomi"), "C:\\Users\\a.nomi");
    }
}
