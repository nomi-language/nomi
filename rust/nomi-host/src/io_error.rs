//! `io.Error`: how a file, a stream or another program's stream fails.

use std::borrow::Cow;
use std::io::{Error, ErrorKind};

use nomi_rt::{Halt, Str, Value};

use crate::value::{Answer, Arg, Enum, Tried};
use crate::Reply;

const ERROR: Enum = Enum {
    name: "io.Error",
    variants: &[
        ("NotFound", &["path"]),
        ("AlreadyExists", &["path"]),
        ("PermissionDenied", &["path"]),
        ("NotADirectory", &["path"]),
        ("IsADirectory", &["path"]),
        ("DirectoryNotEmpty", &["path"]),
        ("InvalidPath", &["path", "reason"]),
        ("InvalidText", &["path", "offset"]),
        ("Corrupt", &["path", "reason"]),
        ("Truncated", &["path"]),
        ("NoSpace", &["path"]),
        ("ReadOnly", &["path"]),
        ("TooManyOpen", &[]),
        ("Closed", &[]),
        ("BrokenPipe", &[]),
        ("Reset", &["path"]),
        ("TimedOut", &[]),
        ("Unsupported", &["operation", "target"]),
        ("Other", &["operation", "path", "code"]),
    ],
};

/// A variant that says no more than a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum At {
    NotFound,
    AlreadyExists,
    PermissionDenied,
    NotADirectory,
    IsADirectory,
    DirectoryNotEmpty,
    Truncated,
    NoSpace,
    ReadOnly,
    Reset,
}

/// A variant that says no more than its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bare {
    TooManyOpen,
    Closed,
    BrokenPipe,
    TimedOut,
}

#[derive(Clone, Debug)]
pub(crate) enum IoError {
    At(At, Str),
    Bare(Bare),
    InvalidPath {
        path: Str,
        reason: &'static str,
    },
    /// What it holds is not what it is to hold.
    Corrupt {
        path: Str,
        reason: Str,
    },
    /// Where the first octet that is not UTF-8 stands.
    InvalidText {
        path: Str,
        offset: usize,
    },
    Unsupported {
        operation: Cow<'static, str>,
        target: Cow<'static, str>,
    },
    /// The code is the operating system's name for what went wrong.
    Other {
        operation: &'static str,
        path: Str,
        code: Str,
    },
    /// One the program made.
    Made(Value),
    /// No error of the program's: why the run cannot go on.
    Halt(Halt),
}

pub(crate) type Did<T> = Result<T, IoError>;

pub(crate) const CLOSED: IoError = IoError::Bare(Bare::Closed);

impl IoError {
    pub(crate) fn at(kind: At, path: &str) -> IoError {
        IoError::At(kind, path.into())
    }

    pub(crate) fn other(operation: &'static str, path: &str, code: &str) -> IoError {
        IoError::Other {
            operation,
            path: path.into(),
            code: code.into(),
        }
    }

    /// What the operating system's `error` is, of an operation on `path`.
    pub(crate) fn of(operation: &'static str, path: &str, error: &Error) -> IoError {
        let at = |kind| IoError::at(kind, path);
        // These two have no kind of their own.
        if error.raw_os_error().is_some_and(|x| TOO_MANY.contains(&x)) {
            return IoError::Bare(Bare::TooManyOpen);
        }
        match error.kind() {
            // What `connection.rs` answers of one that the program closed.
            ErrorKind::NotConnected if error.raw_os_error().is_none() => CLOSED,
            ErrorKind::IsADirectory => at(At::IsADirectory),
            ErrorKind::NotADirectory => at(At::NotADirectory),
            ErrorKind::DirectoryNotEmpty => at(At::DirectoryNotEmpty),
            ErrorKind::StorageFull => at(At::NoSpace),
            ErrorKind::ReadOnlyFilesystem => at(At::ReadOnly),
            ErrorKind::BrokenPipe => IoError::Bare(Bare::BrokenPipe),
            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => at(At::Reset),
            ErrorKind::TimedOut => IoError::Bare(Bare::TimedOut),
            ErrorKind::NotFound => at(At::NotFound),
            ErrorKind::AlreadyExists => at(At::AlreadyExists),
            ErrorKind::PermissionDenied => at(At::PermissionDenied),
            ErrorKind::UnexpectedEof => at(At::Truncated),
            // What `http1.rs` answers of one, whose text says why.
            ErrorKind::InvalidData => IoError::Corrupt {
                path: path.into(),
                reason: error.to_string().into(),
            },
            _ => IoError::other(operation, path, &code_name(error)),
        }
    }

    /// Ends a function that answers no error of a program's.
    pub(crate) fn halt<T>(self) -> Result<T, Halt> {
        let error = self.value()?;
        Err(Halt::malformed(format!(
            "an error nobody asked for: {error:?}"
        )))
    }

    pub(crate) fn is(&self, kind: At) -> bool {
        matches!(self, IoError::At(of, _) if *of == kind)
    }

    /// The text of it where a function answers a text of what went wrong.
    pub(crate) fn says(self) -> Result<String, Halt> {
        let value = self.value()?;
        let field = |name| {
            let field = value.as_variant()?.field_named(name)?;
            <&str>::read(field)
        };
        let [operation, path] = ["operation", "path"].map(|name| field(name).unwrap_or_default());
        Ok(format!("io.Error {operation} {path}"))
    }

    /// The program's value of it, or why it is none.
    pub(crate) fn value(self) -> Result<Value, Halt> {
        Ok(match self {
            IoError::At(kind, path) => ERROR.make(&format!("{kind:?}"), vec![Value::String(path)]),
            IoError::Bare(kind) => ERROR.make(&format!("{kind:?}"), Vec::new()),
            IoError::InvalidPath { path, reason } => {
                ERROR.make("InvalidPath", vec![Value::String(path), reason.answer()])
            }
            IoError::Corrupt { path, reason } => {
                ERROR.make("Corrupt", vec![Value::String(path), Value::String(reason)])
            }
            IoError::InvalidText { path, offset } => {
                ERROR.make("InvalidText", vec![Value::String(path), offset.answer()])
            }
            IoError::Unsupported { operation, target } => ERROR.make(
                "Unsupported",
                vec![(&*operation).answer(), (&*target).answer()],
            ),
            IoError::Other {
                operation,
                path,
                code,
            } => {
                let fields = vec![operation.answer(), Value::String(path), Value::String(code)];
                ERROR.make("Other", fields)
            }
            IoError::Made(value) => value,
            IoError::Halt(halt) => return Err(halt),
        })
    }
}

impl From<Halt> for IoError {
    fn from(halt: Halt) -> IoError {
        IoError::Halt(halt)
    }
}

/// The `Result` a program gets of it.
pub(crate) fn settle<T: Answer>(did: Did<T>) -> Result<Value, Halt> {
    let result = match did {
        Ok(value) => Ok(value.answer()),
        Err(error) => Err(error.value()?),
    };
    Ok(Tried(result).answer())
}

pub(crate) fn reply<T: Answer>(did: Did<T>) -> Result<Reply, Halt> {
    settle(did).map(Reply::Value)
}

/// The codes of a process, and of a system, with as many open files as it may
/// have.
const TOO_MANY: [i32; 2] = if WASI {
    [33, 41]
} else if WINDOWS {
    // The second is of sockets.
    [4, 10024]
} else {
    [24, 23]
};

/// The names of the codes that are no other variant. Linux numbers four of
/// them otherwise than macOS and the BSDs do, and WASI each. Windows has codes
/// of its own, and the name of one is what Unix calls the same failure.
const CODES: &[(i32, &str)] = if WASI {
    &OF_WASI
} else if WINDOWS {
    &OF_WINDOWS
} else {
    &OF_UNIX
};

const OF_UNIX: [(i32, &str); 14] = [
    (3, "ESRCH"),
    (4, "EINTR"),
    (5, "EIO"),
    (6, "ENXIO"),
    (9, "EBADF"),
    (if LINUX { 11 } else { 35 }, "EAGAIN"),
    (16, "EBUSY"),
    (18, "EXDEV"),
    (22, "EINVAL"),
    (27, "EFBIG"),
    (31, "EMLINK"),
    (if LINUX { 36 } else { 63 }, "ENAMETOOLONG"),
    (if LINUX { 40 } else { 62 }, "ELOOP"),
    (if LINUX { 95 } else { 45 }, "ENOTSUP"),
];

const OF_WASI: [(i32, &str); 14] = [
    (71, "ESRCH"),
    (27, "EINTR"),
    (29, "EIO"),
    (60, "ENXIO"),
    (8, "EBADF"),
    (6, "EAGAIN"),
    (10, "EBUSY"),
    (75, "EXDEV"),
    (28, "EINVAL"),
    (22, "EFBIG"),
    (34, "EMLINK"),
    (37, "ENAMETOOLONG"),
    (32, "ELOOP"),
    (58, "ENOTSUP"),
];

const OF_WINDOWS: [(i32, &str); 18] = [
    (6, "EBADF"),
    (17, "EXDEV"),
    (23, "EIO"),
    // Another program has the file open and does not share it.
    (32, "EBUSY"),
    // Another handle has a lock on what is read or written.
    (33, "EBUSY"),
    (50, "ENOTSUP"),
    (87, "EINVAL"),
    // A name that no file can have, such as `a?`.
    (123, "EINVAL"),
    (131, "EINVAL"),
    (161, "EINVAL"),
    (170, "EBUSY"),
    (206, "ENAMETOOLONG"),
    (223, "EFBIG"),
    (1117, "EIO"),
    (1142, "EMLINK"),
    (1921, "ELOOP"),
    // What is no link is read as one.
    (4390, "EINVAL"),
    (10004, "EINTR"),
];

const WASI: bool = cfg!(target_os = "wasi");
const LINUX: bool = cfg!(target_os = "linux");
const WINDOWS: bool = cfg!(windows);

/// What Unix calls the failure.
pub(crate) fn code_name(error: &Error) -> String {
    let Some(code) = error.raw_os_error() else {
        return "unknown".to_owned();
    };
    let named = CODES.iter().find(|&&(number, _)| number == code);
    named.map_or_else(|| format!("errno {code}"), |(_, name)| (*name).to_owned())
}

/// The octets as text, or `InvalidText`.
pub(crate) fn text(path: &str, octets: Vec<u8>) -> Did<String> {
    String::from_utf8(octets).map_err(|error| IoError::InvalidText {
        path: path.into(),
        offset: error.utf8_error().valid_up_to(),
    })
}

/// A `Result` of a program's function, whose error is an `io.Error`.
pub(crate) fn answered(answer: &Value) -> Result<Did<&Value>, Halt> {
    let wrong = || Halt::malformed(format!("a stream's function answered {answer:?}"));
    let result = answer.as_variant().ok_or_else(wrong)?;
    let payload = result.payload().ok_or_else(wrong)?;
    Ok(match result.variant_of(nomi_rt::RESULT) {
        Some("Ok") => Ok(payload),
        Some("Err") => Err(IoError::Made(payload.clone())),
        _ => return Err(wrong()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_the_variant_or_the_name_go_gives_it() {
        let of = |code| {
            let error = IoError::of("open", "a", &Error::from_raw_os_error(code));
            format!("{:?}", error.value().unwrap())
        };
        let kinds: &[(i32, &str)] = match WINDOWS {
            true => &[
                (2, "NotFound"),
                (3, "NotFound"),
                (5, "PermissionDenied"),
                (80, "AlreadyExists"),
                (183, "AlreadyExists"),
                (112, "NoSpace"),
                (19, "ReadOnly"),
                (145, "DirectoryNotEmpty"),
                (267, "NotADirectory"),
                (336, "IsADirectory"),
            ],
            false => &[
                (2, "NotFound"),
                (1, "PermissionDenied"),
                (20, "NotADirectory"),
            ],
        };
        for &(code, kind) in kinds {
            assert_eq!(of(code), of_kind(kind), "{code}");
        }
        let named = |code| match IoError::of("open", "a", &Error::from_raw_os_error(code)) {
            IoError::Other { code, .. } => code.to_string(),
            other => format!("{other:?}"),
        };
        for &(code, name) in CODES {
            assert_eq!(named(code), name);
        }
        assert_eq!(named(9999), "errno 9999");
        assert_eq!(named(TOO_MANY[0]), "Bare(TooManyOpen)");
        if WINDOWS {
            assert_eq!(named(109), "Bare(BrokenPipe)");
            assert_eq!(named(232), "Bare(BrokenPipe)");
        }
    }

    fn of_kind(kind: &str) -> String {
        format!("{:?}", ERROR.make(kind, vec!["a".answer()]))
    }
}
