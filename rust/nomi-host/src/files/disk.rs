//! The operating system's file system (internal/stdio/osfs.go), over
//! `std::fs`.
//!
//! A lock is one of the open file, which no other handle of the program has
//! and which goes when it is closed (`F_OFD_SETLK`). No crate has that call for
//! macOS, so there a lock is on the whole of a file (`flock`, whose locks keep
//! out the others), and one on a part of it is unsupported. So is a directory
//! that a path cannot lead out of (`openat`).

use std::fs::{self, DirBuilder, Metadata, OpenOptions};
use std::io::{Error, ErrorKind, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{
    chown, lchown, symlink, DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt,
};

use nix::unistd::{Gid, Group, Uid, User};
use nomi_num::Int;
use nomi_rt::{Halt, Str};
use rustix::fs::{utimensat, AtFlags, Timespec, Timestamps, CWD, UTIME_OMIT};

use super::{parent_of, Access, Backend, Info, Kind, Lock, Opened, WriteMode};
use crate::io_error::{At, Did, IoError};
use crate::path::join;
use crate::random;
use crate::streams::Input;
use crate::writers::Sink;

type File = std::fs::File;

const FILE_MODE: u32 = 0o644;
const DIR_MODE: u32 = 0o755;

/// The operating system's own numbers, of which `std` names none.
const NOT_A_DIRECTORY: i32 = 20;
const INVALID: i32 = 22;
const NOT_ALLOWED: i32 = 13;

/// The octets of a file's file system, those free, and those free to a user
/// who is not root (internal/stdio/statfs_unix.go).
fn usage(file: &File) -> rustix::io::Result<[u64; 3]> {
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
}

/// Makes the open file's lock on some octets this one, unless another's is in
/// the way.
#[cfg(target_os = "linux")]
fn set_lock(file: &File, lock: Lock, start: i64, length: i64) -> Result<std::io::Result<()>, Halt> {
    use nix::fcntl::{fcntl, FcntlArg};
    use nix::libc;

    let kind = match lock {
        Lock::None => libc::F_UNLCK,
        Lock::Shared => libc::F_RDLCK,
        Lock::Exclusive => libc::F_WRLCK,
    };
    let wanted = libc::flock {
        l_type: kind as _,
        l_whence: libc::SEEK_SET as _,
        l_start: start as _,
        l_len: length as _,
        l_pid: 0,
    };
    let set = fcntl(file, FcntlArg::F_OFD_SETLK(&wanted));
    Ok(set.map(drop).map_err(Error::from))
}

#[cfg(not(target_os = "linux"))]
fn set_lock(file: &File, lock: Lock, start: i64, length: i64) -> Result<std::io::Result<()>, Halt> {
    use rustix::fs::{flock, FlockOperation};

    if (start, length) != (0, 0) {
        return Err(Halt::unsupported("a lock on a part of a file of the disk"));
    }
    let wanted = match lock {
        Lock::None => FlockOperation::NonBlockingUnlock,
        Lock::Shared => FlockOperation::NonBlockingLockShared,
        Lock::Exclusive => FlockOperation::NonBlockingLockExclusive,
    };
    Ok(flock(file, wanted).map_err(Error::from))
}

pub(crate) struct Disk {
    /// The directory a relative path is under, or `None` for the process's
    /// working directory.
    pub(crate) cwd: Option<String>,
}

fn missing(error: &Error) -> bool {
    error.kind() == ErrorKind::NotFound
}

fn kind_of(file: fs::FileType) -> Kind {
    match file {
        file if file.is_file() => Kind::File,
        file if file.is_dir() => Kind::Directory,
        file if file.is_symlink() => Kind::Symlink,
        _ => Kind::Other,
    }
}

/// Nanoseconds since 1970.
fn moment(seconds: i64, nanos: i64) -> Int {
    &(&Int::from(seconds) * &Int::from(1_000_000_000_i64)) + &Int::from(nanos)
}

/// When a file was made. Go does not ask Linux for it.
#[cfg(target_os = "macos")]
fn created(info: &Metadata) -> Option<Int> {
    use std::os::macos::fs::MetadataExt;
    match (info.st_birthtime(), info.st_birthtime_nsec()) {
        (0, 0) => None,
        (seconds, nanos) => Some(moment(seconds, nanos)),
    }
}

#[cfg(not(target_os = "macos"))]
fn created(_: &Metadata) -> Option<Int> {
    None
}

/// Both of macOS's and Linux's `remove`: a file's, or an empty directory's.
fn remove(path: &str) -> std::io::Result<()> {
    let Err(file) = fs::remove_file(path) else {
        return Ok(());
    };
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        // It is no directory, so the file's error is what went wrong.
        Err(error) if error.raw_os_error() == Some(NOT_A_DIRECTORY) => Err(file),
        Err(error) => Err(error),
    }
}

/// Go does not rename over a directory, even an empty one.
fn rename(from: &str, to: &str) -> std::io::Result<()> {
    if let Ok(there) = fs::symlink_metadata(to) {
        let here = fs::symlink_metadata(from)?;
        let same = (here.dev(), here.ino()) == (there.dev(), there.ino());
        if there.is_dir() && (from == to || !same) {
            return Err(ErrorKind::AlreadyExists.into());
        }
    }
    fs::rename(from, to)
}

impl Disk {
    fn native(&self, path: &str) -> String {
        match &self.cwd {
            // As written: a `..` after a link leaves the directory it leads to.
            Some(cwd) if !path.is_empty() && !path.starts_with('/') => format!("{cwd}/{path}"),
            _ => path.to_owned(),
        }
    }

    /// What went wrong at a path. Something above it has to be no directory
    /// for that to be why.
    fn failure(&self, operation: &'static str, path: &str, error: &Error) -> IoError {
        let failure = IoError::of(operation, path, error);
        match failure.is(At::NotADirectory) && !self.not_a_directory(path) {
            true => IoError::at(At::NotFound, path),
            false => failure,
        }
    }

    /// Whether the first thing that is at a path or above it is no directory.
    fn not_a_directory(&self, path: &str) -> bool {
        let mut at = Some(path.trim_end_matches('/')).filter(|at| !at.is_empty());
        while let Some(path) = at {
            match fs::metadata(self.native(path)) {
                Ok(info) => return !info.is_dir(),
                Err(error) if !missing(&error) => return true,
                Err(_) => at = parent_of(path).filter(|&above| above != path),
            }
        }
        false
    }

    /// As `failure`, of making something at a path: what is missing is the
    /// directory above it.
    fn making(&self, operation: &'static str, path: &str, error: &Error) -> IoError {
        let failure = self.failure(operation, path, error);
        let above = parent_of(path).filter(|_| failure.is(At::NotFound));
        let absent = |above: &&str| {
            let looked = fs::metadata(self.native(above));
            looked.is_err_and(|error| missing(&error))
        };
        match above.filter(absent) {
            Some(above) => IoError::at(At::NotFound, above),
            None => failure,
        }
    }

    fn opened(&self, path: &str) -> Did<File> {
        let file = File::open(self.native(path));
        file.map_err(|error| self.failure("open", path, &error))
    }

    /// Opens a file that takes the place of the one at `path` when it is
    /// closed. It keeps that one's permissions.
    fn beside(&self, path: &str) -> Did<Beside> {
        let native = self.native(path);
        let mut mode = FILE_MODE;
        if let Ok(info) = fs::metadata(&native) {
            if info.is_dir() {
                return Err(IoError::at(At::IsADirectory, path));
            }
            mode = info.mode() & 0o777;
        }
        let (dir, base) = native.split_at(native.rfind('/').map_or(0, |at| at + 1));
        let mut tries = 0;
        loop {
            let name = u64::from_le_bytes(random::drawn()?);
            let temporary = join(vec![dir, &format!(".{base}.tmp-{name:x}")]);
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true).mode(0o600);
            match options.open(&temporary) {
                Ok(file) => {
                    return Ok(Beside {
                        file: Named::of(path, file),
                        mode,
                        temporary: Some(temporary),
                        native,
                    })
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists && tries < 100 => tries += 1,
                Err(error) => return Err(self.making("open", path, &error)),
            }
        }
    }
}

/// An open file, and the path that an error of it names.
struct Named {
    name: Str,
    file: File,
}

impl Named {
    fn of(name: &str, file: File) -> Named {
        Named {
            name: name.into(),
            file,
        }
    }

    fn did<T>(&self, operation: &'static str, done: std::io::Result<T>) -> Did<T> {
        done.map_err(|error| IoError::of(operation, &self.name, &error))
    }
}

impl Input for File {}

impl Sink for Named {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        let done = self.file.write_all(octets);
        self.did("write", done)
    }

    /// It is closed when it is dropped, which tells of no failure.
    fn commit(&mut self) -> Did<()> {
        Ok(())
    }
}

/// `WriteMode.ReplaceAtomically`.
struct Beside {
    file: Named,
    mode: u32,
    /// Where it is, until it has the other's place.
    temporary: Option<String>,
    native: String,
}

impl Sink for Beside {
    fn write(&mut self, now: i64, octets: &[u8]) -> Did<()> {
        self.file.write(now, octets)
    }

    fn commit(&mut self) -> Did<()> {
        let Some(temporary) = &self.temporary else {
            return Ok(());
        };
        let file = &self.file;
        file.did("sync", file.file.sync_all())?;
        let mode = fs::Permissions::from_mode(self.mode);
        file.did("chmod", fs::set_permissions(temporary, mode))?;
        file.did("rename", rename(temporary, &self.native))?;
        self.temporary = None;
        Ok(())
    }

    fn abort(&mut self) {
        if let Some(temporary) = self.temporary.take() {
            // There is nobody to tell.
            let _ = fs::remove_file(temporary);
        }
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        self.abort();
    }
}

impl Opened for Named {
    fn read_at(&mut self, at: u64, max: usize) -> Did<Vec<u8>> {
        let mut octets = vec![0; max];
        let mut read = 0;
        while read < max {
            match self.file.read_at(&mut octets[read..], at + read as u64) {
                Ok(0) => break,
                Ok(count) => read += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                // What was read before it is answered.
                Err(_) if read > 0 => break,
                Err(error) => return self.did("read", Err(error)),
            }
        }
        octets.truncate(read);
        Ok(octets)
    }

    fn write_at(&mut self, _: i64, at: u64, octets: &[u8]) -> Did<()> {
        self.did("write", self.file.write_all_at(octets, at))
    }

    fn truncate(&mut self, _: i64, size: u64) -> Did<()> {
        self.did("truncate", self.file.set_len(size))
    }

    fn size(&mut self) -> Did<u64> {
        self.did("stat", self.file.metadata().map(|info| info.len()))
    }

    /// On macOS both wait for the drive to write its cache, where Go's
    /// `sync_data` does not.
    fn sync(&mut self, data_only: bool) -> Did<()> {
        let done = match data_only {
            true => self.file.sync_data(),
            false => self.file.sync_all(),
        };
        self.did("sync", done)
    }

    fn lock(&mut self, lock: Lock, start: i64, length: i64) -> Did<bool> {
        loop {
            return match set_lock(&self.file, lock, start, length)? {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(false),
                // What some systems say of a lock another handle has.
                Err(error) if error.raw_os_error() == Some(NOT_ALLOWED) => Ok(false),
                failed => self.did("lock", failed.map(|()| false)),
            };
        }
    }

    fn close(&mut self) -> Did<()> {
        Ok(())
    }
}

impl Backend for Disk {
    fn open(&self, path: &str) -> Did<Box<dyn Input>> {
        let file = self.opened(path)?;
        if file.metadata().is_ok_and(|info| info.is_dir()) {
            return Err(IoError::at(At::IsADirectory, path));
        }
        Ok(Box::new(file))
    }

    fn create(&self, path: &str, mode: WriteMode) -> Did<Box<dyn Sink>> {
        let mut options = OpenOptions::new();
        options.mode(FILE_MODE);
        match mode {
            WriteMode::ReplaceAtomically => return Ok(Box::new(self.beside(path)?)),
            WriteMode::Replace => options.write(true).create(true).truncate(true),
            WriteMode::Append => options.append(true).create(true),
            WriteMode::New => options.write(true).create_new(true),
        };
        let file = options.open(self.native(path));
        let file = file.map_err(|error| self.making("open", path, &error))?;
        Ok(Box::new(Named::of(path, file)))
    }

    fn open_file(&self, path: &str, access: Access) -> Did<Box<dyn Opened>> {
        let mut options = OpenOptions::new();
        options.read(true).mode(FILE_MODE);
        options.write(access != Access::Read);
        options.create(access == Access::Create);
        let file = options
            .open(self.native(path))
            .map_err(|error| match access {
                Access::Create => self.making("open", path, &error),
                _ => self.failure("open", path, &error),
            })?;
        if file.metadata().is_ok_and(|info| info.is_dir()) {
            return Err(IoError::at(At::IsADirectory, path));
        }
        Ok(Box::new(Named::of(path, file)))
    }

    fn sync_dir(&self, path: &str) -> Did<()> {
        let dir = Named::of(path, self.opened(path)?);
        let info = dir.file.metadata();
        let info = info.map_err(|error| self.failure("stat", path, &error))?;
        if !info.is_dir() {
            return Err(IoError::at(At::NotADirectory, path));
        }
        dir.did("sync", dir.file.sync_all())
    }

    fn list(&self, path: &str) -> Did<Vec<(Vec<u8>, Kind)>> {
        let read = || {
            let entries = fs::read_dir(self.native(path))?;
            entries
                .map(|entry| {
                    let entry = entry?;
                    let kind = kind_of(entry.file_type()?);
                    Ok((entry.file_name().into_vec(), kind))
                })
                .collect::<std::io::Result<Vec<_>>>()
        };
        let mut entries = read().map_err(|error| self.failure("open", path, &error))?;
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    }

    fn create_dir(&self, path: &str, parents: bool) -> Did<()> {
        let native = self.native(path);
        let mut builder = DirBuilder::new();
        builder.mode(DIR_MODE);
        if !parents {
            let made = builder.create(native);
            return made.map_err(|error| self.making("mkdir", path, &error));
        }
        if fs::metadata(&native).is_ok_and(|info| !info.is_dir()) {
            return Err(IoError::at(At::NotADirectory, path));
        }
        let made = builder.recursive(true).create(native);
        made.map_err(|error| self.failure("mkdir", path, &error))
    }

    fn remove(&self, path: &str) -> Did<()> {
        remove(&self.native(path)).map_err(|error| self.failure("remove", path, &error))
    }

    fn remove_all(&self, path: &str) -> Did<()> {
        let native = self.native(path);
        if native == "." || native.ends_with("/.") {
            let error = Error::from_raw_os_error(INVALID);
            return Err(IoError::of("RemoveAll", path, &error));
        }
        let is_dir = || fs::symlink_metadata(&native).is_ok_and(|info| info.is_dir());
        let removed = match remove(&native) {
            Err(error) if !missing(&error) && is_dir() => fs::remove_dir_all(&native),
            removed => removed,
        };
        match removed {
            Err(error) if !missing(&error) => Err(self.failure("unlinkat", path, &error)),
            _ => Ok(()),
        }
    }

    fn rename(&self, from: &str, to: &str) -> Did<()> {
        let [source, target] = [from, to].map(|path| self.native(path));
        fs::symlink_metadata(&source).map_err(|error| self.failure("lstat", from, &error))?;
        rename(&source, &target).map_err(|error| self.making("rename", to, &error))
    }

    fn info(&self, path: &str, follow: bool) -> Did<Info> {
        let native = self.native(path);
        let info = match follow {
            true => fs::metadata(native).map_err(|error| self.failure("stat", path, &error)),
            false => {
                fs::symlink_metadata(native).map_err(|error| self.failure("lstat", path, &error))
            }
        }?;
        // macOS numbers a device with 32 bits.
        let device = match cfg!(target_os = "macos") {
            true => info.dev() & u64::from(u32::MAX),
            false => info.dev(),
        };
        Ok(Info {
            kind: kind_of(info.file_type()),
            size: info.len(),
            mode: (info.mode() & 0o7777).into(),
            modified: moment(info.mtime(), info.mtime_nsec()),
            accessed: Some(moment(info.atime(), info.atime_nsec())),
            changed: Some(moment(info.ctime(), info.ctime_nsec())),
            created: created(&info),
            links: Some(info.nlink()),
            id: Some((device, info.ino())),
            owner: Some((info.uid().into(), info.gid().into())),
        })
    }

    fn symlink(&self, path: &str, target: &str) -> Did<()> {
        let made = symlink(target, self.native(path));
        made.map_err(|error| self.making("symlink", path, &error))
    }

    fn read_link(&self, path: &str) -> Did<String> {
        let target = fs::read_link(self.native(path));
        let target = target.map_err(|error| self.failure("readlink", path, &error))?;
        said(target.into_os_string().into_vec())
    }

    fn set_mode(&self, path: &str, mode: u32) -> Did<()> {
        let done = fs::set_permissions(self.native(path), fs::Permissions::from_mode(mode));
        done.map_err(|error| self.failure("chmod", path, &error))
    }

    fn set_times(&self, path: &str, modified: Option<i64>, accessed: Option<i64>) -> Did<()> {
        let time = |at: Option<i64>| {
            const SECOND: i64 = 1_000_000_000;
            // A time that is not given stays what it is.
            let left = Timespec {
                tv_sec: 0,
                tv_nsec: UTIME_OMIT,
            };
            at.map_or(left, |at| Timespec {
                tv_sec: at.div_euclid(SECOND),
                tv_nsec: at.rem_euclid(SECOND) as _,
            })
        };
        let times = Timestamps {
            last_access: time(accessed),
            last_modification: time(modified),
        };
        let done = utimensat(CWD, self.native(path), &times, AtFlags::empty());
        done.map_err(|error| self.failure("chtimes", path, &error.into()))
    }

    fn link(&self, path: &str, target: &str) -> Did<()> {
        let [name, file] = [path, target].map(|path| self.native(path));
        let info = fs::symlink_metadata(&file);
        let info = info.map_err(|error| self.failure("lstat", target, &error))?;
        if info.is_dir() {
            return Err(IoError::at(At::PermissionDenied, target));
        }
        let made = fs::hard_link(file, name);
        made.map_err(|error| self.making("link", path, &error))
    }

    fn set_owner(&self, path: &str, owner: (u32, u32), follow: bool) -> Did<()> {
        let (native, user, group) = (self.native(path), Some(owner.0), Some(owner.1));
        let (operation, done) = match follow {
            true => ("chown", chown(native, user, group)),
            false => ("lchown", lchown(native, user, group)),
        };
        done.map_err(|error| self.failure(operation, path, &error))
    }

    fn disk_usage(&self, path: &str) -> Did<[u64; 3]> {
        let usage = usage(&self.opened(path)?);
        usage.map_err(|error| IoError::of("statfs", path, &Error::from(error)))
    }

    fn owner_name(&self, id: u32, group: bool) -> Did<Option<String>> {
        // One that cannot be looked up has no name.
        Ok(match group {
            true => Group::from_gid(Gid::from_raw(id))
                .ok()
                .flatten()
                .map(|group| group.name),
            false => User::from_uid(Uid::from_raw(id))
                .ok()
                .flatten()
                .map(|user| user.name),
        })
    }

    fn within(&self, _: &str) -> Did<Box<dyn Backend>> {
        Err(Halt::unsupported("a directory of the disk that no path leads out of").into())
    }

    fn temp_dir(&self) -> Did<String> {
        let dir = std::env::var_os("TMPDIR").filter(|dir| !dir.is_empty());
        dir.map_or_else(|| Ok("/tmp".to_owned()), |dir| said(dir.into_vec()))
    }

    fn make_temp_dir(&self) -> Did<String> {
        let base = self.temp_dir()?;
        let slash = if base.ends_with('/') { "" } else { "/" };
        let mut tries = 0;
        loop {
            let name = u32::from_le_bytes(random::drawn()?);
            let path = format!("{base}{slash}nomi-{name}");
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists && tries < 10_000 => {
                    tries += 1;
                }
                Err(error) => return Err(self.failure("mkdir", &base, &error)),
            }
        }
    }

    fn current_dir(&self) -> Did<String> {
        if let Some(cwd) = &self.cwd {
            return Ok(cwd.clone());
        }
        // `$PWD` keeps the symlinks a shell went through.
        let shell = std::env::var_os("PWD").filter(|dir| dir.as_bytes().starts_with(b"/"));
        let same = |dir: &std::ffi::OsString| {
            let [Ok(here), Ok(there)] = [".".as_ref(), dir.as_os_str()].map(fs::metadata) else {
                return false;
            };
            (here.dev(), here.ino()) == (there.dev(), there.ino())
        };
        let dir = match shell.filter(same) {
            Some(dir) => Ok(dir),
            None => std::env::current_dir().map(std::path::PathBuf::into_os_string),
        };
        said(
            dir.map_err(|error| self.failure("getwd", ".", &error))?
                .into_vec(),
        )
    }
}

/// A path the operating system answered, as the text a program gets.
fn said(path: Vec<u8>) -> Did<String> {
    String::from_utf8(path).map_err(|_| Halt::unsupported("a path that is not UTF-8").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_system_has_the_size_that_df_prints() {
        let disk = Disk { cwd: None };
        let found = disk.disk_usage("/").ok();
        let [total, free, available] = found.expect("a size");
        assert!(
            total >= free && free >= available,
            "{total} {free} {available}"
        );
        let df = std::process::Command::new("df").args(["-Pk", "/"]).output();
        let df = String::from_utf8(df.unwrap().stdout).unwrap();
        let blocks = df
            .lines()
            .nth(1)
            .and_then(|line| line.split_whitespace().nth(1));
        assert_eq!(blocks, Some(&*(total / 1024).to_string()), "{df}");
    }

    #[test]
    fn a_lock_on_a_whole_file_keeps_out_another_handle() {
        let name = format!("nomi-lock-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, "text").unwrap();
        let open = || {
            let file = OpenOptions::new().read(true).write(true).open(&path);
            file.unwrap()
        };
        let (one, other) = (open(), open());
        let takes = |file: &File, lock| set_lock(file, lock, 0, 0).unwrap().is_ok();
        assert!(takes(&one, Lock::Shared) && takes(&other, Lock::Shared));
        assert!(!takes(&one, Lock::Exclusive));
        assert!(takes(&other, Lock::None) && takes(&one, Lock::Exclusive));
        assert!(!takes(&other, Lock::Shared));
        // A lock goes with its handle. A program that another test starts at
        // that moment shares the handle until it runs.
        drop(one);
        let goes = || {
            std::thread::sleep(std::time::Duration::from_millis(1));
            takes(&other, Lock::Exclusive)
        };
        assert!((0..5000).any(|_| goes()));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_file_that_may_not_be_opened_has_its_times_set() {
        use std::os::unix::fs::PermissionsExt;
        let name = format!("nomi-times-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, "text").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
        let before = fs::metadata(&path).unwrap().accessed().unwrap();
        let disk = Disk { cwd: None };
        let set = disk.set_times(path.to_str().unwrap(), Some(-1), None);
        assert!(set.is_ok());
        let info = fs::metadata(&path).unwrap();
        assert_eq!((info.mtime(), info.mtime_nsec()), (-1, 999_999_999));
        assert_eq!(info.accessed().unwrap(), before);
        fs::remove_file(&path).unwrap();
    }
}
