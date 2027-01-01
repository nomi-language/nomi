//! A module in WebAssembly starts no program, so there is none to ask of.

use std::process::ExitStatus;

use super::Sent;

pub(super) use std::process::Child as Process;

pub(super) fn ending(status: ExitStatus) -> [i64; 2] {
    [0, status.code().unwrap_or(-1).into()]
}

pub(super) fn sends(_: &str, _: bool) -> bool {
    false
}

pub(super) fn send(_: Option<&mut Process>, _: u32, _: &str, _: bool) -> Sent {
    Ok(Ok(()))
}
