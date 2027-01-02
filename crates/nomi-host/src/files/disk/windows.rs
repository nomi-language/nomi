//! What an operation is on Windows, through the standard library but for two:
//! `file_guard` locks a part of a file, and `winsafe` says how full a disk is.
//!
//! Windows has no call on a name in an open directory that the standard
//! library knows. So a directory that names are found in is held
//! ([`Entered`]): while a program has one open that does not share it for
//! removal, Windows lets nobody rename or remove it, or put a link in its
//! place. A name in it is then the path of the directory and the name, and
//! each operation opens that as a link when it is one.
//!
//! A file's one permission is that it is read-only. What that forbids is a
//! write: a file that is read-only can be removed, or have another take its
//! place, as elsewhere.

use std::borrow::Cow;
use std::ffi::OsString;
use std::fs::{self, File, FileTimes, FileType, Metadata, OpenOptions};
use std::io::{Error, ErrorKind, Result as Io};
use std::os::windows::fs::{
    symlink_dir, symlink_file, FileExt, FileTypeExt, MetadataExt, OpenOptionsExt,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use file_guard::{FileGuard, Lock as Mode};
use nomi_num::Int;
use nomi_rt::Shared;
use winapi_util::file;
use winsafe::GetDiskFreeSpaceEx;

use super::windows_codes::{self as codes, Above, Act, Look};
use super::{windows_paths as paths, Disk, How, Named, OPEN};
use crate::files::beneath::{Fault, Slash, Stop};
use crate::files::{Info, Kind, Lock};
use crate::io_error::{Did, IoError};
use crate::system::os_error;

pub(in crate::files) use super::windows_paths::{after, clean, is_rooted, join};

const TARGET: &str = "windows";

/// The flags and the rights that `CreateFileW` takes.
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const SHARE_READ_AND_WRITE: u32 = 0x3;
const WRITE_ATTRIBUTES: u32 = 0x100;

/// An error of Windows, by its number. One that is no `io.Error` of its own has
/// the name that Unix gives it (`io_error`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::files) struct Errno(i32);

impl Errno {
    pub(in crate::files) const INVAL: Errno = Errno(codes::INVAL);
    pub(in crate::files) const EXIST: Errno = Errno(codes::EXIST);
    pub(in crate::files) const NAMETOOLONG: Errno = Errno(codes::NAMETOOLONG);
    pub(in crate::files) const NOENT: Errno = Errno(codes::NOENT);
    pub(in crate::files) const NOTDIR: Errno = Errno(codes::NOTDIR);
    #[cfg(test)]
    pub(in crate::files) const ISDIR: Errno = Errno(codes::ISDIR);
    pub(in crate::files) const LOOP: Errno = Errno(codes::LOOP);
}

impl From<Errno> for Error {
    fn from(error: Errno) -> Error {
        Error::from_raw_os_error(error.0)
    }
}

/// A directory that is held where it is, with those above it that a path came
/// through.
pub(in crate::files) struct Entered {
    /// As Windows writes it (`\\?\C:\a`), which it takes as it is.
    path: PathBuf,
    held: Vec<Shared<File>>,
}

pub(in crate::files) type Stat = Info;

pub(in crate::files) fn kind(info: &Stat) -> Kind {
    info.kind
}

pub(in crate::files) fn id(info: &Stat) -> Option<(u64, u64)> {
    info.id
}

pub(in crate::files) fn info(info: Stat) -> Info {
    info
}

/// The permissions that one which takes the place of this file is given.
pub(in crate::files) fn permissions(info: &Stat) -> u32 {
    (info.mode & 0o777) as u32
}

fn kind_of(file: FileType) -> Kind {
    match file {
        file if file.is_symlink() => Kind::Symlink,
        file if file.is_dir() => Kind::Directory,
        file if file.is_file() => Kind::File,
        _ => Kind::Other,
    }
}

/// A time of Windows, which counts 100 nanoseconds from 1601, or `None` for
/// one that a file system does not keep.
fn moment(ticks: u64) -> Option<Int> {
    const SINCE_1601: i64 = 116_444_736_000_000_000;
    let since_1970 = || &Int::from(ticks) - &Int::from(SINCE_1601);
    (ticks != 0).then(|| &since_1970() * &Int::from(100_i64))
}

impl Look for &Path {
    fn above(&self) -> Above {
        let of = |above: &Path| match fs::metadata(above) {
            Ok(info) if info.is_dir() => Some(Above::Directory),
            Ok(_) => Some(Above::File),
            Err(error) if error.raw_os_error() == Some(codes::LOOP) => Some(Above::Loop),
            Err(_) => None,
        };
        let found = self.ancestors().skip(1).find_map(of);
        found.unwrap_or(Above::Directory)
    }

    fn is_there(&self) -> bool {
        fs::symlink_metadata(self).is_ok()
    }

    fn is_directory(&self) -> bool {
        self.is_dir()
    }
}

/// The failure of `act` at `path`, as Unix says it.
fn why(path: &Path, act: Act, error: Error) -> Error {
    codes::said(error, &path.to_string_lossy(), act, &path)
}

/// What is at a path, or what a link there leads to when it `follows` one.
fn looked(path: &Path, follows: bool) -> Io<Stat> {
    let mut options = OpenOptions::new();
    let link = if follows { 0 } else { OPEN_REPARSE_POINT };
    // To ask for no right is enough, and no lock or sharing is in the way.
    options.access_mode(0).custom_flags(BACKUP_SEMANTICS | link);
    match options.open(path) {
        Ok(file) if file::typ(&file).is_ok_and(|of| !of.is_disk()) => Ok(device()),
        Ok(file) => {
            let known = file::information(&file).ok();
            Ok(described(path, &file.metadata()?, known.as_ref()))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Err(why(path, Act::Reach, error)),
        // The directory it is in says less of one that may not be opened.
        Err(_) => {
            let info = match follows {
                true => fs::metadata(path),
                false => fs::symlink_metadata(path),
            };
            let info = info.map_err(|error| why(path, Act::Reach, error))?;
            Ok(described(path, &info, None))
        }
    }
}

/// The directory that a path's last name is in.
fn directory_of(path: &Path) -> &Path {
    let above = path.parent().filter(|above| !above.as_os_str().is_empty());
    above.unwrap_or(Path::new("."))
}

/// Whether `to` is another name of the file `from`, which `info` is of, and not
/// the same one in other letters.
fn are_two_names(info: &Stat, from: &Path, to: &Path) -> bool {
    let id = |path: &Path, follows| looked(path, follows).ok()?.id;
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let is_one_name = || {
        let is_same = after(&name(from), &name(to)) == Some("");
        is_same && id(directory_of(from), true) == id(directory_of(to), true)
    };
    info.id.is_some() && info.id == id(to, false) && !is_one_name()
}

fn described(path: &Path, info: &Metadata, known: Option<&file::Information>) -> Stat {
    let kind = kind_of(info.file_type());
    let permissions = match info.permissions().readonly() {
        true => 0o444,
        false => 0o666,
    };
    let enter = if kind == Kind::Directory { 0o111 } else { 0 };
    Info {
        kind,
        // A link holds the path that it leads to.
        size: match kind {
            Kind::Symlink => link_target(path).map_or(0, |target| target.len() as u64),
            _ => info.len(),
        },
        mode: permissions | enter,
        modified: moment(info.last_write_time()).unwrap_or_else(|| 0_i64.into()),
        accessed: moment(info.last_access_time()),
        changed: None,
        created: moment(info.creation_time()),
        links: known.map(file::Information::number_of_links),
        id: known.map(|x| (x.volume_serial_number(), x.file_index())),
        owner: None,
    }
}

/// What is said of the console, of a pipe and of `NUL`.
fn device() -> Stat {
    Info {
        kind: Kind::Other,
        size: 0,
        mode: 0o666,
        modified: 0_i64.into(),
        accessed: None,
        changed: None,
        created: None,
        links: None,
        id: None,
        owner: None,
    }
}

/// A path that Windows answers, with `/`. One that is no text stays as it is.
fn shown(path: OsString) -> Vec<u8> {
    match path.into_string() {
        Ok(path) => paths::slashed(&path).into_bytes(),
        Err(path) => path.into_encoded_bytes(),
    }
}

fn link_target(path: &Path) -> Io<Vec<u8>> {
    Ok(shown(fs::read_link(path)?.into_os_string()))
}

fn set_read_only(path: &Path, read_only: bool) -> Io<()> {
    let mut permissions = fs::symlink_metadata(path)?.permissions();
    if permissions.readonly() == read_only {
        return Ok(());
    }
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions)
}

/// Does what Windows refuses while what is at `path` is read-only. It is so
/// again when that fails.
fn though_read_only(path: &Path, act: impl Fn() -> Io<()>) -> Io<()> {
    let refused = match act() {
        Err(error) if error.kind() == ErrorKind::PermissionDenied => error,
        done => return done,
    };
    let info = fs::symlink_metadata(path);
    if !info.is_ok_and(|info| info.permissions().readonly()) {
        return Err(refused);
    }
    set_read_only(path, false)?;
    let done = act();
    if done.is_err() {
        // The failure is what the program is told of.
        let _ = set_read_only(path, true);
    }
    done
}

/// A name in a directory that is held, or a path of the whole disk.
pub(in crate::files) struct Place<'a> {
    dir: Option<&'a Entered>,
    name: &'a [u8],
    /// Whether the path has a slash after the name.
    pub(in crate::files) slash: bool,
}

impl<'a> Place<'a> {
    /// A path of the whole disk.
    pub(in crate::files) fn whole(path: &str) -> Place<'_> {
        let (path, slash) = paths::trimmed(path);
        Place {
            dir: None,
            name: path.as_bytes(),
            slash,
        }
    }

    pub(in crate::files) fn beneath(dir: &'a Entered, name: &'a [u8], slash: bool) -> Place<'a> {
        Place {
            dir: Some(dir),
            name,
            slash,
        }
    }

    fn path(&self) -> PathBuf {
        let name = String::from_utf8_lossy(self.name);
        match self.dir {
            Some(dir) if self.name == b"." => dir.path.clone(),
            Some(dir) => dir.path.join(&*name),
            None => PathBuf::from(&*name),
        }
    }

    /// The last name, which is `.` or `..` when the path names a directory by
    /// its place alone.
    fn last(&self) -> &[u8] {
        let mut names = self.name.rsplit(|&octet| octet == b'/');
        names.next().unwrap_or_default()
    }

    /// Opens as a link the one that the operating system may not follow.
    fn flags(&self) -> u32 {
        if self.dir.is_some() {
            OPEN_REPARSE_POINT
        } else {
            0
        }
    }

    /// Asks to go on at the target of the link that is here.
    fn link(&self) -> Stop {
        link_target(&self.path()).map_or_else(Stop::from, Stop::Link)
    }

    /// Asks to go on at the target when a link is here, and says `error` when
    /// none is.
    pub(in crate::files) fn link_or(&self, error: Errno) -> Stop {
        link_target(&self.path()).map_or_else(|_| error.into(), Stop::Link)
    }

    pub(in crate::files) fn open(&self, how: How) -> Result<File, Stop> {
        let mut options = OpenOptions::new();
        match how {
            How::Read => options.read(true),
            How::ReadWrite => options.read(true).write(true),
            How::Create => options.read(true).write(true).create(true),
            How::Replace => options.write(true).create(true),
            How::Append => options.append(true).create(true),
            How::New => options.write(true).create_new(true),
            How::Temporary => options.read(true).write(true).create_new(true),
        };
        // What lets a directory be opened.
        let directory = if how == How::Read {
            BACKUP_SEMANTICS
        } else {
            0
        };
        options.custom_flags(self.flags() | directory);
        let path = self.path();
        let act = match how {
            How::Read => Act::Reach,
            How::ReadWrite | How::Create | How::Replace | How::Append => Act::Write,
            How::New | How::Temporary => Act::Make,
        };
        let file = match options.open(&path) {
            // What Windows says of a link to a directory, to be written.
            Err(error)
                if self.dir.is_some()
                    && act != Act::Make
                    && error.kind() == ErrorKind::PermissionDenied
                    && path.is_symlink() =>
            {
                return Err(self.link());
            }
            opened => opened.map_err(|error| why(&path, act, error))?,
        };
        if self.dir.is_some() && file.metadata()?.is_symlink() {
            return Err(self.link());
        }
        // It is emptied once it is known to be no link. A device has no size.
        if how == How::Replace && file.metadata().is_ok_and(|info| info.len() > 0) {
            file.set_len(0)?;
        }
        Ok(file)
    }

    /// Holds the directory at `path`, or answers `None` when it is none.
    fn hold(&self, path: PathBuf) -> Result<Option<Entered>, Stop> {
        let mut options = OpenOptions::new();
        // Only one opened to read it, or more, keeps a removal out.
        options
            .read(true)
            .share_mode(SHARE_READ_AND_WRITE)
            .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT);
        let file = options.open(&path);
        let file = file.map_err(|error| why(&path, Act::Reach, error))?;
        match kind_of(file.metadata()?.file_type()) {
            Kind::Directory => {}
            Kind::Symlink => return Err(self.link()),
            Kind::File | Kind::Other => return Ok(None),
        }
        let mut held = self.dir.map_or(Vec::new(), |dir| dir.held.clone());
        held.push(Shared::new(file));
        Ok(Some(Entered { path, held }))
    }

    /// Opens a directory, and no link to one, to find a name in it.
    pub(in crate::files) fn enter(&self) -> Result<Entered, Stop> {
        let entered = self.hold(self.path())?;
        entered.ok_or_else(|| Errno::NOTDIR.into())
    }

    /// Opens the directory here, or the one that a link here leads to, for
    /// paths beneath it.
    pub(in crate::files) fn anchor(&self) -> Result<Entered, Stop> {
        let path = match self.dir {
            Some(_) => self.path(),
            None => {
                let path = self.path();
                fs::canonicalize(&path).map_err(|error| why(&path, Act::Reach, error))?
            }
        };
        let entered = self.hold(path)?.ok_or(Errno::NOTDIR)?;
        // What is above it may have been moved before it was held.
        if self.dir.is_none() && fs::canonicalize(&entered.path)? != entered.path {
            return Err(Errno::NOENT.into());
        }
        Ok(entered)
    }

    pub(in crate::files) fn stat(&self, follow: bool) -> Result<Stat, Stop> {
        // A slash after a link is a name in the directory that it leads to.
        let info = looked(&self.path(), self.dir.is_none() && (follow || self.slash))?;
        match info.kind {
            Kind::Symlink if follow => Err(self.link()),
            _ => Ok(info),
        }
    }

    pub(in crate::files) fn entries(&self) -> Result<Vec<(Vec<u8>, Kind)>, Stop> {
        let held = self.dir.map(|_| self.enter()).transpose()?;
        let path = held
            .as_ref()
            .map_or_else(|| self.path(), |x| x.path.clone());
        let mut found = Vec::new();
        // What it looks for is a name below the path.
        let listed = fs::read_dir(&path);
        let listed = listed.map_err(|error| why(&path.join("*"), Act::Reach, error))?;
        for entry in listed {
            let read = entry.and_then(|entry| {
                let kind = kind_of(entry.file_type()?);
                Ok((entry.file_name().into_encoded_bytes(), kind))
            });
            found.push(read.map_err(|error| Fault::Step("readdirent", error))?);
        }
        Ok(found)
    }

    pub(in crate::files) fn make_dir(&self) -> Io<()> {
        let path = self.path();
        fs::create_dir(&path).map_err(|error| why(&path, Act::Make, error))
    }

    pub(in crate::files) fn rename_to(&self, to: &Place) -> Result<(), Stop> {
        if [self, to].iter().any(|x| matches!(x.last(), b"." | b"..")) {
            return Err(Errno::INVAL.into());
        }
        let [from, to] = [self.path(), to.path()];
        let info = looked(&from, false)?;
        if info.kind == Kind::Directory {
            if fs::symlink_metadata(&to).is_ok_and(|info| !info.is_dir()) {
                return Err(Errno::NOTDIR.into());
            }
            let above = directory_of(&to);
            let source = fs::canonicalize(&from)?;
            let is_inside = |above: PathBuf| above.starts_with(&source);
            if above.is_dir() && fs::canonicalize(above).is_ok_and(is_inside) {
                return Err(Errno::INVAL.into());
            }
        } else if are_two_names(&info, &from, &to) {
            // Unix leaves both, and `MoveFileExW` does not say that it does.
            return Ok(());
        }
        let renamed = though_read_only(&to, || fs::rename(&from, &to));
        Ok(renamed.map_err(|error| why(&to, Act::Reach, error))?)
    }

    /// Makes a link here. Windows keeps with it whether it leads to a
    /// directory.
    pub(in crate::files) fn symlink(
        &self,
        target: &str,
        is_dir: impl Fn() -> bool,
    ) -> Result<(), Stop> {
        let target = target.replace('/', "\\");
        let path = self.path();
        let made = match is_dir() {
            true => symlink_dir(target, &path),
            false => symlink_file(target, &path),
        };
        Ok(made.map_err(|error| why(&path, Act::Make, error))?)
    }

    pub(in crate::files) fn read_link(&self) -> Result<Vec<u8>, Stop> {
        let path = self.path();
        Ok(link_target(&path).map_err(|error| why(&path, Act::Reach, error))?)
    }

    /// A directory on the disk that holds what is here, which is no link that
    /// the operating system may not follow.
    fn directory(&self) -> Io<PathBuf> {
        if let Some(dir) = self.dir {
            // Another disk that is mounted at a name is a link there.
            return Ok(dir.path.clone());
        }
        let path = fs::canonicalize(self.path())?;
        let dir = path.ancestors().find(|above| above.is_dir());
        Ok(dir.unwrap_or(&path).to_owned())
    }

    /// Makes `to` another name of the file here.
    pub(in crate::files) fn link_at(&self, to: &Place) -> Result<(), Stop> {
        let to = to.path();
        let made = fs::hard_link(self.path(), &to);
        Ok(made.map_err(|error| why(&to, Act::Make, error))?)
    }

    /// A time that is not given stays what it is.
    pub(in crate::files) fn set_times(
        &self,
        modified: Option<i64>,
        accessed: Option<i64>,
    ) -> Result<(), Stop> {
        self.stat(true)?;
        let mut times = FileTimes::new();
        if let Some(modified) = modified {
            times = times.set_modified(time_of(modified)?);
        }
        if let Some(accessed) = accessed {
            times = times.set_accessed(time_of(accessed)?);
        }
        let mut options = OpenOptions::new();
        options
            .access_mode(WRITE_ATTRIBUTES)
            .custom_flags(BACKUP_SEMANTICS | self.flags());
        Ok(options.open(self.path())?.set_times(times)?)
    }

    /// Removes a file, a link, or an empty directory.
    pub(in crate::files) fn remove(&self) -> Result<(), Stop> {
        if self.last() == b"." {
            return Err(Errno::INVAL.into());
        }
        let path = self.path();
        let info = fs::symlink_metadata(&path);
        let info = info.map_err(|error| why(&path, Act::Reach, error))?;
        let file = info.file_type();
        Ok(though_read_only(&path, || {
            match file.is_dir() || file.is_symlink_dir() {
                true => fs::remove_dir(&path),
                false => fs::remove_file(&path),
            }
        })?)
    }

    /// Removes what is here with everything under it, and no link's target.
    pub(in crate::files) fn remove_all(&self) -> Result<(), Stop> {
        match self.remove() {
            Err(Stop::Fault(Fault::Os(error))) => match error.kind() {
                ErrorKind::NotFound => Ok(()),
                ErrorKind::DirectoryNotEmpty => Ok(fs::remove_dir_all(self.path())?),
                _ => Err(error.into()),
            },
            removed => removed,
        }
    }
}

/// A time in nanoseconds since 1970, of which Windows keeps the hundreds.
fn time_of(at: i64) -> Result<SystemTime, Errno> {
    let at = at.saturating_sub(at.rem_euclid(100));
    let from_1970 = Duration::from_nanos(at.unsigned_abs());
    let time = match at < 0 {
        true => UNIX_EPOCH.checked_sub(from_1970),
        false => UNIX_EPOCH.checked_add(from_1970),
    };
    time.ok_or(Errno::INVAL)
}

/// The bit that lets the owner write is the one that Windows has, for the
/// file that a link leads to.
pub(super) fn chmod(place: &Place, mode: u32) -> Result<(), Stop> {
    place.stat(true)?;
    let path = place.path();
    // The call that sets it changes a link itself. Beneath a directory none is
    // here, and one that takes the name's place now is not followed.
    let path = match place.dir.is_none() && fs::symlink_metadata(&path)?.is_symlink() {
        true => fs::canonicalize(&path)?,
        false => path,
    };
    Ok(set_read_only(&path, mode & 0o200 == 0)?)
}

/// Where a file's owner has no number.
pub(super) const OWNERLESS: Option<&str> = Some(TARGET);

pub(super) fn chown(_: &Place, _: (u32, u32), _: bool) -> Result<(), Stop> {
    Ok(())
}

pub(super) fn owner_name(_: u32, _: bool) -> Option<String> {
    None
}

/// The octets of the disk that a path is on, those free, and those free to this
/// user. A user with a quota has that for the size of the disk, and is told of
/// no more that is free.
pub(super) fn usage(disk: &Disk, path: &str) -> Did<[u64; 3]> {
    let said = disk.at(&disk.native(path)?, Slash::Directory, |place| {
        // What cannot be read is not asked about, as on Unix, and a link that
        // is not to be followed is met.
        place.open(How::Read)?;
        // Windows takes a share, and the root of a disk, with a `\` after it.
        let dir = place.directory()?.join("");
        let dir = dir.to_str().ok_or(Errno::INVAL)?;
        let (mut available, mut total, mut free) = (0, 0, 0);
        GetDiskFreeSpaceEx(
            Some(dir),
            Some(&mut available),
            Some(&mut total),
            Some(&mut free),
        )
        .map_err(|error| Fault::Step("statfs", os_error(error)))?;
        Ok([total, free.min(total), available])
    });
    said.map_err(|fault| disk.failure(OPEN, path, &fault))
}

/// A lock of an open file, which it lets go of when it is dropped.
pub(super) type Taken = FileGuard<Shared<File>>;

/// Makes the open file's lock on some octets this one (`LockFileEx`). A `length`
/// of 0 is every octet from `start` on.
///
/// Windows keeps each lock apart, where Unix has one for each octet. It lets go
/// of one by the octets that it was taken on and of no part of it, and an
/// exclusive one is refused while this same file has another lock there. So a
/// lock is changed only once it is let go of.
pub(super) fn lock(named: &mut Named, lock: Lock, start: i64, length: i64) -> Did<bool> {
    let octet = |at: i64| usize::try_from(at).unwrap_or(usize::MAX);
    let start_at = octet(start);
    let end = match length {
        0 => usize::MAX,
        length => octet(start.saturating_add(length)),
    };
    let mode = match lock {
        Lock::None => return unlock(named, start_at, end),
        Lock::Shared => Mode::Shared,
        Lock::Exclusive => Mode::Exclusive,
    };
    let is_this =
        |has: &Taken| has.lock_type() == mode && has.offset() <= start_at && end <= has.range().end;
    if named.locks.iter().any(is_this) {
        return Ok(true);
    }
    match file_guard::try_lock(named.file.clone(), mode, start_at, end - start_at) {
        Ok(taken) => {
            named.locks.push(taken);
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(false),
        Err(error) => named.did("lock", Err(error)),
    }
}

/// Lets go of the locks on the octets from `start` up to `end`, or of none when
/// one of them is on others too.
fn unlock(named: &mut Named, start: usize, end: usize) -> Did<bool> {
    let is_within = |has: &Taken| start <= has.offset() && has.range().end <= end;
    let is_apart = |has: &Taken| has.range().end <= start || end <= has.offset();
    if !named
        .locks
        .iter()
        .all(|has| is_within(has) || is_apart(has))
    {
        return Err(IoError::Unsupported {
            operation: "fs.unlock on a part of a lock".into(),
            target: TARGET.into(),
        });
    }
    named.locks.retain(|has| !is_within(has));
    Ok(true)
}

pub(in crate::files) fn read_at(file: &File, octets: &mut [u8], at: u64) -> Io<usize> {
    file.seek_read(octets, at)
}

pub(in crate::files) fn write_at(file: &File, octets: &[u8], at: u64) -> Io<usize> {
    file.seek_write(octets, at)
}

/// A file that was opened to be read, or a directory, has nothing to sync, and
/// Windows refuses to.
pub(in crate::files) fn sync(file: &File, _: bool) -> Io<()> {
    match file.sync_all() {
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Ok(()),
        done => done,
    }
}

/// A path as [`Place::whole`] and [`Place::beneath`] take it.
pub(in crate::files) fn slashed(path: &str) -> Cow<'_, str> {
    paths::slashed(path).into()
}

/// The names of a path as a search takes them.
pub(in crate::files) fn names(names: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>, Fault> {
    paths::names(names).ok_or(Fault::Escapes)
}

/// The machine's directory for temporary files.
pub(in crate::files) fn temp_dir() -> Vec<u8> {
    let dir = shown(std::env::temp_dir().into_os_string());
    match std::str::from_utf8(&dir) {
        Ok(path) => paths::trimmed(path).0.as_bytes().to_vec(),
        Err(_) => dir,
    }
}

pub(in crate::files) fn current_dir() -> Io<Vec<u8>> {
    Ok(shown(std::env::current_dir()?.into_os_string()))
}

/// The directory for temporary files is this user's alone already.
pub(super) fn make_private_dir(path: &str) -> Io<()> {
    fs::create_dir(path)
}

/// The directory that temporary ones are made in, when it is known to be
/// there.
pub(super) fn reached(dir: String) -> Did<String> {
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::disk::Disk;
    use crate::files::{Access, Backend, WriteMode};
    use crate::io_error::At;

    /// A directory of a test's own, and the disk seen from it.
    struct Tree(PathBuf, Disk);

    impl Tree {
        fn new(name: &str) -> Tree {
            let name = format!("nomi-windows-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("d")).unwrap();
            fs::write(dir.join("a"), "one").unwrap();
            fs::write(dir.join("d/in"), "in").unwrap();
            let disk = Disk::whole(dir.to_str());
            Tree(dir, disk)
        }

        fn write(&self, path: &str, mode: WriteMode, text: &str) -> Did<()> {
            let mut sink = self.1.create(path, mode)?;
            sink.write(0, text.as_bytes())?;
            sink.commit()
        }

        fn holds(&self, path: &str) -> String {
            fs::read_to_string(self.0.join(path)).unwrap()
        }

        fn mode(&self, path: &str) -> i64 {
            self.1.info(path, true).unwrap().mode
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_path_has_either_separator() {
        let tree = Tree::new("separators");
        let whole = paths::slashed(tree.0.to_str().unwrap());
        for path in [
            "d/in",
            r"d\in",
            &format!("{whole}/d/in"),
            &format!(r"{whole}\d\in"),
        ] {
            assert!(tree.1.open(path).is_ok(), "{path}");
        }
        assert_eq!(tree.1.current_dir().unwrap(), whole);
        let dir = tree.1.within("d").unwrap();
        assert_eq!(dir.current_dir().unwrap(), format!("{whole}/d"));
        for path in [
            "in",
            r".\in",
            &format!(r"{whole}\d\in"),
            &whole.to_uppercase(),
        ] {
            let did = dir.info(path, true);
            assert_eq!(did.is_ok(), path.len() != whole.len(), "{path}");
        }
        for path in [r"..\a", "C:in", "in:stream", "nul", "NUL.txt"] {
            let refused = matches!(dir.open(path), Err(IoError::InvalidPath { .. }));
            assert!(refused, "{path}");
        }
    }

    /// A name below a file is missing to Windows.
    #[test]
    fn what_is_below_a_file_says_so() {
        let tree = Tree::new("below");
        for (path, want) in [
            ("a/x", At::NotADirectory),
            ("a/x/y", At::NotADirectory),
            ("none/x", At::NotFound),
            ("none", At::NotFound),
        ] {
            let disk = &tree.1;
            let failures = [
                disk.open(path).err(),
                disk.create(path, WriteMode::ReplaceAtomically).err(),
                disk.list(path).err(),
                disk.info(path, true).err(),
                disk.create_dir(path, false).err(),
                disk.remove(path).err(),
                disk.rename("d", path).err(),
                disk.set_times(path, Some(0), None).err(),
            ];
            for (n, failure) in failures.into_iter().enumerate() {
                // What is not below anything that is missing can be made.
                let agrees = failure.map_or(path == "none", |x| x.is(want));
                assert!(agrees, "{path}, {n}");
            }
            let _ = disk.remove_all("none");
            tree.1.create_dir("d", true).unwrap();
        }
    }

    /// Windows says that a link to itself is no directory when it is listed.
    #[test]
    fn a_link_to_itself_says_so() {
        let tree = Tree::new("round");
        let disk = &tree.1;
        disk.symlink("round", "round").unwrap();
        for failure in [
            disk.list("round").err(),
            disk.list("round/x").err(),
            disk.open("round").err(),
            disk.info("round", true).err(),
            disk.create_dir("round/x", false).err(),
        ] {
            let failure = failure.unwrap();
            let is_loop = matches!(&failure, IoError::Other { code, .. } if &**code == "ELOOP");
            assert!(is_loop, "{failure:?}");
        }
    }

    /// Nothing is made where something is, a directory and a link included.
    #[test]
    fn a_name_that_is_taken_says_so() {
        let tree = Tree::new("taken");
        let disk = &tree.1;
        disk.symlink("up", "..").unwrap();
        disk.symlink("nowhere", "missing").unwrap();
        disk.symlink("round", "round").unwrap();
        let dir = disk.within(".").unwrap();
        for path in ["a", "d", "up", "nowhere", "round"] {
            let failures = [
                disk.create(path, WriteMode::New).err(),
                disk.create_dir(path, false).err(),
                disk.symlink(path, "a").err(),
                disk.symlink(path, "d").err(),
                disk.link(path, "a").err(),
                dir.create(path, WriteMode::New).err(),
                dir.create_dir(path, false).err(),
                dir.symlink(path, "a").err(),
                dir.link(path, "a").err(),
            ];
            for (n, failure) in failures.into_iter().enumerate() {
                let failure = failure.unwrap();
                assert!(failure.is(At::AlreadyExists), "{path}, {n}: {failure:?}");
            }
        }
        let long = "n".repeat(300);
        for failure in [
            disk.open(&long).err(),
            disk.create(&long, WriteMode::New).err(),
            disk.info(&long, false).err(),
            disk.rename("d", &long).err(),
            disk.create_dir(&long, true).err(),
        ] {
            let failure = failure.unwrap();
            let is_long =
                matches!(&failure, IoError::Other { code, .. } if &**code == "ENAMETOOLONG");
            assert!(is_long, "{failure:?}");
        }
    }

    #[test]
    fn a_read_only_file_is_not_written_and_gives_way() {
        let tree = Tree::new("read-only");
        assert_eq!(tree.mode("a"), 0o666);
        assert_eq!(tree.mode("d"), 0o777);
        tree.1.set_mode("a", 0o444).unwrap();
        assert_eq!(tree.mode("a"), 0o444);
        let refused = tree.write("a", WriteMode::Replace, "two").err().unwrap();
        assert!(refused.is(At::PermissionDenied), "{refused:?}");
        let refused = tree.1.open_file("a", Access::ReadWrite).err().unwrap();
        assert!(refused.is(At::PermissionDenied), "{refused:?}");
        // It keeps its permissions when another takes its place.
        tree.write("a", WriteMode::ReplaceAtomically, "two")
            .unwrap();
        assert_eq!((tree.holds("a"), tree.mode("a")), ("two".into(), 0o444));
        fs::write(tree.0.join("b"), "three").unwrap();
        tree.1.rename("b", "a").unwrap();
        assert_eq!((tree.holds("a"), tree.mode("a")), ("three".into(), 0o666));
        for path in ["a", "d"] {
            tree.1.set_mode(path, 0).unwrap();
        }
        tree.1.remove("a").unwrap();
        tree.1.remove_all("d").unwrap();
        assert!(tree.1.list(".").unwrap().is_empty());
    }

    #[test]
    fn a_file_that_is_open_is_moved_and_removed() {
        let tree = Tree::new("open");
        let mut open = tree.1.open_file("a", Access::ReadWrite).unwrap();
        tree.1.rename("a", "b").unwrap();
        tree.1.remove("b").unwrap();
        open.write_at(0, 0, b"One").unwrap();
        assert_eq!(open.read_at(0, 10).unwrap(), b"One");
        assert!(tree.1.info("b", true).is_err());
    }

    #[test]
    fn a_directory_stays_where_it_is_until_it_is_let_go_of() {
        let tree = Tree::new("held");
        let dir = tree.1.within("d").unwrap();
        dir.create_dir("e", false).unwrap();
        for moved in ["d", "."] {
            let to = tree.0.with_extension("moved");
            assert!(fs::rename(tree.0.join(moved), to).is_err(), "{moved}");
        }
        assert!(tree.1.remove_all("d").is_err());
        assert!(dir.list(".").is_ok());
        drop(dir);
        tree.1.rename("d", "e").unwrap();
        tree.1.remove_all("e").unwrap();
    }

    #[test]
    fn a_lock_on_a_whole_file_keeps_out_another_handle() {
        let tree = Tree::new("lock");
        let mut handles = ["a", "a"].map(|path| {
            let opened = tree.1.open_file(path, Access::ReadWrite);
            opened.unwrap()
        });
        for (handle, lock, taken) in [
            (0, Lock::Shared, true),
            (1, Lock::Shared, true),
            (1, Lock::None, true),
            (0, Lock::Shared, true),
            // It changes its own once it has let go of it.
            (0, Lock::Exclusive, false),
            (0, Lock::None, true),
            (0, Lock::Exclusive, true),
            (1, Lock::Shared, false),
            (0, Lock::None, true),
            (0, Lock::None, true),
            (1, Lock::Exclusive, true),
        ] {
            let got = handles[handle].lock(lock, 0, 0).unwrap();
            assert_eq!(got, taken, "{handle} {lock:?}");
        }
    }

    /// The octets that SQLite locks are past the end of most databases.
    #[test]
    fn a_lock_on_some_octets_keeps_out_another_handle_there_alone() {
        let tree = Tree::new("ranges");
        let mut handles = ["a", "a"].map(|path| {
            let opened = tree.1.open_file(path, Access::ReadWrite);
            opened.unwrap()
        });
        let far = 1 << 40;
        for (what, handle, lock, start, length, taken) in [
            ("exclusive", 0, Lock::Exclusive, 0, 10, true),
            ("the same octets", 1, Lock::Exclusive, 0, 10, false),
            ("shared on some of them", 1, Lock::Shared, 9, 5, false),
            ("the next ten", 1, Lock::Exclusive, 10, 10, true),
            ("all of them", 0, Lock::Exclusive, 0, 0, false),
            ("past the end", 0, Lock::Exclusive, far, 0, true),
            ("one among those", 1, Lock::Shared, far + 7, 1, false),
            ("the last of all", 1, Lock::Shared, i64::MAX, 0, false),
            ("no lock to let go of", 0, Lock::None, 50, 10, true),
            ("let go of two", 0, Lock::None, 0, 0, true),
            ("the first", 1, Lock::Shared, 0, 10, true),
            ("shared beside it", 0, Lock::Shared, 0, 10, true),
            ("exclusive beside shared", 0, Lock::Exclusive, 0, 10, false),
            ("the next ten still", 0, Lock::Shared, 10, 1, false),
        ] {
            let got = handles[handle].lock(lock, start, length).unwrap();
            assert_eq!(got, taken, "{what}");
        }
        // A part of a lock stays, and so does the lock.
        let part = handles[1].lock(Lock::None, 10, 5);
        assert!(matches!(part, Err(IoError::Unsupported { .. })));
        assert!(!handles[0].lock(Lock::Shared, 12, 1).unwrap());
    }

    /// Unix keeps a lock from other locks alone.
    #[test]
    fn a_lock_keeps_out_what_is_read_and_written() {
        let tree = Tree::new("mandatory");
        let open = || tree.1.open_file("a", Access::ReadWrite).unwrap();
        let (mut one, mut other) = (open(), open());
        let is_busy = |error: Option<IoError>| matches!(error, Some(IoError::Other { code, .. }) if &*code == "EBUSY");
        assert!(one.lock(Lock::Exclusive, 0, 1).unwrap());
        assert!(is_busy(other.read_at(0, 3).err()));
        assert!(is_busy(other.write_at(0, 0, b"O").err()));
        assert_eq!(other.read_at(1, 2).unwrap(), b"ne");
        one.write_at(0, 0, b"O").unwrap();
        assert_eq!(one.read_at(0, 3).unwrap(), b"One");
        assert!(one.lock(Lock::None, 0, 1).unwrap());
        // A shared one keeps out every write, that of its own handle too.
        assert!(one.lock(Lock::Shared, 0, 1).unwrap());
        assert_eq!(other.read_at(0, 3).unwrap(), b"One");
        assert!(is_busy(one.write_at(0, 0, b"o").err()));
    }

    /// .NET asks Windows for the size of a drive too.
    #[test]
    fn a_disk_has_the_size_that_powershell_prints() {
        let tree = Tree::new("usage");
        let disk = &tree.1;
        disk.symlink("to", "a").unwrap();
        let drive = tree.0.to_str().unwrap()[..3].to_owned();
        let asks = format!("[IO.DriveInfo]::new('{drive}').TotalSize");
        let said = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &asks])
            .output();
        let said = String::from_utf8(said.unwrap().stdout).unwrap();
        let dir = disk.within("d").unwrap();
        for (path, usage) in [
            (".", disk.disk_usage(".")),
            ("a", disk.disk_usage("a")),
            ("to", disk.disk_usage("to")),
            (&*drive, disk.disk_usage(&drive)),
            (". of d", dir.disk_usage(".")),
            ("in of d", dir.disk_usage("in")),
        ] {
            let [total, free, available] = usage.unwrap();
            assert_eq!(total.to_string(), said.trim(), "{path}");
            assert!(
                total >= free && free >= available && available > 0,
                "{path}"
            );
        }
        let missing = disk.disk_usage("none").err().unwrap();
        assert!(missing.is(At::NotFound), "{missing:?}");
    }

    #[test]
    fn what_is_said_of_a_file_is_what_windows_keeps() {
        let tree = Tree::new("info");
        let info = tree.1.info("a", true).unwrap();
        assert_eq!((info.kind, info.size), (Kind::File, 3));
        assert!(info.created.is_some() && info.accessed.is_some());
        assert!(info.changed.is_none() && info.owner.is_none());
        tree.1.link("b", "a").unwrap();
        let other = tree.1.info("b", true).unwrap();
        assert_eq!((other.links, other.id), (Some(2), info.id));
        // A time is kept in hundreds of nanoseconds, and none is lost by it.
        tree.1
            .set_times("a", Some(-1), Some(1_234_567_891))
            .unwrap();
        let info = tree.1.info("a", true).unwrap();
        assert_eq!(info.modified, Int::from(-100_i64));
        assert_eq!(info.accessed, Some(Int::from(1_234_567_800_i64)));
        assert!(tree.1.info("NUL", true).unwrap().kind == Kind::Other);
    }
}
