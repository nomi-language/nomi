//! The locks macOS keeps for an open file description (`F_OFD_SETLK`). `nix`
//! and `rustix` have the call for other systems alone, so this module makes it.
//! It and `system/task.rs` are the two places in the workspace with `unsafe`
//! code.

use std::io::{Error, Result};
use std::os::fd::{AsRawFd, BorrowedFd};

use nix::libc;

use super::{disk::flock, Lock};

/// Makes the open file's lock on some octets this one. It does not wait for
/// another's that is in the way, which is `EAGAIN`.
pub(super) fn set_lock(file: BorrowedFd, lock: Lock, start: i64, length: i64) -> Result<()> {
    let wanted = flock(lock, start, length);
    // SAFETY: `file` is borrowed, so its descriptor is open until the call
    // returns. The argument that F_OFD_SETLK takes is a pointer to a `flock`.
    // `wanted` is one, with every field set, and lives until the end of this
    // function. The kernel reads it during the call and keeps no pointer to it.
    let done = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_SETLK, &raw const wanted) };
    match done {
        -1 => Err(Error::last_os_error()),
        _ => Ok(()),
    }
}
