//! The operating system's file system: the whole of it, or what is under a
//! directory that no path leads out of ([`Root`]).
//!
//! An operation is one of a [`Place`], which [`Disk::at`] finds for both.
//! `system` has the places, the paths and what else differs from one kind of
//! system to another, under the same names for each: `posix` holds what Unix
//! and a WASI host have in common, `windows_paths` how Windows reads a path, and
//! `windows_codes` what a failure of Windows says.
//!
//! A lock is one of the open file, which no other handle of the program has
//! and which goes when it is closed (`F_OFD_SETLK`). `nix` makes that call on
//! Linux and `ofd` on macOS, and `file_guard` the one of Windows
//! (`LockFileEx`). A program on a WASI host keeps its own, and another system
//! has none.

use std::io::{ErrorKind, Write};

use nomi_rt::{Halt, Shared, Str};

use super::beneath::{ends_in_slash, Fault, Root, Slash, Stop};
use super::{
    escapes, inside, is_dot, parent_of, unslashed, Access, Backend, Info, Kind, Lock, Opened, Word,
    WriteMode, CHMOD, CHOWN, CHTIMES, LCHOWN, LINK, LSTAT, MKDIR, NO_TEMP_DIR, OPEN, READLINK,
    REMOVE, REMOVE_ALL, RENAME, STAT, SYMLINK,
};
use crate::io_error::{At, Did, IoError};
use crate::random;
use crate::streams::Input;
use crate::writers::Sink;

#[cfg(target_os = "macos")]
pub(super) use system::flock;
use system::{Errno, Place, Stat};

#[cfg(not(windows))]
mod posix;
#[cfg_attr(unix, path = "disk/unix.rs")]
#[cfg_attr(target_os = "wasi", path = "disk/wasi.rs")]
#[cfg_attr(windows, path = "disk/windows.rs")]
pub(super) mod system;
#[cfg(any(windows, test))]
mod windows_codes;
#[cfg(any(windows, test))]
mod windows_paths;

type File = std::fs::File;

/// How a file is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// To read it. A directory can be opened so.
    Read,
    ReadWrite,
    /// As `ReadWrite`, and it is made when it is missing.
    Create,
    /// To write one that is made, or emptied when it is there.
    Replace,
    /// To write at its end. It is made when it is missing.
    Append,
    /// To write one that is not there yet.
    New,
    /// To read and write one that is not there yet, and that is this user's
    /// alone.
    Temporary,
}

#[derive(Clone)]
pub(crate) enum Disk {
    /// All of it. A relative path is under this directory, or under the
    /// process's working directory.
    Whole(Option<String>),
    Under(Shared<Root>),
}

fn is_dir(info: &Stat) -> bool {
    system::kind(info) == Kind::Directory
}

impl Disk {
    /// The whole of it, seen from a directory as the operating system writes
    /// its path.
    pub(super) fn whole(cwd: Option<&str>) -> Disk {
        Disk::Whole(cwd.map(|cwd| system::slashed(cwd).into_owned()))
    }

    /// A path as `at` takes it. An absolute one that is not under the
    /// directory leads out of it.
    fn native(&self, path: &str) -> Did<String> {
        let native = system::slashed(path);
        match self {
            Disk::Whole(Some(cwd)) if !path.is_empty() => Ok(system::join(cwd, &native)),
            Disk::Under(root) if system::is_rooted(&native) => {
                let is_root =
                    |path: &str| system::after(&root.path, &system::clean(path)) == Some("");
                let inside = inside(&native, is_root);
                inside.map(str::to_owned).ok_or_else(|| escapes(path))
            }
            _ => Ok(native.into_owned()),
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
            Disk::Whole(_) => {
                let place = Place::whole(native);
                let did = ends_in_slash(&place, slash).and_then(|()| act(&place));
                did.map_err(|stop| match stop {
                    Stop::Fault(fault) => fault,
                    // The operating system follows a link of the whole disk.
                    Stop::Link(_) => Errno::LOOP.into(),
                })
            }
        }
    }

    fn stat(&self, native: &str, follow: bool) -> Result<Stat, Fault> {
        self.at(native, Slash::Directory, |place| place.stat(follow))
    }

    /// Whether two native paths have the same device and the same number on it.
    fn are_one(&self, a: &str, b: &str, follow: bool) -> bool {
        let id = |native| system::id(&self.stat(native, follow).ok()?);
        id(a).is_some_and(|a| id(b) == Some(a))
    }

    fn open_as(&self, native: &str, how: How) -> Result<File, Fault> {
        self.at(native, Slash::Directory, |place| place.open(how))
    }

    fn remove_at(&self, native: &str) -> Result<(), Fault> {
        self.at(native, Slash::Directory, |place| place.remove())
    }

    fn chmod(&self, native: &str, mode: u32) -> Result<(), Fault> {
        self.at(native, Slash::Directory, |place| system::chmod(place, mode))
    }

    /// A slash after the name asks for nothing that is not asked for already, so
    /// whatever is there is in the way. A `.` or a `..` names a directory that is
    /// there or none. Windows takes one off before it looks, and would make the
    /// directory of the name before it.
    fn make_dir(&self, native: &str) -> Result<(), Fault> {
        let native = unslashed(native);
        if is_dot(native) {
            let is_there = is_dir(&self.stat(native, true)?);
            return Err(if is_there {
                Errno::EXIST
            } else {
                Errno::NOTDIR
            }
            .into());
        }
        self.at(native, Slash::Directory, |place| Ok(place.make_dir()?))
    }

    /// Makes a directory and those above it, but for the ones that are there. A
    /// link will do for one when it leads to a directory. One that leads to
    /// nothing is not to have it made.
    fn make_dirs(&self, native: &str) -> Result<(), Fault> {
        let make = |native: &str| match self.make_dir(native) {
            Err(fault) if !fault.is_missing() => match self.stat(native, true) {
                Ok(info) if is_dir(&info) => Ok(()),
                Err(Fault::Escapes) => Err(Fault::Escapes),
                _ => Err(fault),
            },
            made => made,
        };
        let (mut at, mut below) = (native, Vec::new());
        while let Err(fault) = make(at) {
            let above = parent_of(at).filter(|_| fault.is_missing());
            below.push(at);
            at = above.ok_or(fault)?;
        }
        below.into_iter().rev().try_for_each(make)
    }

    /// Whether a directory that is at `from` and at `to` has two names, as it has
    /// where a letter and its capital are one. A `.` is none, and nor is that of a
    /// link that a slash is after.
    fn has_two_names(&self, from: &str, to: &str) -> bool {
        let [from, to] = [from, to].map(unslashed);
        let last = |path: &str| path.rfind('/').map_or(0, |at| at + 1);
        let is_named = !is_dot(from) && !is_dot(to) && from[last(from)..] != to[last(to)..];
        is_named && self.are_one(from, to, false)
    }

    /// No rename goes over a directory, even an empty one.
    fn rename_at(&self, from: &str, to: &str) -> Result<(), Fault> {
        let (source, target) = (from, to);
        self.at(from, Slash::Directory, |from| {
            let renamed = self.at(to, Slash::DirectoryToBe, |to| {
                let is_there = to.stat(false).is_ok_and(|info| is_dir(&info));
                if is_there && !self.has_two_names(source, target) {
                    return Err(Errno::EXIST.into());
                }
                if is_dot(source) {
                    return Err(Errno::INVAL.into());
                }
                if to.slash && !is_dir(&from.stat(false)?) {
                    return Err(Errno::NOTDIR.into());
                }
                from.rename_to(to)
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
            && system::slashed(path).ends_with('/')
            && !there().is_some_and(|info| is_dir(&info));
        if !is_slash && !failure.is(At::NotADirectory) {
            return failure;
        }
        let why = match self.not_a_directory(&system::slashed(path)) {
            true => At::NotADirectory,
            false => At::NotFound,
        };
        IoError::at(why, path)
    }

    /// Whether the first thing that is at a path or above it is no directory.
    fn not_a_directory(&self, path: &str) -> bool {
        // A link is no directory, and a slash after it asks for what it leads to.
        let mut follow = path.ends_with('/');
        let mut at = Some(path.trim_end_matches('/')).filter(|at| !at.is_empty());
        while let Some(path) = at {
            let Ok(native) = self.native(path) else {
                return true;
            };
            match self.stat(&native, follow) {
                Ok(info) => return !is_dir(&info),
                Err(fault) if !fault.is_missing() => return true,
                Err(_) => at = parent_of(path).filter(|&above| above != path),
            }
            follow = true;
        }
        false
    }

    /// As `failure`, of making something at a path: what is missing is the
    /// directory above it.
    fn making(&self, word: Word, path: &str, fault: &Fault) -> IoError {
        let failure = self.failure(word, path, fault);
        let slashed = system::slashed(path);
        let above = parent_of(&slashed).filter(|_| failure.is(At::NotFound));
        let absent = |above: &&str| {
            let looked = self.native(above).map(|above| self.stat(&above, true));
            matches!(looked, Ok(Err(fault)) if fault.is_missing())
        };
        match above.filter(absent) {
            Some(above) => IoError::at(At::NotFound, above),
            None => failure,
        }
    }

    /// Opens a file, or a directory, to read it.
    fn opened(&self, path: &str) -> Did<File> {
        let file = self.open_as(&self.native(path)?, How::Read);
        file.map_err(|fault| self.failure(OPEN, path, &fault))
    }

    /// Opens a file that takes the place of the one at `path` when it is
    /// closed. It keeps that one's permissions.
    fn beside(&self, path: &str) -> Did<Beside> {
        let native = self.native(path)?;
        let mut mode = 0o644;
        if let Ok(info) = self.stat(&native, true) {
            if is_dir(&info) {
                return Err(IoError::at(At::IsADirectory, path));
            }
            mode = system::permissions(&info);
        }
        let (dir, base) = native.split_at(native.rfind('/').map_or(0, |at| at + 1));
        let taken =
            |fault: &Fault| matches!(fault, Fault::Os(e) if e.kind() == ErrorKind::AlreadyExists);
        let mut tries = 0;
        loop {
            let name = u64::from_le_bytes(random::drawn()?);
            let temporary = format!("{dir}.{base}.tmp-{name:x}");
            match self.open_as(&temporary, How::Temporary) {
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
    file: Shared<File>,
    /// Its locks. Windows lets go of each by the octets that it was taken on.
    #[cfg(windows)]
    locks: Vec<system::Taken>,
}

impl Named {
    fn of(name: &str, file: File) -> Named {
        Named {
            name: name.into(),
            file: Shared::new(file),
            #[cfg(windows)]
            locks: Vec::new(),
        }
    }

    fn did<T>(&self, operation: &'static str, done: std::io::Result<T>) -> Did<T> {
        done.map_err(|error| IoError::of(operation, &self.name, &error))
    }
}

impl Input for File {}

impl Sink for Named {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        let done = (&*self.file).write_all(octets);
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
        set.map_err(|fault| disk.plain(CHMOD, &file.name, &fault))?;
        let renamed = disk.rename_at(temporary, &self.native);
        renamed.map_err(|fault| disk.plain(RENAME, &file.name, &fault))?;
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
            match system::read_at(&self.file, &mut octets[read..], at + read as u64) {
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
        let mut wrote = 0;
        while wrote < octets.len() {
            match system::write_at(&self.file, &octets[wrote..], at + wrote as u64) {
                Ok(0) => return self.did("write", Err(ErrorKind::WriteZero.into())),
                Ok(count) => wrote += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return self.did("write", Err(error)),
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

    fn sync(&mut self, data_only: bool) -> Did<()> {
        self.did("sync", system::sync(&self.file, data_only))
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
            WriteMode::Replace => How::Replace,
            WriteMode::Append => How::Append,
            WriteMode::New => How::New,
        };
        let file = self.open_as(&self.native(path)?, how);
        let file = file.map_err(|fault| self.making(OPEN, path, &fault))?;
        Ok(Box::new(Named::of(path, file)))
    }

    fn open_file(&self, path: &str, access: Access) -> Did<Box<dyn Opened>> {
        let how = match access {
            Access::Read => How::Read,
            Access::ReadWrite => How::ReadWrite,
            Access::Create => How::Create,
        };
        let file = self.open_as(&self.native(path)?, how);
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
        dir.did("sync", system::sync(&dir.file, false))
    }

    fn list(&self, path: &str) -> Did<Vec<(Vec<u8>, Kind)>> {
        let entries = self.at(&self.native(path)?, Slash::Directory, |place| {
            place.entries()
        });
        let mut entries = entries.map_err(|fault| self.failure(OPEN, path, &fault))?;
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    }

    fn create_dir(&self, path: &str, parents: bool) -> Did<()> {
        let native = &self.native(path)?;
        match parents {
            true => self
                .make_dirs(native)
                .map_err(|fault| self.failure(MKDIR, path, &fault)),
            false => self
                .make_dir(native)
                .map_err(|fault| self.making(MKDIR, path, &fault)),
        }
    }

    fn remove(&self, path: &str) -> Did<()> {
        let native = &*self.native(path)?;
        let removed = match is_dot(native) {
            true => self
                .stat(native, false)
                .and_then(|_| Err(Errno::INVAL.into())),
            false => self.remove_at(native),
        };
        removed.map_err(|fault| self.failure(REMOVE, path, &fault))
    }

    fn remove_all(&self, path: &str) -> Did<()> {
        let native = &*self.native(path)?;
        if is_dot(native) && self.stat(native, false).is_ok() {
            return Err(IoError::of("RemoveAll", path, &Errno::INVAL.into()));
        }
        // A link is removed and not followed, whether or not a slash is after it.
        let removed = self.at(unslashed(native), Slash::Directory, |place| {
            place.remove_all()
        });
        match removed {
            Err(fault) if !fault.is_missing() => Err(self.failure(REMOVE_ALL, path, &fault)),
            _ => Ok(()),
        }
    }

    fn rename(&self, from: &str, to: &str) -> Did<()> {
        let source = self.native(from)?;
        let there = self.stat(&source, false);
        there.map_err(|fault| self.failure(LSTAT, from, &fault))?;
        let renamed = self.rename_at(&source, &self.native(to)?);
        renamed.map_err(|fault| self.making(RENAME, to, &fault))
    }

    fn info(&self, path: &str, follow: bool) -> Did<Info> {
        let word = if follow { STAT } else { LSTAT };
        let info = self.stat(&self.native(path)?, follow);
        let info = info.map_err(|fault| self.failure(word, path, &fault))?;
        Ok(system::info(info))
    }

    fn is_same_file(&self, a: &str, b: &str) -> bool {
        let [a, b] = [a, b].map(|path| self.native(path).ok());
        a.zip(b).is_some_and(|(a, b)| self.are_one(&a, &b, true))
    }

    fn symlink(&self, path: &str, target: &str) -> Did<()> {
        let native = self.native(path)?;
        let is_dir = || {
            let above = parent_of(&native).unwrap_or(".");
            let target = self.native(&system::join(above, &system::slashed(target)));
            target.is_ok_and(|target| self.stat(&target, true).is_ok_and(|info| is_dir(&info)))
        };
        let made = self.at(&native, Slash::Directory, |place| {
            place.symlink(target, is_dir)
        });
        made.map_err(|fault| self.making(SYMLINK, path, &fault))
    }

    fn read_link(&self, path: &str) -> Did<String> {
        let target = self.at(&self.native(path)?, Slash::Directory, |place| {
            place.read_link()
        });
        let target = target.map_err(|fault| self.failure(READLINK, path, &fault))?;
        String::from_utf8(target).map_err(|_| IoError::InvalidPath {
            path: path.into(),
            reason: "the target is not UTF-8",
        })
    }

    fn set_mode(&self, path: &str, mode: u32) -> Did<()> {
        let set = self.chmod(&self.native(path)?, mode);
        set.map_err(|fault| self.failure(CHMOD, path, &fault))
    }

    fn set_times(&self, path: &str, modified: Option<i64>, accessed: Option<i64>) -> Did<()> {
        let set = self.at(&self.native(path)?, Slash::Directory, |place| {
            place.set_times(modified, accessed)
        });
        set.map_err(|fault| self.failure(CHTIMES, path, &fault))
    }

    fn link(&self, path: &str, target: &str) -> Did<()> {
        let file = self.native(target)?;
        let info = self.stat(&file, false);
        let info = info.map_err(|fault| self.failure(LSTAT, target, &fault))?;
        if is_dir(&info) {
            return Err(IoError::at(At::PermissionDenied, target));
        }
        let name = self.native(path)?;
        let made = self.at(&file, Slash::Directory, |file| {
            let made = self.at(&name, Slash::Directory, |name| file.link_at(name));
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
            let [operation, target] = [operation, target].map(Into::into);
            return Err(IoError::Unsupported { operation, target });
        }
        let set = self.at(&self.native(path)?, Slash::Directory, |place| {
            system::chown(place, owner, follow)
        });
        let word = if follow { CHOWN } else { LCHOWN };
        set.map_err(|fault| self.failure(word, path, &fault))
    }

    fn disk_usage(&self, path: &str) -> Did<[u64; 3]> {
        system::usage(self, path)
    }

    fn owner_name(&self, id: u32, group: bool) -> Did<Option<String>> {
        // The lookup reads files that are outside of the directory.
        if let Disk::Under(_) = self {
            return Ok(None);
        }
        Ok(system::owner_name(id, group))
    }

    fn within(&self, path: &str) -> Did<Shared<dyn Backend>> {
        let native = self.native(path)?;
        let whole = match system::is_rooted(&native) {
            true => native.clone(),
            false => system::join(&self.current_dir()?, &native),
        };
        let whole = system::clean(&whole);
        let dir = self.at(&native, Slash::Directory, |place| place.anchor());
        let root = dir.map(|dir| Root { dir, path: whole });
        let root = root.map_err(|fault| self.failure(OPEN, path, &fault))?;
        Ok(Shared::new(Disk::Under(Shared::new(root))))
    }

    fn temp_dir(&self) -> Did<String> {
        said(system::temp_dir())
    }

    fn make_temp_dir(&self) -> Did<String> {
        if let Disk::Under(_) = self {
            return Err(NO_TEMP_DIR);
        }
        let base = system::reached(self.temp_dir()?)?;
        let slash = if base.ends_with('/') { "" } else { "/" };
        let mut tries = 0;
        loop {
            let name = u32::from_le_bytes(random::drawn()?);
            let path = format!("{base}{slash}nomi-{name}");
            match system::make_private_dir(&path) {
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
        said(system::current_dir().map_err(|error| IoError::of("getwd", ".", &error))?)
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

    #[cfg(unix)]
    #[test]
    fn a_target_that_is_not_utf_8_is_an_error() {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::env::temp_dir().join(format!("nomi-target-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = std::ffi::OsStr::from_bytes(b"a\xff");
        std::os::unix::fs::symlink(target, dir.join("link")).unwrap();
        let read = Disk::whole(dir.to_str()).read_link("link");
        let is_refused = matches!(&read, Err(IoError::InvalidPath { path, reason })
            if path.to_string() == "link" && *reason == "the target is not UTF-8");
        assert!(is_refused, "{read:?}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// What Linux says of `open("a/", O_CREAT)` is that it is a directory.
    #[test]
    fn a_slash_after_a_name_makes_no_directory_of_it() {
        let dir = std::env::temp_dir().join(format!("nomi-slash-{}", std::process::id()));
        fs::create_dir_all(dir.join("d")).unwrap();
        fs::write(dir.join("a"), "").unwrap();
        let disk = Disk::whole(dir.to_str());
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

    /// On the whole disk and under a `Dir`, where a file `a` and a directory `d`
    /// are.
    #[test]
    fn a_dot_after_a_name_makes_no_directory_of_it() {
        let dir = std::env::temp_dir().join(format!("nomi-dot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("d")).unwrap();
        fs::write(dir.join("a"), "").unwrap();
        let whole: Shared<dyn Backend> = Shared::new(Disk::whole(dir.to_str()));
        let under = whole.within(".").unwrap();
        for disk in [whole, under] {
            for (path, parents, want) in [
                ("a/", false, Some(At::AlreadyExists)),
                ("a/", true, Some(At::AlreadyExists)),
                ("a/.", false, Some(At::NotADirectory)),
                ("a/.", true, Some(At::NotADirectory)),
                ("a/./", false, Some(At::NotADirectory)),
                ("a/./", true, Some(At::NotADirectory)),
                ("d/.", false, Some(At::AlreadyExists)),
                ("d/.", true, None),
                ("new/.", false, Some(At::NotFound)),
                ("new/./", false, Some(At::NotFound)),
                ("new/.", true, None),
            ] {
                let made = disk.create_dir(path, parents);
                let is_so = match (&made, &want) {
                    (Err(error), Some(want)) => error.is(*want),
                    (Ok(()), None) => true,
                    _ => false,
                };
                assert!(is_so, "{path}, {parents}: {made:?}");
            }
            fs::remove_dir(dir.join("new")).unwrap();
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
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

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    mod locks {
        use std::fs;
        use std::sync::Mutex;

        use nomi_num::Int;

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

        /// Those of Windows are of another kind (`windows.rs`).
        #[cfg(unix)]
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

    #[cfg(unix)]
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
        let base = &*system::slashed(base.to_str().unwrap());
        let _ = fs::remove_dir_all(base);
        fs::create_dir_all(format!("{base}/site/d")).unwrap();
        fs::create_dir_all(format!("{base}/out")).unwrap();
        for file in ["secret", "out/secret", "site/in", "site/d/in"] {
            fs::write(format!("{base}/{file}"), "as it was").unwrap();
        }
        let whole = Disk::whole(Some(base));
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
            let owned = site.set_owner(path, (1, 1), true);
            assert!(
                system::OWNERLESS.is_some() || refused(owned, path),
                "{path}"
            );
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
            let owned = site.set_owner(path, (1, 1), false);
            assert!(
                system::OWNERLESS.is_some() || refused(owned, path),
                "{path}"
            );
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
        drop(sink);
        let holds = |file: &str| fs::read_to_string(format!("{base}/{file}")).unwrap();
        assert_eq!([holds("site/file"), holds("secret")], ["new", "as it was"]);
        assert_eq!(outside(), before);
        fs::remove_dir_all(base).unwrap();
    }
}
