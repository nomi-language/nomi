//! What Unix and a WASI host have in common: an operation is one call of the
//! operating system on a name in an open directory, through `rustix`.

use std::ffi::OsString;
use std::fs::File;
use std::io::{ErrorKind, Result as Io};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use nomi_num::Int;
use rustix::fs::{
    fstat, linkat, mkdirat, openat, readlinkat, renameat, statat, symlinkat, unlinkat, utimensat,
    AtFlags, Dir, FileType, Mode, OFlags, Timespec, Timestamps, CWD, UTIME_OMIT,
};
use rustix::io::retry_on_intr;

use super::system::{self, OsStrExt, OsStringExt};
use super::How;
use crate::files::beneath::{Fault, Stop};
use crate::files::{Info, Kind};

pub(in crate::files) use rustix::fs::Stat;
pub(in crate::files) use rustix::io::Errno;

/// An open directory that names are found in.
pub(in crate::files) type Entered = OwnedFd;

/// Nanoseconds since 1970.
pub(super) fn moment(seconds: i64, nanos: i64) -> Int {
    &(&Int::from(seconds) * &Int::from(1_000_000_000_i64)) + &Int::from(nanos)
}

fn kind_of(file: FileType) -> Kind {
    match file {
        FileType::RegularFile => Kind::File,
        FileType::Directory => Kind::Directory,
        FileType::Symlink => Kind::Symlink,
        _ => Kind::Other,
    }
}

pub(in crate::files) fn kind(info: &Stat) -> Kind {
    kind_of(FileType::from_raw_mode(info.st_mode as _))
}

/// The device, and the file's number on it.
pub(in crate::files) fn id(info: &Stat) -> Option<(u64, u64)> {
    let device: u64 = info.st_dev as _;
    // macOS numbers a device with 32 bits.
    let device = match cfg!(target_os = "macos") {
        true => device & u64::from(u32::MAX),
        false => device,
    };
    Some((device, info.st_ino))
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

/// The permissions that one which takes the place of this file is given.
// A mode is a `u32` already but on macOS, where it is a `u16`.
#[allow(clippy::useless_conversion)]
pub(in crate::files) fn permissions(info: &Stat) -> u32 {
    u32::from(info.st_mode) & 0o777
}

pub(in crate::files) fn info(info: Stat) -> Info {
    let [modified, accessed, changed] = system::times(&info);
    Info {
        kind: kind(&info),
        size: info.st_size.unsigned_abs(),
        mode: system::mode(&info),
        modified,
        accessed: Some(accessed),
        changed: Some(changed),
        created: created(&info),
        links: Some(info.st_nlink as _),
        id: id(&info),
        owner: system::owner(&info),
    }
}

/// What a system call answers, as an operation at a place does.
pub(super) fn done<T>(call: impl FnMut() -> rustix::io::Result<T>) -> Result<T, Stop> {
    Ok(retry_on_intr(call)?)
}

/// A name in an open directory.
pub(in crate::files) struct Place<'a> {
    pub(super) dir: BorrowedFd<'a>,
    pub(super) name: &'a [u8],
    /// Whether the operating system may not follow a link here.
    beneath: bool,
    /// Whether the path has a slash after the name, when it is not in it.
    pub(in crate::files) slash: bool,
}

impl<'a> Place<'a> {
    /// A path of the whole disk.
    pub(in crate::files) fn whole(path: &str) -> Place<'_> {
        Place {
            dir: CWD,
            name: path.as_bytes(),
            beneath: false,
            slash: false,
        }
    }

    pub(in crate::files) fn beneath(dir: &'a Entered, name: &'a [u8], slash: bool) -> Place<'a> {
        Place {
            dir: dir.as_fd(),
            name,
            beneath: true,
            slash,
        }
    }

    /// Whether both have the same name.
    pub(in crate::files) fn is_named_as(&self, other: &Place) -> bool {
        self.name == other.name
    }

    /// What a link here leads to, or `None` when none is here.
    fn target(&self) -> Option<Vec<u8>> {
        self.read_link().ok()
    }

    /// Asks to go on at the target when a link is here, and says `error` when
    /// none is.
    pub(in crate::files) fn link_or(&self, error: Errno) -> Stop {
        self.target().map_or_else(|| error.into(), Stop::Link)
    }

    /// The flags of a call that acts on what a link here leads to. When the
    /// call may not follow the link itself, this asks to go on at the target.
    pub(super) fn followed(&self) -> Result<AtFlags, Stop> {
        if !self.beneath {
            return Ok(AtFlags::empty());
        }
        match self.target() {
            Some(target) => Err(Stop::Link(target)),
            None => Ok(AtFlags::SYMLINK_NOFOLLOW),
        }
    }

    pub(in crate::files) fn open(&self, how: How) -> Result<File, Stop> {
        let new = OFlags::CREATE | OFlags::EXCL;
        let (flags, mode) = match how {
            How::Read => (OFlags::RDONLY, 0),
            How::ReadWrite => (OFlags::RDWR, 0),
            How::Create => (OFlags::RDWR | OFlags::CREATE, 0o644),
            How::Replace => (OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC, 0o644),
            How::Append => (OFlags::WRONLY | OFlags::CREATE | OFlags::APPEND, 0o644),
            How::New => (OFlags::WRONLY | new, 0o644),
            How::Temporary => (OFlags::RDWR | new, 0o600),
        };
        let mut flags = flags | OFlags::CLOEXEC;
        flags.set(OFlags::NOFOLLOW, self.beneath);
        let mode = Mode::from_raw_mode(mode);
        let opened = retry_on_intr(|| openat(self.dir, self.name, flags, mode));
        // A file that is to be new does not take the place of a link's target.
        let follows = self.beneath && !flags.contains(new);
        match opened {
            // What a system says of a link.
            Err(error @ (Errno::LOOP | Errno::MLINK | Errno::NOTDIR)) if follows => {
                Err(self.link_or(error))
            }
            opened => Ok(opened?.into()),
        }
    }

    /// Opens a directory, and no link to one, to find a name in it.
    pub(in crate::files) fn enter(&self) -> Result<Entered, Stop> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::DIRECTORY;
        let entered = retry_on_intr(|| openat(self.dir, self.name, flags, Mode::empty()));
        entered.map_err(|error| match error {
            Errno::LOOP | Errno::MLINK | Errno::NOTDIR => self.link_or(error),
            // What some systems say of a socket.
            error if error == Errno::NOTSUP || error == Errno::OPNOTSUPP => Errno::NOTDIR.into(),
            error => error.into(),
        })
    }

    /// Opens the directory here, or the one that a link here leads to, for
    /// paths beneath it.
    pub(in crate::files) fn anchor(&self) -> Result<Entered, Stop> {
        let dir = self.open(How::Read)?;
        match kind(&fstat(&dir)?) {
            Kind::Directory => Ok(dir.into()),
            _ => Err(Fault::no_directory().into()),
        }
    }

    pub(in crate::files) fn stat(&self, follow: bool) -> Result<Stat, Stop> {
        let flags = match follow {
            true => self.followed()?,
            false => AtFlags::SYMLINK_NOFOLLOW,
        };
        done(|| statat(self.dir, self.name, flags))
    }

    pub(in crate::files) fn entries(&self) -> Result<Vec<(Vec<u8>, Kind)>, Stop> {
        let mut dir = Dir::new(self.open(How::Read)?)?;
        let read = entries(&mut dir);
        Ok(read.map_err(|error| Fault::Step("readdirent", error.into()))?)
    }

    pub(in crate::files) fn make_dir(&self) -> Io<()> {
        let mode = Mode::from_raw_mode(0o755);
        Ok(retry_on_intr(|| mkdirat(self.dir, self.name, mode))?)
    }

    pub(in crate::files) fn rename_to(&self, to: &Place) -> Result<(), Stop> {
        let moved = retry_on_intr(|| renameat(self.dir, self.name, to.dir, to.name));
        Ok(moved.map_err(|error| unmoved(error, self, to))?)
    }

    /// Makes a link here. A system that asks whether it leads to a directory
    /// has `_is_dir` to say so.
    pub(in crate::files) fn symlink(
        &self,
        target: &str,
        _is_dir: impl Fn() -> bool,
    ) -> Result<(), Stop> {
        done(|| symlinkat(target, self.dir, self.name))
    }

    pub(in crate::files) fn read_link(&self) -> Result<Vec<u8>, Stop> {
        let target = done(|| readlinkat(self.dir, self.name, Vec::new()))?;
        Ok(target.into_bytes())
    }

    /// Makes `to` another name of the file here.
    pub(in crate::files) fn link_at(&self, to: &Place) -> Result<(), Stop> {
        done(|| linkat(self.dir, self.name, to.dir, to.name, AtFlags::empty()))
    }

    /// A time that is not given stays what it is.
    pub(in crate::files) fn set_times(
        &self,
        modified: Option<i64>,
        accessed: Option<i64>,
    ) -> Result<(), Stop> {
        let time = |at: Option<i64>| {
            const SECOND: i64 = 1_000_000_000;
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
        let flags = self.followed()?;
        done(|| utimensat(self.dir, self.name, &times, flags))
    }

    fn unlink(&self, flags: AtFlags) -> rustix::io::Result<()> {
        retry_on_intr(|| unlinkat(self.dir, self.name, flags))
    }

    /// Removes a file, or an empty directory.
    pub(in crate::files) fn remove(&self) -> Result<(), Stop> {
        let Err(file) = self.unlink(AtFlags::empty()) else {
            return Ok(());
        };
        match self.unlink(AtFlags::REMOVEDIR) {
            // It is no directory, so the file's error is what went wrong.
            Err(Errno::NOTDIR) => Err(file.into()),
            removed => Ok(removed?),
        }
    }

    /// Removes what is here with everything under it, and no link's target.
    pub(in crate::files) fn remove_all(&self) -> Result<(), Stop> {
        Ok(self.remove_tree()?)
    }

    /// `removeAllFrom` in os/removeall_at.go.
    fn remove_tree(&self) -> rustix::io::Result<()> {
        let failed = match self.unlink(AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => return Ok(()),
            // What a system says of a directory, and of a name in a directory
            // that may not be written, which can be one of a directory.
            Err(error @ (Errno::ISDIR | Errno::PERM | Errno::ACCESS)) => error,
            Err(error) => return Err(error),
        };
        let mut why = None;
        match self.enter() {
            Ok(dir) => {
                let mut dir = Dir::new(dir)?;
                let names = match entries(&mut dir) {
                    Err(Errno::NOENT) => return Ok(()),
                    names => names?,
                };
                for (name, _) in names {
                    let under = Place {
                        dir: dir.fd()?,
                        name: &name,
                        beneath: true,
                        slash: false,
                    };
                    if let Err(error) = under.remove_tree() {
                        why.get_or_insert(error);
                    }
                }
            }
            Err(Stop::Fault(Fault::Os(error))) => match Errno::from_io_error(&error) {
                Some(Errno::NOENT) => return Ok(()),
                Some(Errno::NOTDIR) => return Err(failed),
                error => why = error,
            },
            Err(_) => why = Some(failed),
        }
        match self.unlink(AtFlags::REMOVEDIR) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(why.unwrap_or(error)),
        }
    }
}

/// The names in a directory and what each is, in no order.
fn entries(dir: &mut Dir) -> rustix::io::Result<Vec<(Vec<u8>, Kind)>> {
    let mut found = Vec::new();
    while let Some(entry) = dir.read() {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        // One without a number is of a file that is gone, but on a WASI host,
        // which may number none.
        let is_gone = entry.ino() == 0 && cfg!(unix);
        if matches!(name, b"." | b"..") || is_gone {
            continue;
        }
        let kind = match entry.file_type() {
            FileType::Unknown => match statat(dir.fd()?, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(info) => kind(&info),
                Err(Errno::NOENT) => continue,
                Err(error) => return Err(error),
            },
            known => kind_of(known),
        };
        found.push((name.to_vec(), kind));
    }
    Ok(found)
}

/// Why `from` was not moved to `to`, when a system says `error`. A directory
/// moved over a file inside it goes into itself, which is what Linux says, and
/// the file is no directory, which is what macOS says. Both say the second of a
/// file that is elsewhere, so a program gets that one.
fn unmoved(error: Errno, from: &Place, to: &Place) -> Errno {
    let in_the_way = || match to.stat(false) {
        Ok(info) => kind(&info) != Kind::Directory,
        Err(Stop::Fault(Fault::Os(error))) => error.kind() == ErrorKind::NotADirectory,
        Err(_) => false,
    };
    let mut names = from.name.split(|&octet| octet == b'/');
    let last = names.rfind(|name| !name.is_empty());
    // macOS says the same of a `.`, which may not be moved anywhere.
    let may_move = !matches!(last, Some(b"." | b".."));
    let is_directory = || from.stat(false).is_ok_and(|x| kind(&x) == Kind::Directory);
    match error == Errno::INVAL && may_move && is_directory() && in_the_way() {
        true => Errno::NOTDIR,
        false => error,
    }
}

/// Makes a directory of the whole disk with those above it, but for the ones
/// that are there.
pub(in crate::files) fn make_dirs(path: &str) -> Io<()> {
    system::builder(0o755).recursive(true).create(path)
}

/// Makes a directory that is this user's alone.
pub(in crate::files) fn make_private_dir(path: &str) -> Io<()> {
    system::builder(0o700).create(path)
}

pub(in crate::files) fn read_at(file: &File, octets: &mut [u8], at: u64) -> Io<usize> {
    Ok(rustix::io::pread(file, octets, at)?)
}

pub(in crate::files) fn write_at(file: &File, octets: &[u8], at: u64) -> Io<usize> {
    Ok(rustix::io::pwrite(file, octets, at)?)
}

/// On macOS both wait for the drive to write its cache, where Go's
/// `sync_data` does not.
pub(in crate::files) fn sync(file: &File, data_only: bool) -> Io<()> {
    match data_only {
        true => file.sync_data(),
        false => file.sync_all(),
    }
}

/// A path as [`Place::whole`] and [`Place::beneath`] take it.
pub(in crate::files) fn slashed(path: &str) -> std::borrow::Cow<'_, str> {
    path.into()
}

pub(in crate::files) fn is_rooted(path: &str) -> bool {
    path.starts_with('/')
}

/// `path` from the directory `cwd`. It is as written: a `..` after a link
/// leaves the directory it leads to.
pub(in crate::files) fn join(cwd: &str, path: &str) -> String {
    match is_rooted(path) {
        true => path.to_owned(),
        false => format!("{cwd}/{path}"),
    }
}

pub(in crate::files) use crate::path::clean;

/// What is left of `path` after the directory `root`, when it starts with it.
pub(in crate::files) fn after<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    path.strip_prefix(root)
}

/// The names of a path as a search takes them.
pub(in crate::files) fn names(names: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>, Fault> {
    Ok(names)
}

/// The machine's directory for temporary files.
pub(in crate::files) fn temp_dir() -> Vec<u8> {
    let dir = std::env::var_os("TMPDIR").filter(|dir| !dir.is_empty());
    dir.map_or_else(|| b"/tmp".to_vec(), OsString::into_vec)
}

/// The process's working directory. `$PWD` keeps the symlinks a shell went
/// through.
pub(in crate::files) fn current_dir() -> Io<Vec<u8>> {
    let shell = std::env::var_os("PWD").filter(|dir| dir.as_bytes().starts_with(b"/"));
    let same = |dir: &OsString| {
        let info = |dir: &[u8]| rustix::fs::stat(dir).map(|x| (x.st_dev, x.st_ino));
        info(b".").is_ok_and(|here| info(dir.as_bytes()) == Ok(here))
    };
    let dir = match shell.filter(same) {
        Some(dir) => dir,
        None => std::env::current_dir()?.into_os_string(),
    };
    Ok(dir.into_vec())
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;

    use super::*;
    use crate::files::disk::Disk;
    use crate::files::Backend;
    use crate::io_error::{At, IoError};

    /// What Linux says of a directory moved to any path inside it is EINVAL.
    #[test]
    fn a_directory_moved_over_a_file_inside_it_needs_a_directory_there() {
        let base = std::env::temp_dir().join(format!("nomi-into-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("d/c")).unwrap();
        for file in ["a", "d/file", "d/c/file"] {
            fs::write(base.join(file), "").unwrap();
        }
        let whole = Disk::whole(Some(base.to_str().unwrap()));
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
}
