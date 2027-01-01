//! What a Unix system has that a WASI host has not: modes, owners, locks and
//! how full a disk is. The rest is `posix`.

use std::fs::DirBuilder;
use std::io::Error;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::os::fd::AsFd;
use std::os::unix::fs::DirBuilderExt;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use nix::libc;
use nix::sys::stat::{fchmodat, FchmodatFlags};
use nix::unistd::{Gid, Group, Uid, User};
use nomi_num::Int;
use rustix::fs::{chownat, AtFlags};

use super::posix::{done, moment};
use super::{Disk, Named};
use crate::files::beneath::Stop;
#[cfg(target_os = "macos")]
use crate::files::ofd::set_lock;
use crate::files::Lock;
use crate::io_error::{Did, IoError};

pub(in crate::files) use super::posix::{
    after, clean, current_dir, id, info, is_rooted, join, kind, make_dirs, make_private_dir, names,
    permissions, read_at, slashed, sync, temp_dir, write_at, Entered, Errno, Place, Stat,
};
pub(super) use std::os::unix::ffi::{OsStrExt, OsStringExt};

/// The octets of a file's file system, those free, and those free to a user who
/// is not root.
pub(super) fn usage(disk: &Disk, path: &str) -> Did<[u64; 3]> {
    let file = &disk.opened(path)?;
    let usage = || {
        // The blocks of macOS's `fstatvfs` are numbers of 32 bits.
        #[cfg(target_os = "linux")]
        let is = rustix::fs::fstatvfs(file)?;
        #[cfg(target_os = "linux")]
        let size = is.f_frsize;
        #[cfg(not(target_os = "linux"))]
        let is = rustix::fs::fstatfs(file)?;
        #[cfg(not(target_os = "linux"))]
        let size = u64::from(is.f_bsize);
        Ok([is.f_blocks, is.f_bfree, is.f_bavail].map(|blocks| blocks.wrapping_mul(size)))
    };
    usage().map_err(|error: rustix::io::Errno| IoError::of("statfs", path, &error.into()))
}

/// When a file was modified, when it was read and when it was changed.
pub(super) fn times(info: &Stat) -> [Int; 3] {
    [
        moment(info.st_mtime as _, info.st_mtime_nsec as _),
        moment(info.st_atime as _, info.st_atime_nsec as _),
        moment(info.st_ctime as _, info.st_ctime_nsec as _),
    ]
}

/// The permissions of a file.
pub(super) fn mode(info: &Stat) -> i64 {
    (info.st_mode & 0o7777).into()
}

/// The user and the group that own a file.
pub(super) fn owner(info: &Stat) -> Option<(u64, u64)> {
    Some((info.st_uid.into(), info.st_gid.into()))
}

pub(super) fn chmod(place: &Place, mode: u32) -> Result<(), Stop> {
    let mode = nix::sys::stat::Mode::from_bits_truncate(mode as _);
    let follow = match place.followed()?.is_empty() {
        true => FchmodatFlags::FollowSymlink,
        false => FchmodatFlags::NoFollowSymlink,
    };
    // `rustix` has no call on Linux that leaves a link alone.
    fchmodat(place.dir, place.name, mode, follow).map_err(|error| Error::from(error).into())
}

/// Where a file has no owner, which is no system here.
pub(super) const OWNERLESS: Option<&str> = None;

pub(super) fn chown(place: &Place, owner: (u32, u32), follow: bool) -> Result<(), Stop> {
    // The last number is none, and leaves the owner as it is.
    let given = |id: &u32| *id != u32::MAX;
    let user = Some(owner.0).filter(given).map(rustix::fs::Uid::from_raw);
    let group = Some(owner.1).filter(given).map(rustix::fs::Gid::from_raw);
    let flags = match follow {
        true => place.followed()?,
        false => AtFlags::SYMLINK_NOFOLLOW,
    };
    done(|| chownat(place.dir, place.name, user, group, flags))
}

/// The name of a user, or of a group. One that cannot be looked up has none.
pub(super) fn owner_name(id: u32, group: bool) -> Option<String> {
    match group {
        true => Group::from_gid(Gid::from_raw(id)).ok()?.map(|x| x.name),
        false => User::from_uid(Uid::from_raw(id)).ok()?.map(|x| x.name),
    }
}

/// Makes directories that have this mode.
pub(super) fn builder(mode: u32) -> DirBuilder {
    let mut builder = DirBuilder::new();
    builder.mode(mode);
    builder
}

/// The directory that temporary ones are made in, when it is known to be
/// there.
pub(super) fn reached(dir: String) -> Did<String> {
    Ok(dir)
}

/// What `F_OFD_SETLK` is given to make a lock on some octets this one. A
/// `length` of 0 is every octet from `start` on.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn flock(lock: Lock, start: i64, length: i64) -> libc::flock {
    let kind = match lock {
        Lock::None => libc::F_UNLCK,
        Lock::Shared => libc::F_RDLCK,
        Lock::Exclusive => libc::F_WRLCK,
    };
    libc::flock {
        l_type: kind as _,
        l_whence: libc::SEEK_SET as _,
        l_start: start as _,
        l_len: length as _,
        l_pid: 0,
    }
}

#[cfg(target_os = "linux")]
fn set_lock(file: impl AsFd, lock: Lock, start: i64, length: i64) -> std::io::Result<()> {
    use nix::fcntl::{fcntl, FcntlArg};

    let set = fcntl(file, FcntlArg::F_OFD_SETLK(&flock(lock, start, length)));
    set.map(drop).map_err(Error::from)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn lock(named: &Named, lock: Lock, start: i64, length: i64) -> Did<bool> {
    use std::io::ErrorKind;

    use rustix::io::Errno;

    loop {
        return match set_lock(named.file.as_fd(), lock, start, length) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(false),
            // What some systems say of a lock another handle has.
            Err(error) if Errno::from_io_error(&error) == Some(Errno::ACCESS) => Ok(false),
            failed => named.did("lock", failed.map(|()| false)),
        };
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn lock(_: &Named, _: Lock, _: i64, _: i64) -> Did<bool> {
    Err(IoError::Unsupported {
        operation: "File.lock".into(),
        target: std::env::consts::OS.into(),
    })
}
