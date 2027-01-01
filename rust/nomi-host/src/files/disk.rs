//! The operating system's file system: the whole of it, or what is under a
//! directory that no path leads out of ([`Root`]).
//!
//! An operation is one call of the operating system at a [`Place`], which
//! [`Disk::at`] finds for both.
//!
//! A lock is one of the open file, which no other handle of the program has
//! and which goes when it is closed (`F_OFD_SETLK`). `nix` makes that call on
//! Linux and `ofd` on macOS. A program on a WASI host keeps its own, and
//! another system has none, as with Go. `system` has what is of one kind of
//! system alone.

use std::fs::DirBuilder;
use std::io::{ErrorKind, Write};

use nomi_num::Int;
use nomi_rt::{Halt, Shared, Str};
use rustix::fs::{
    linkat, readlinkat, renameat, symlinkat, utimensat, AtFlags, Dir, FileType, Mode, OFlags, Stat,
    Timespec, Timestamps, UTIME_OMIT,
};
use rustix::io::{pread, pwrite, retry_on_intr, Errno};

use super::beneath::{entries, file_type, Fault, Place, Root, Slash, Stop};
use super::{
    escapes, parent_of, Access, Backend, Info, Kind, Lock, Opened, WriteMode, NO_TEMP_DIR,
};
use crate::io_error::{At, Did, IoError};
use crate::path::{clean, join};
use crate::random;
use crate::streams::Input;
use crate::writers::Sink;

#[cfg(target_os = "macos")]
pub(super) use system::flock;
use system::{DirBuilderExt, OsStrExt, OsStringExt};

#[cfg_attr(unix, path = "disk/unix.rs")]
#[cfg_attr(target_os = "wasi", path = "disk/wasi.rs")]
mod system;

type File = std::fs::File;

const FILE_MODE: Mode = Mode::from_raw_mode(0o644);
const DIR_MODE: Mode = Mode::from_raw_mode(0o755);

/// What an error calls an operation: of the whole disk, and under a directory.
type Word = [&'static str; 2];

const OPEN: Word = ["open", "openat"];
const READ_DIR: Word = ["readdirent", "readdirent"];
const STAT: Word = ["stat", "statat"];
const LSTAT: Word = ["lstat", "statat"];
const MKDIR: Word = ["mkdir", "mkdirat"];
const REMOVE: Word = ["remove", "removeat"];
const REMOVE_ALL: Word = ["unlinkat", "RemoveAll"];
const RENAME: Word = ["rename", "renameat"];
const SYMLINK: Word = ["symlink", "symlinkat"];
const READLINK: Word = ["readlink", "readlinkat"];
const CHMOD: Word = ["chmod", "chmodat"];
const CHTIMES: Word = ["chtimes", "chtimesat"];
const LINK: Word = ["link", "linkat"];
const CHOWN: Word = ["chown", "chownat"];
const LCHOWN: Word = ["lchown", "lchownat"];

#[derive(Clone)]
pub(crate) enum Disk {
    /// All of it. A relative path is under this directory, or under the
    /// process's working directory.
    Whole(Option<String>),
    Under(Shared<Root>),
}

fn kind_of(file: FileType) -> Kind {
    match file {
        FileType::RegularFile => Kind::File,
        FileType::Directory => Kind::Directory,
        FileType::Symlink => Kind::Symlink,
        _ => Kind::Other,
    }
}

fn is_dir(info: &Stat) -> bool {
    file_type(info) == FileType::Directory
}

/// Nanoseconds since 1970.
fn moment(seconds: i64, nanos: i64) -> Int {
    &(&Int::from(seconds) * &Int::from(1_000_000_000_i64)) + &Int::from(nanos)
}

/// When a file was made. Go does not ask Linux for it.
#[cfg(target_os = "macos")]
fn created(info: &Stat) -> Option<Int> {
    match (info.st_birthtime, info.st_birthtime_nsec) {
        (0, 0) => None,
        (seconds, nanos) => Some(moment(seconds, nanos)),
    }
}

#[cfg(not(target_os = "macos"))]
fn created(_: &Stat) -> Option<Int> {
    None
}

/// What a system call answers, as an operation at a place does.
fn done<T>(call: impl FnMut() -> rustix::io::Result<T>) -> Result<T, Stop> {
    Ok(retry_on_intr(call)?)
}

/// Why `from` was not moved to `to`, when a system says `error`. A directory
/// moved over a file inside it goes into itself, which is what Linux says, and
/// the file is no directory, which is what macOS says. Both say the second of a
/// file that is elsewhere, so a program gets that one.
fn unmoved(error: Errno, from: &Place, to: &Place) -> Errno {
    let in_the_way = || match to.stat(false) {
        Ok(info) => !is_dir(&info),
        Err(Stop::Fault(Fault::Os(error))) => error.kind() == ErrorKind::NotADirectory,
        Err(_) => false,
    };
    let mut names = from.name.split(|&octet| octet == b'/');
    let last = names.rfind(|name| !name.is_empty());
    // macOS says the same of a `.`, which may not be moved anywhere.
    let may_move = !matches!(last, Some(b"." | b".."));
    let is_directory = || from.stat(false).is_ok_and(|info| is_dir(&info));
    match error == Errno::INVAL && may_move && is_directory() && in_the_way() {
        true => Errno::NOTDIR,
        false => error,
    }
}

impl Disk {
    /// A path as `at` takes it. An absolute one that is not under the
    /// directory leads out of it.
    fn native(&self, path: &str) -> Did<String> {
        match self {
            // As written: a `..` after a link leaves the directory it leads to.
            Disk::Whole(Some(cwd)) if !path.is_empty() && !path.starts_with('/') => {
                Ok(format!("{cwd}/{path}"))
            }
            Disk::Under(root) if path.starts_with('/') => {
                let whole = clean(path);
                match whole.strip_prefix(root.path.trim_end_matches('/')) {
                    Some("" | "/") => Ok(".".to_owned()),
                    Some(rest) if rest.starts_with('/') => Ok(rest[1..].to_owned()),
                    _ => Err(escapes(path)),
                }
            }
            _ => Ok(path.to_owned()),
        }
    }

    /// Does `act` at the place that a native path names.
    fn at<T>(
        &self,
        native: &str,
        slash: Slash,
        mut act: impl FnMut(&Place) -> Result<T, Stop>,
    ) -> Result<T, Fault> {
        match self {
            Disk::Under(root) => root.at(native, slash, act),
            Disk::Whole(_) => act(&Place::whole(native)).map_err(|stop| match stop {
                Stop::Fault(fault) => fault,
                // The operating system follows a link of the whole disk.
                Stop::Link(_) => Errno::LOOP.into(),
            }),
        }
    }

    fn stat(&self, native: &str, follow: bool) -> Result<Stat, Fault> {
        self.at(native, Slash::Directory, |place| place.stat(follow))
    }

    fn open_as(&self, native: &str, flags: OFlags, mode: Mode) -> Result<File, Fault> {
        self.at(native, Slash::Directory, |place| place.open(flags, mode))
    }

    fn remove_at(&self, native: &str) -> Result<(), Fault> {
        self.at(native, Slash::Directory, |place| Ok(place.remove()?))
    }

    fn chmod(&self, native: &str, mode: u32) -> Result<(), Fault> {
        self.at(native, Slash::Directory, |place| system::chmod(place, mode))
    }

    /// Go does not rename over a directory, even an empty one.
    fn rename_at(&self, from: &str, to: &str) -> Result<(), Fault> {
        self.at(from, Slash::Directory, |from| {
            let renamed = self.at(to, Slash::DirectoryToBe, |to| {
                if to.slash && !is_dir(&from.stat(false)?) {
                    return Err(Errno::NOTDIR.into());
                }
                if let Some(there) = to.stat(false).ok().filter(is_dir) {
                    let here = from.stat(false)?;
                    let same = (here.st_dev, here.st_ino) == (there.st_dev, there.st_ino);
                    if from.name == to.name || !same {
                        return Err(Errno::EXIST.into());
                    }
                }
                let moved = retry_on_intr(|| renameat(from.dir, from.name, to.dir, to.name));
                Ok(moved.map_err(|error| unmoved(error, from, to))?)
            });
            Ok(renamed?)
        })
    }

    /// What a fault of an operation on a path is.
    fn plain(&self, word: Word, path: &str, fault: &Fault) -> IoError {
        let [whole, under] = word;
        match (fault, self) {
            (Fault::Escapes, _) => escapes(path),
            (Fault::Step(step, error), _) => IoError::of(step, path, error),
            (Fault::Os(error), Disk::Whole(_)) => IoError::of(whole, path, error),
            (Fault::Os(error), Disk::Under(_)) => IoError::of(under, path, error),
        }
    }

    /// As `plain`, but that something above the path, or at it, has to be no
    /// directory for that to be why. Linux says that a file to be made is a
    /// directory when a slash ends its path, whatever is there.
    fn failure(&self, word: Word, path: &str, fault: &Fault) -> IoError {
        let failure = self.plain(word, path, fault);
        let there = || self.stat(&self.native(path).ok()?, true).ok();
        let is_slash = failure.is(At::IsADirectory)
            && path.ends_with('/')
            && !there().is_some_and(|info| is_dir(&info));
        if !is_slash && !failure.is(At::NotADirectory) {
            return failure;
        }
        let why = match self.not_a_directory(path) {
            true => At::NotADirectory,
            false => At::NotFound,
        };
        IoError::at(why, path)
    }

    /// Whether the first thing that is at a path or above it is no directory.
    fn not_a_directory(&self, path: &str) -> bool {
        let mut at = Some(path.trim_end_matches('/')).filter(|at| !at.is_empty());
        while let Some(path) = at {
            let Ok(native) = self.native(path) else {
                return true;
            };
            match self.stat(&native, true) {
                Ok(info) => return !is_dir(&info),
                Err(fault) if !fault.is_missing() => return true,
                Err(_) => at = parent_of(path).filter(|&above| above != path),
            }
        }
        false
    }

    /// As `failure`, of making something at a path: what is missing is the
    /// directory above it.
    fn making(&self, word: Word, path: &str, fault: &Fault) -> IoError {
        let failure = self.failure(word, path, fault);
        let above = parent_of(path).filter(|_| failure.is(At::NotFound));
        let absent = |above: &&str| {
            let looked = self.native(above).map(|above| self.stat(&above, true));
            matches!(looked, Ok(Err(fault)) if fault.is_missing())
        };
        match above.filter(absent) {
            Some(above) => IoError::at(At::NotFound, above),
            None => failure,
        }
    }

    fn opened(&self, path: &str) -> Did<File> {
        let file = self.open_as(&self.native(path)?, OFlags::RDONLY, Mode::empty());
        file.map_err(|fault| self.failure(OPEN, path, &fault))
    }

    /// Opens a file that takes the place of the one at `path` when it is
    /// closed. It keeps that one's permissions.
    // A mode is a `u32` already but on macOS, where it is a `u16`.
    #[allow(clippy::useless_conversion)]
    fn beside(&self, path: &str) -> Did<Beside> {
        let native = self.native(path)?;
        let mut mode = FILE_MODE.as_raw_mode().into();
        if let Ok(info) = self.stat(&native, true) {
            if is_dir(&info) {
                return Err(IoError::at(At::IsADirectory, path));
            }
            mode = u32::from(info.st_mode) & 0o777;
        }
        let (dir, base) = native.split_at(native.rfind('/').map_or(0, |at| at + 1));
        let flags = OFlags::RDWR | OFlags::CREATE | OFlags::EXCL;
        let taken =
            |fault: &Fault| matches!(fault, Fault::Os(e) if e.kind() == ErrorKind::AlreadyExists);
        let mut tries = 0;
        loop {
            let name = u64::from_le_bytes(random::drawn()?);
            let temporary = join(vec![dir, &format!(".{base}.tmp-{name:x}")]);
            match self.open_as(&temporary, flags, Mode::from_raw_mode(0o600)) {
                Ok(file) => {
                    return Ok(Beside {
                        disk: self.clone(),
                        file: Named::of(path, file),
                        mode,
                        temporary: Some(temporary),
                        native,
                    })
                }
                Err(fault) if taken(&fault) && tries < 100 => tries += 1,
                Err(fault) => return Err(self.making(OPEN, path, &fault)),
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
    disk: Disk,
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
        let (disk, file) = (&self.disk, &self.file);
        file.did("sync", file.file.sync_all())?;
        let set = disk.chmod(temporary, self.mode);
        set.map_err(|fault| disk.plain(CHMOD, &file.name, &fault.unsaid()))?;
        let renamed = disk.rename_at(temporary, &self.native);
        renamed.map_err(|fault| disk.plain(RENAME, &file.name, &fault.unsaid()))?;
        self.temporary = None;
        Ok(())
    }

    fn abort(&mut self) {
        if let Some(temporary) = self.temporary.take() {
            // There is nobody to tell.
            let _ = self.disk.remove_at(&temporary);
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
            match pread(&self.file, &mut octets[read..], at + read as u64) {
                Ok(0) => break,
                Ok(count) => read += count,
                Err(Errno::INTR) => {}
                // What was read before it is answered.
                Err(_) if read > 0 => break,
                Err(error) => return self.did("read", Err(error.into())),
            }
        }
        octets.truncate(read);
        Ok(octets)
    }

    fn write_at(&mut self, _: i64, at: u64, octets: &[u8]) -> Did<()> {
        let mut wrote = 0;
        while wrote < octets.len() {
            match pwrite(&self.file, &octets[wrote..], at + wrote as u64) {
                Ok(0) => return self.did("write", Err(ErrorKind::WriteZero.into())),
                Ok(count) => wrote += count,
                Err(Errno::INTR) => {}
                Err(error) => return self.did("write", Err(error.into())),
            }
        }
        Ok(())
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
        system::lock(self, lock, start, length)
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
        let how = match mode {
            WriteMode::ReplaceAtomically => return Ok(Box::new(self.beside(path)?)),
            WriteMode::Replace => OFlags::TRUNC,
            WriteMode::Append => OFlags::APPEND,
            WriteMode::New => OFlags::EXCL,
        };
        let flags = OFlags::WRONLY | OFlags::CREATE | how;
        let file = self.open_as(&self.native(path)?, flags, FILE_MODE);
        let file = file.map_err(|fault| self.making(OPEN, path, &fault))?;
        Ok(Box::new(Named::of(path, file)))
    }

    fn open_file(&self, path: &str, access: Access) -> Did<Box<dyn Opened>> {
        let flags = match access {
            Access::Read => OFlags::RDONLY,
            Access::ReadWrite => OFlags::RDWR,
            Access::Create => OFlags::RDWR | OFlags::CREATE,
        };
        let file = self.open_as(&self.native(path)?, flags, FILE_MODE);
        let file = file.map_err(|fault| match access {
            Access::Create => self.making(OPEN, path, &fault),
            _ => self.failure(OPEN, path, &fault),
        })?;
        if file.metadata().is_ok_and(|info| info.is_dir()) {
            return Err(IoError::at(At::IsADirectory, path));
        }
        Ok(Box::new(Named::of(path, file)))
    }

    fn sync_dir(&self, path: &str) -> Did<()> {
        let dir = Named::of(path, self.opened(path)?);
        let info = dir.file.metadata();
        let info = info.map_err(|error| IoError::of("stat", path, &error))?;
        if !info.is_dir() {
            return Err(IoError::at(At::NotADirectory, path));
        }
        dir.did("sync", dir.file.sync_all())
    }

    fn list(&self, path: &str) -> Did<Vec<(Vec<u8>, Kind)>> {
        let failed = |word, error: Errno| self.failure(word, path, &error.into());
        let mut dir = Dir::new(self.opened(path)?).map_err(|error| failed(OPEN, error))?;
        let read = entries(&mut dir).map_err(|error| failed(READ_DIR, error))?;
        let entries = read.into_iter().map(|(name, kind)| (name, kind_of(kind)));
        let mut entries: Vec<_> = entries.collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    }

    // A mode is a `u32` already but on macOS, where it is a `u16`.
    #[allow(clippy::useless_conversion)]
    fn create_dir(&self, path: &str, parents: bool) -> Did<()> {
        let native = &self.native(path)?;
        let made = match (self, parents) {
            (Disk::Under(root), true) => root.make_dirs(native, DIR_MODE),
            (Disk::Under(root), false) => root.make_dir(native, DIR_MODE),
            (Disk::Whole(_), false) => {
                let made = Place::whole(native).make_dir(DIR_MODE);
                made.map_err(Fault::from)
            }
            (Disk::Whole(_), true) => {
                if self.stat(native, true).is_ok_and(|info| !is_dir(&info)) {
                    return Err(IoError::at(At::NotADirectory, path));
                }
                let mut builder = DirBuilder::new();
                builder.mode(DIR_MODE.as_raw_mode().into()).recursive(true);
                builder.create(native).map_err(Fault::from)
            }
        };
        made.map_err(|fault| match parents {
            true => self.failure(MKDIR, path, &fault),
            false => self.making(MKDIR, path, &fault),
        })
    }

    fn remove(&self, path: &str) -> Did<()> {
        let removed = self.remove_at(&self.native(path)?);
        removed.map_err(|fault| self.failure(REMOVE, path, &fault))
    }

    fn remove_all(&self, path: &str) -> Did<()> {
        let native = &*self.native(path)?;
        let name = match native.trim_end_matches('/') {
            "" => native,
            name => name,
        };
        // Go looks for the dot before it takes a slash off here, and after it
        // under a directory.
        let last = match self {
            Disk::Whole(_) => native,
            Disk::Under(_) => name,
        };
        if last == "." || last.ends_with("/.") {
            return Err(IoError::of("RemoveAll", path, &Errno::INVAL.into()));
        }
        let tree = || self.at(name, Slash::Directory, |place| Ok(place.remove_all()?));
        let removed = match self {
            Disk::Whole(_) => match self.remove_at(native) {
                Err(fault) if !fault.is_missing() => tree(),
                removed => removed,
            },
            Disk::Under(_) => tree(),
        };
        match removed {
            Err(fault) if !fault.is_missing() => Err(self.failure(REMOVE_ALL, path, &fault)),
            _ => Ok(()),
        }
    }

    fn rename(&self, from: &str, to: &str) -> Did<()> {
        let [source, target] = [self.native(from)?, self.native(to)?];
        let there = self.stat(&source, false);
        there.map_err(|fault| self.failure(LSTAT, from, &fault))?;
        let renamed = self.rename_at(&source, &target);
        renamed.map_err(|fault| self.making(RENAME, to, &fault))
    }

    fn info(&self, path: &str, follow: bool) -> Did<Info> {
        let word = if follow { STAT } else { LSTAT };
        let info = self.stat(&self.native(path)?, follow);
        let info = info.map_err(|fault| self.failure(word, path, &fault))?;
        let device: u64 = info.st_dev as _;
        // macOS numbers a device with 32 bits.
        let device = match cfg!(target_os = "macos") {
            true => device & u64::from(u32::MAX),
            false => device,
        };
        let [modified, accessed, changed] = system::times(&info);
        Ok(Info {
            kind: kind_of(file_type(&info)),
            size: info.st_size.unsigned_abs(),
            mode: system::mode(&info),
            modified,
            accessed: Some(accessed),
            changed: Some(changed),
            created: created(&info),
            links: Some(info.st_nlink as _),
            id: Some((device, info.st_ino)),
            owner: system::owner(&info),
        })
    }

    fn symlink(&self, path: &str, target: &str) -> Did<()> {
        let made = self.at(&self.native(path)?, Slash::Directory, |place| {
            done(|| symlinkat(target, place.dir, place.name))
        });
        made.map_err(|fault| self.making(SYMLINK, path, &fault))
    }

    fn read_link(&self, path: &str) -> Did<String> {
        let target = self.at(&self.native(path)?, Slash::Directory, |place| {
            done(|| readlinkat(place.dir, place.name, Vec::new()))
        });
        let target = target.map_err(|fault| self.failure(READLINK, path, &fault))?;
        said(target.into_bytes())
    }

    fn set_mode(&self, path: &str, mode: u32) -> Did<()> {
        let set = self.chmod(&self.native(path)?, mode);
        set.map_err(|fault| self.failure(CHMOD, path, &fault))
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
        let set = self.at(&self.native(path)?, Slash::Directory, |place| {
            let flags = place.followed()?;
            done(|| utimensat(place.dir, place.name, &times, flags))
        });
        set.map_err(|fault| self.failure(CHTIMES, path, &fault))
    }

    fn link(&self, path: &str, target: &str) -> Did<()> {
        let [name, file] = [self.native(path)?, self.native(target)?];
        let info = self.stat(&file, false);
        let info = info.map_err(|fault| self.failure(LSTAT, target, &fault))?;
        if is_dir(&info) {
            return Err(IoError::at(At::PermissionDenied, target));
        }
        let made = self.at(&file, Slash::Directory, |file| {
            let made = self.at(&name, Slash::Directory, |name| {
                let flags = AtFlags::empty();
                done(|| linkat(file.dir, file.name, name.dir, name.name, flags))
            });
            Ok(made?)
        });
        made.map_err(|fault| self.making(LINK, path, &fault))
    }

    fn set_owner(&self, path: &str, owner: (u32, u32), follow: bool) -> Did<()> {
        if let Some(target) = system::OWNERLESS {
            let operation = if follow {
                "fs.set_owner"
            } else {
                "fs.set_link_owner"
            };
            return Err(IoError::Unsupported { operation, target });
        }
        let set = self.at(&self.native(path)?, Slash::Directory, |place| {
            system::chown(place, owner, follow)
        });
        let word = if follow { CHOWN } else { LCHOWN };
        set.map_err(|fault| self.failure(word, path, &fault))
    }

    fn disk_usage(&self, path: &str) -> Did<[u64; 3]> {
        system::usage(path, &self.opened(path)?)
    }

    fn owner_name(&self, id: u32, group: bool) -> Did<Option<String>> {
        // The lookup reads files that are outside of the directory.
        if let Disk::Under(_) = self {
            return Ok(None);
        }
        Ok(system::owner_name(id, group))
    }

    fn within(&self, path: &str) -> Did<Box<dyn Backend>> {
        let native = self.native(path)?;
        let above = match self {
            Disk::Under(root) => root.path.clone(),
            Disk::Whole(_) if native.starts_with('/') => String::new(),
            Disk::Whole(_) => self.current_dir()?,
        };
        let dir = self.open_as(&native, OFlags::RDONLY, Mode::empty());
        let root = dir.and_then(|dir| Root::of(dir, clean(&format!("{above}/{native}"))));
        let root = root.map_err(|fault| self.failure(OPEN, path, &fault))?;
        Ok(Box::new(Disk::Under(Shared::new(root))))
    }

    fn temp_dir(&self) -> Did<String> {
        let dir = std::env::var_os("TMPDIR").filter(|dir| !dir.is_empty());
        dir.map_or_else(|| Ok("/tmp".to_owned()), |dir| said(dir.into_vec()))
    }

    fn make_temp_dir(&self) -> Did<String> {
        if let Disk::Under(_) = self {
            return Err(NO_TEMP_DIR);
        }
        let base = system::temp_dir(self.temp_dir()?)?;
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
                Err(error) => return Err(self.failure(MKDIR, &base, &error.into())),
            }
        }
    }

    fn current_dir(&self) -> Did<String> {
        match self {
            Disk::Whole(Some(dir)) => return Ok(dir.clone()),
            Disk::Under(root) => return Ok(root.path.clone()),
            Disk::Whole(None) => {}
        }
        // `$PWD` keeps the symlinks a shell went through.
        let shell = std::env::var_os("PWD").filter(|dir| dir.as_bytes().starts_with(b"/"));
        let same = |dir: &std::ffi::OsString| {
            let info = |dir: &[u8]| rustix::fs::stat(dir).map(|x| (x.st_dev, x.st_ino));
            info(b".").is_ok_and(|here| info(dir.as_bytes()) == Ok(here))
        };
        let dir = match shell.filter(same) {
            Some(dir) => Ok(dir),
            None => std::env::current_dir().map(std::path::PathBuf::into_os_string),
        };
        said(
            dir.map_err(|error| IoError::of("getwd", ".", &error))?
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
    use std::fs;

    use super::*;

    /// What Linux says of `open("a/", O_CREAT)` is that it is a directory.
    #[test]
    fn a_slash_after_a_name_makes_no_directory_of_it() {
        let dir = std::env::temp_dir().join(format!("nomi-slash-{}", std::process::id()));
        fs::create_dir_all(dir.join("d")).unwrap();
        fs::write(dir.join("a"), "").unwrap();
        let disk = Disk::Whole(Some(dir.to_str().unwrap().to_owned()));
        for (path, want) in [
            ("a/", At::NotADirectory),
            ("missing/", At::NotFound),
            ("d/missing/", At::NotFound),
            ("d/", At::IsADirectory),
            ("d", At::IsADirectory),
        ] {
            let failure = disk.making(OPEN, path, &Errno::ISDIR.into());
            assert!(failure.is(want), "{path}: {failure:?}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// What Linux says of a directory moved to any path inside it is EINVAL.
    #[test]
    fn a_directory_moved_over_a_file_inside_it_needs_a_directory_there() {
        let base = std::env::temp_dir().join(format!("nomi-into-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("d/c")).unwrap();
        for file in ["a", "d/file", "d/c/file"] {
            fs::write(base.join(file), "").unwrap();
        }
        let whole = Disk::Whole(Some(base.to_str().unwrap().to_owned()));
        whole.symlink("d/nowhere", "missing").ok().unwrap();
        whole.symlink("d/link", "file").ok().unwrap();
        let under = || whole.within(".").ok().unwrap();
        let of = |path: &str| whole.native(path).ok().unwrap();
        for (from, to, said, want) in [
            ("d", "d/file", Errno::NOTDIR, Some(At::NotADirectory)),
            ("d/", "d/file", Errno::NOTDIR, Some(At::NotADirectory)),
            ("d", "d/file/", Errno::NOTDIR, Some(At::NotADirectory)),
            ("d", "d/c/file", Errno::NOTDIR, Some(At::NotADirectory)),
            ("d", "d/link", Errno::NOTDIR, Some(At::NotADirectory)),
            ("d", "d/nowhere", Errno::NOTDIR, Some(At::NotFound)),
            ("d", "d/new", Errno::INVAL, None),
            ("d", "d/c/new", Errno::INVAL, None),
            // What is no directory is not moved into itself.
            ("a", "d/file", Errno::INVAL, None),
        ] {
            let [source, target] = [of(from), of(to)];
            let places = [&source, &target].map(|path| Place::whole(path));
            let got = unmoved(Errno::INVAL, &places[0], &places[1]);
            assert_eq!(got, said, "{from} to {to}");
            if from == "a" {
                continue;
            }
            for moved in [whole.rename(from, to), under().rename(from, to)] {
                let failure = moved.err().unwrap();
                let agrees = match want {
                    Some(want) => failure.is(want),
                    None => matches!(&failure, IoError::Other { code, .. } if &**code == "EINVAL"),
                };
                assert!(agrees, "{from} to {to}: {failure:?}");
            }
        }
        // Each system has a code of its own for this.
        let [dot, file] = [of("."), of("d/file")];
        let got = unmoved(Errno::INVAL, &Place::whole(&dot), &Place::whole(&file));
        assert_eq!(got, Errno::INVAL);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_file_system_has_the_size_that_df_prints() {
        let disk = Disk::Whole(None);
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod locks {
        use std::fs;
        use std::sync::Mutex;

        use super::*;
        use crate::ask::begin;
        use crate::files::{File as Handle, Locking, OpenFile, MILLISECOND};
        use crate::testing::{shown, Caller};
        use crate::Reply;

        /// A file of the disk to lock, which goes with this.
        struct Locked(String);

        impl Locked {
            fn new(name: &str) -> Locked {
                let name = format!("nomi-lock-{name}-{}", std::process::id());
                let path = std::env::temp_dir().join(name);
                fs::write(&path, "text").unwrap();
                Locked(path.to_str().unwrap().to_owned())
            }

            fn open(&self) -> Box<dyn Opened> {
                let disk = Disk::Whole(None);
                disk.open_file(&self.0, Access::ReadWrite).unwrap()
            }
        }

        impl Drop for Locked {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }

        #[test]
        fn a_lock_on_some_octets_keeps_out_another_handle_there_alone() {
            let file = Locked::new("ranges");
            let mut handles = [file.open(), file.open()];
            let far = 1 << 40;
            for (what, handle, lock, start, length, taken) in [
                ("exclusive", 0, Lock::Exclusive, 0, 10, true),
                ("the same octets", 1, Lock::Exclusive, 0, 10, false),
                ("shared on some of them", 1, Lock::Shared, 9, 5, false),
                ("the next ten", 1, Lock::Exclusive, 10, 10, true),
                ("all of them", 0, Lock::Exclusive, 0, 0, false),
                ("past the end", 0, Lock::Exclusive, far, 0, true),
                ("one among those", 1, Lock::Shared, far + 7, 1, false),
                ("shared in place of its own", 0, Lock::Shared, 0, 10, true),
                ("shared beside it", 1, Lock::Shared, 0, 10, true),
                ("exclusive beside shared", 0, Lock::Exclusive, 0, 10, false),
                ("unlock", 1, Lock::None, 0, 10, true),
                ("exclusive again", 0, Lock::Exclusive, 0, 10, true),
                ("unlock some", 0, Lock::None, 0, 5, true),
                ("those", 1, Lock::Exclusive, 0, 5, true),
                ("the others", 1, Lock::Exclusive, 5, 1, false),
            ] {
                let got = handles[handle].lock(lock, start, length).unwrap();
                assert_eq!(got, taken, "{what}");
            }
        }

        #[test]
        fn a_lock_goes_with_its_own_handle_alone() {
            let file = Locked::new("close");
            let (mut one, mut other, unrelated) = (file.open(), file.open(), file.open());
            assert!(one.lock(Lock::Exclusive, 0, 10).unwrap());
            // A lock of the process (`F_SETLK`) would go here.
            drop(unrelated);
            drop(fs::File::open(&file.0).unwrap());
            assert!(!other.lock(Lock::Shared, 5, 1).unwrap());
            drop(one);
            // A program that another test starts at that moment shares the handle
            // until it runs.
            let mut goes = || {
                std::thread::sleep(std::time::Duration::from_millis(1));
                other.lock(Lock::Exclusive, 0, 0).unwrap()
            };
            assert!((0..5000).any(|_| goes()));
        }

        #[test]
        fn a_wait_for_a_lock_ends_at_the_unlock_of_another_thread() {
            let file = Locked::new("wait");
            let (mut one, other) = (file.open(), file.open());
            assert!(one.lock(Lock::Exclusive, 0, 10).unwrap());
            let other = Shared::new(Handle(Mutex::new(Some(OpenFile {
                name: file.0.as_str().into(),
                file: other,
                writable: true,
                at: 0,
            }))));
            let locking = Locking {
                file: other.clone(),
                lock: Lock::Shared,
                start: Int::from(5_i64),
                length: Int::from(10_i64),
                // The caller's clock stands still, so the wait has no end of its own.
                wait: Int::from(1_i64),
                until: None,
                pause: MILLISECOND,
            };
            let mut caller = Caller::default();
            let mut reply = begin(&mut caller, locking).unwrap();
            let mut goes_on = |reply| match reply {
                Reply::Ask(ask) => {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    ask.answer(&mut caller, &nomi_rt::Value::Unit).unwrap()
                }
                done => done,
            };
            for _ in 0..5 {
                reply = goes_on(reply);
                assert!(matches!(reply, Reply::Ask(_)), "the other has the lock");
            }
            let unlock = std::thread::spawn(move || {
                assert!(one.lock(Lock::None, 0, 10).unwrap());
                one
            });
            for _ in 0..5000 {
                reply = goes_on(reply);
            }
            let mut one = unlock.join().unwrap();
            let Reply::Value(got) = reply else {
                panic!("the wait goes on after the unlock");
            };
            assert_eq!(shown(&got), "Ok(true)");
            assert!(!one.lock(Lock::Exclusive, 0, 10).unwrap());
            drop(other);
        }
    }

    #[test]
    fn a_file_that_may_not_be_opened_has_its_times_set() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let name = format!("nomi-times-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, "text").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
        let before = fs::metadata(&path).unwrap().accessed().unwrap();
        let disk = Disk::Whole(None);
        let set = disk.set_times(path.to_str().unwrap(), Some(-1), None);
        assert!(set.is_ok());
        let info = fs::metadata(&path).unwrap();
        assert_eq!((info.mtime(), info.mtime_nsec()), (-1, 999_999_999));
        assert_eq!(info.accessed().unwrap(), before);
        fs::remove_file(&path).unwrap();
    }

    /// What an operation answers of a path that leads out.
    fn refused<T>(did: Did<T>, path: &str) -> bool {
        matches!(did, Err(IoError::InvalidPath { path: named, reason })
            if &*named == path && reason.starts_with("the path leads outside"))
    }

    #[test]
    fn no_operation_of_a_directory_leads_out_of_it() {
        let base = std::env::temp_dir().join(format!("nomi-within-{}", std::process::id()));
        let base = base.to_str().unwrap();
        let _ = fs::remove_dir_all(base);
        fs::create_dir_all(format!("{base}/site/d")).unwrap();
        fs::create_dir_all(format!("{base}/out")).unwrap();
        for file in ["secret", "out/secret", "site/in", "site/d/in"] {
            fs::write(format!("{base}/{file}"), "as it was").unwrap();
        }
        let whole = Disk::Whole(Some(base.to_owned()));
        // The directory is itself reached through a link.
        whole.symlink("here", "site").ok().unwrap();
        for (name, target) in [("up", ".."), ("file", "../secret"), ("chain", "d/on")] {
            whole.symlink(&format!("site/{name}"), target).ok().unwrap();
        }
        whole.symlink("site/d/on", "../up/secret").ok().unwrap();
        let absolute = format!("{base}/site/in");
        whole.symlink("site/home", &absolute).ok().unwrap();
        let site = whole.within("here").ok().unwrap();
        assert_eq!(site.current_dir().ok(), Some(format!("{base}/here")));

        let outside = || {
            let mut found = Vec::new();
            for dir in [".", "out"] {
                for (name, _) in whole.list(dir).ok().unwrap() {
                    let name = String::from_utf8(name).unwrap();
                    let info = whole.info(&format!("{dir}/{name}"), false).ok().unwrap();
                    found.push((name, info.id, info.modified, info.mode, info.links));
                }
            }
            // What is made in the directory changes it, and it is not outside.
            found.retain(|(name, ..)| name != "site");
            found
        };
        let before = outside();

        // Through the last name only what follows a link leads out.
        let above = [
            "../secret".to_owned(),
            "d/../../secret".to_owned(),
            "up/secret".to_owned(),
            "up/new".to_owned(),
            "../new".to_owned(),
            format!("{base}/secret"),
            format!("{base}/here/../secret"),
            format!("{base}/heres"),
            "/new".to_owned(),
        ];
        let links = ["file", "chain", "home"].map(str::to_owned);
        for path in above.iter().chain(&links).map(|path| &**path) {
            assert!(refused(site.open(path), path), "{path}");
            for mode in [WriteMode::Replace, WriteMode::Append] {
                assert!(refused(site.create(path, mode), path), "{path}");
            }
            for access in [Access::Read, Access::ReadWrite, Access::Create] {
                assert!(refused(site.open_file(path, access), path), "{path}");
            }
            assert!(refused(site.sync_dir(path), path), "{path}");
            assert!(refused(site.list(path), path), "{path}");
            assert!(refused(site.info(path, true), path), "{path}");
            assert!(refused(site.set_mode(path, 0o600), path), "{path}");
            assert!(refused(site.set_times(path, Some(0), None), path), "{path}");
            assert!(refused(site.disk_usage(path), path), "{path}");
            assert!(refused(site.within(path), path), "{path}");
            assert!(refused(site.set_owner(path, (1, 1), true), path), "{path}");
        }
        for path in above.iter().map(|path| &**path) {
            for mode in [WriteMode::New, WriteMode::ReplaceAtomically] {
                assert!(refused(site.create(path, mode), path), "{path}");
            }
            assert!(refused(site.create_dir(path, false), path), "{path}");
            assert!(refused(site.create_dir(path, true), path), "{path}");
            assert!(refused(site.remove(path), path), "{path}");
            assert!(refused(site.remove_all(path), path), "{path}");
            assert!(refused(site.rename(path, "new"), path), "{path}");
            assert!(refused(site.rename("in", path), path), "{path}");
            assert!(refused(site.info(path, false), path), "{path}");
            assert!(refused(site.symlink(path, "in"), path), "{path}");
            assert!(refused(site.read_link(path), path), "{path}");
            assert!(refused(site.link(path, "in"), path), "{path}");
            assert!(refused(site.link("new", path), path), "{path}");
            assert!(refused(site.set_owner(path, (1, 1), false), path), "{path}");
        }
        assert_eq!(outside(), before);
        assert_eq!(whole.list("site").ok().map(|names| names.len()), Some(6));

        // A tree is removed without what its links lead to.
        whole.symlink("site/d/out", "../../out").ok().unwrap();
        assert!(site.remove_all("d").is_ok());
        assert!(site.remove("up").is_ok());
        // One that takes the place of a link leaves what it led to.
        let mut sink = site
            .create("file", WriteMode::ReplaceAtomically)
            .ok()
            .unwrap();
        sink.write(0, b"new").ok().unwrap();
        // The directory is let go of before the file has its place.
        drop(site);
        assert!(sink.commit().is_ok());
        let holds = |file: &str| fs::read_to_string(format!("{base}/{file}")).unwrap();
        assert_eq!([holds("site/file"), holds("secret")], ["new", "as it was"]);
        assert_eq!(outside(), before);
        fs::remove_dir_all(base).unwrap();
    }
}
