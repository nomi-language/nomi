//! What stands for what a Unix system has and a WASI host has not. A program
//! there reaches only the directories that its runtime gives it.

use std::collections::BTreeMap;
use std::fs::DirBuilder;
use std::os::fd::AsRawFd;
use std::sync::Mutex;

use nomi_num::Int;
use rustix::fs::fstat;

use super::posix::moment;
use super::{Disk, Named};
use crate::files::beneath::Stop;
use crate::files::memory::{hold, Held};
use crate::files::{Kind, Lock};
use crate::io_error::{Did, IoError};
use crate::streams::locked;

pub(in crate::files) use super::posix::{
    after, clean, current_dir, id, info, is_rooted, join, kind, make_dirs, make_private_dir, names,
    permissions, read_at, slashed, sync, temp_dir, write_at, Entered, Errno, Place, Stat,
};
pub(super) use std::os::wasi::ffi::{OsStrExt, OsStringExt};

const TARGET: &str = "wasip1/wasm";

/// A directory is made with the mode that the host gives it.
pub(super) fn builder(_: u32) -> DirBuilder {
    DirBuilder::new()
}

pub(super) fn usage(disk: &Disk, path: &str) -> Did<[u64; 3]> {
    disk.opened(path)?;
    Err(IoError::Unsupported {
        operation: "fs.disk_usage".into(),
        target: TARGET.into(),
    })
}

pub(super) fn times(info: &Stat) -> [Int; 3] {
    [info.st_mtim, info.st_atim, info.st_ctim].map(|x| moment(x.tv_sec, x.tv_nsec.into()))
}

/// No file has permissions. These stand for them.
pub(super) fn mode(info: &Stat) -> i64 {
    match kind(info) {
        Kind::Directory => 0o700,
        _ => 0o600,
    }
}

pub(super) fn owner(_: &Stat) -> Option<(u64, u64)> {
    None
}

/// It changes nothing of a file that is there.
pub(super) fn chmod(place: &Place, _: u32) -> Result<(), Stop> {
    place.stat(true).map(drop)
}

pub(super) const OWNERLESS: Option<&str> = Some(TARGET);

pub(super) fn chown(_: &Place, _: (u32, u32), _: bool) -> Result<(), Stop> {
    Ok(())
}

pub(super) fn owner_name(_: u32, _: bool) -> Option<String> {
    None
}

/// `dir`, or the first of `/tmp` and the working directory that the program
/// can reach.
pub(super) fn reached(dir: String) -> Did<String> {
    let is_reached = |x: &String| std::fs::metadata(x).is_ok_and(|x| x.is_dir());
    let here = std::env::current_dir().unwrap_or_default();
    let here = here.to_string_lossy().into_owned();
    let mut all = [dir, "/tmp".to_owned(), here].into_iter();
    all.find(is_reached).ok_or(IoError::Unsupported {
        operation: "fs.make_temp_dir".into(),
        target: "wasip1/wasm with no preopened directory (TMPDIR, /tmp or the working directory)"
            .into(),
    })
}

/// Every lock of the program, by the device and the number of the file it is
/// on. The host has none, so nothing outside of the program sees one.
static LOCKS: Mutex<BTreeMap<(u64, u64), Vec<Held>>> = Mutex::new(BTreeMap::new());

pub(super) fn lock(named: &Named, lock: Lock, start: i64, length: i64) -> Did<bool> {
    let info = named.did("lock", fstat(&named.file).map_err(Into::into))?;
    let mut all = locked(&LOCKS);
    let file = all.entry((info.st_dev, info.st_ino)).or_default();
    let handle = named.file.as_raw_fd() as usize;
    Ok(hold(file, handle, lock, start, length))
}

impl Drop for Named {
    fn drop(&mut self) {
        let handle = self.file.as_raw_fd() as usize;
        locked(&LOCKS).retain(|_, file| {
            hold(file, handle, Lock::None, 0, 0);
            !file.is_empty()
        });
    }
}
