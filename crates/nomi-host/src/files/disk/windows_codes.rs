//! What a failure of Windows at a path says, as Unix would say it. Windows
//! often answers one code for many reasons, and what is at the path and above
//! it tells them apart.

use std::io::Error;

/// Codes of Windows, each named as the one of Unix that says the same.
pub(super) const NOENT: i32 = 2;
pub(super) const ACCESS: i32 = 5;
pub(super) const INVAL: i32 = 87;
pub(super) const EXIST: i32 = 183;
pub(super) const NAMETOOLONG: i32 = 206;
pub(super) const NOTDIR: i32 = 267;
pub(super) const ISDIR: i32 = 336;
pub(super) const LOOP: i32 = 1921;

/// What Windows says of a path that has a name no file can have.
const INVALID_NAME: i32 = 123;
const BAD_PATHNAME: i32 = 161;
/// What making a symlink fails with for a user who may make none.
const PRIVILEGE_NOT_HELD: i32 = 1314;

/// How long a name of a file can be, in units of UTF-16.
const LONGEST_NAME: usize = 255;

/// The nearest thing above a path, where its links lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Above {
    Directory,
    /// What is no directory.
    File,
    /// A link that leads back to itself.
    Loop,
}

/// What is at a path. None of these follows a link at the path itself but
/// `is_directory`.
pub(super) trait Look {
    fn above(&self) -> Above;
    fn is_there(&self) -> bool;
    fn is_directory(&self) -> bool;
}

/// What an operation was to do at the path that it failed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// Reach what is there.
    Reach,
    /// Open the file that is there, or make one.
    Write,
    /// Make something that is not there yet.
    Make,
}

/// The code that says why `act` at `path` failed with `code`.
pub(super) fn meant(code: i32, path: &str, act: Act, look: &impl Look) -> i32 {
    if code == NOENT {
        // Windows found all that is above it.
        return code;
    }
    match look.above() {
        Above::File => return NOTDIR,
        Above::Loop => return LOOP,
        Above::Directory => {}
    }
    match code {
        // Windows looks for more than whether the name is free, and can fail
        // before it knows.
        _ if act == Act::Make && look.is_there() => EXIST,
        ACCESS if act == Act::Write && look.is_directory() => ISDIR,
        INVAL | INVALID_NAME | BAD_PATHNAME if has_long_name(path) => NAMETOOLONG,
        PRIVILEGE_NOT_HELD => ACCESS,
        _ => code,
    }
}

/// `error` with the code that `meant` gives for its own.
pub(super) fn said(error: Error, path: &str, act: Act, look: &impl Look) -> Error {
    let Some(code) = error.raw_os_error() else {
        return error;
    };
    match meant(code, path, act, look) {
        same if same == code => error,
        other => Error::from_raw_os_error(other),
    }
}

fn has_long_name(path: &str) -> bool {
    let mut names = path.split(['/', '\\']);
    names.any(|name| name.encode_utf16().count() > LONGEST_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is at the path of a test.
    #[derive(Clone, Copy)]
    enum There {
        Nothing,
        File,
        Directory,
        /// A link, whatever it leads to.
        Link,
        /// What is above the path is a file.
        BelowFile,
        /// What is above the path is a link to itself.
        BelowLoop,
    }

    impl Look for There {
        fn above(&self) -> Above {
            match self {
                There::BelowFile => Above::File,
                There::BelowLoop => Above::Loop,
                _ => Above::Directory,
            }
        }

        fn is_there(&self) -> bool {
            matches!(self, There::File | There::Directory | There::Link)
        }

        fn is_directory(&self) -> bool {
            matches!(self, There::Directory)
        }
    }

    #[test]
    fn a_failure_is_known_from_what_is_there() {
        use Act::{Make, Reach, Write};
        use There::{BelowFile, BelowLoop, Directory, File, Link, Nothing};

        const PATH_NOT_FOUND: i32 = 3;
        const IN_USE: i32 = 32;
        for (code, act, there, want) in [
            // What is below a file is missing to Windows, or has a bad path.
            (PATH_NOT_FOUND, Reach, BelowFile, NOTDIR),
            (PATH_NOT_FOUND, Make, BelowFile, NOTDIR),
            (INVAL, Make, BelowFile, NOTDIR),
            (BAD_PATHNAME, Make, BelowFile, NOTDIR),
            (PATH_NOT_FOUND, Reach, Nothing, PATH_NOT_FOUND),
            (NOENT, Reach, Nothing, NOENT),
            // What Windows says of the names in a directory that is a link to
            // itself, and of anything below it.
            (NOTDIR, Reach, BelowLoop, LOOP),
            (LOOP, Make, BelowLoop, LOOP),
            // A name that is taken, whatever else is wrong.
            (ACCESS, Make, Directory, EXIST),
            (ACCESS, Make, File, EXIST),
            (PRIVILEGE_NOT_HELD, Make, Directory, EXIST),
            (EXIST, Make, File, EXIST),
            (EXIST, Make, Link, EXIST),
            (ACCESS, Make, Link, EXIST),
            // A link that the user may not make where nothing is.
            (PRIVILEGE_NOT_HELD, Make, Nothing, ACCESS),
            (ACCESS, Make, Nothing, ACCESS),
            // A directory is not written, and a file may be read-only.
            (ACCESS, Write, Directory, ISDIR),
            (ACCESS, Write, File, ACCESS),
            (ACCESS, Reach, Directory, ACCESS),
            (IN_USE, Reach, File, IN_USE),
            (INVALID_NAME, Reach, Nothing, INVALID_NAME),
        ] {
            let got = meant(code, "a/b", act, &there);
            assert_eq!(got, want, "{code}, {act:?}");
        }
    }

    #[test]
    fn a_name_that_is_too_long_says_so() {
        for (name, length, is_long) in [
            ("n", 300, true),
            ("n", 256, true),
            ("n", 255, false),
            // Two units of UTF-16, and four octets.
            ("\u{1f600}", 127, false),
            ("\u{1f600}", 128, true),
        ] {
            let name = name.repeat(length);
            for path in [name.clone(), format!("d/{name}/a"), format!(r"C:\d\{name}")] {
                for code in [INVAL, INVALID_NAME, BAD_PATHNAME] {
                    let want = if is_long { NAMETOOLONG } else { code };
                    assert_eq!(meant(code, &path, Act::Reach, &There::Nothing), want);
                }
            }
        }
        let long = format!("{}/a", "n/".repeat(300));
        let got = meant(INVALID_NAME, &long, Act::Reach, &There::Nothing);
        assert_eq!(got, INVALID_NAME);
    }

    #[test]
    fn an_error_that_is_no_code_stays() {
        let error = said(Error::other("why"), "a", Act::Make, &There::File);
        assert_eq!(error.to_string(), "why");
        let error = Error::from_raw_os_error(ACCESS);
        let error = said(error, "a", Act::Make, &There::File);
        assert_eq!(error.raw_os_error(), Some(EXIST));
    }
}
