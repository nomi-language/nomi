//! std's `fs/host`: each crossing into a file system, and the `io.File` one
//! opens.
//!
//! A function acts through the [`FileSystem`] it is handed. That is the
//! operating system's ([`disk`]), one in memory ([`memory`]), or either
//! confined to a directory. Each checks its paths first, then that the
//! directory it is confined to was not let go of.
//!
//! A call that waits for the disk holds its thread until the disk answers.

#[cfg(any(unix, windows, target_os = "wasi"))]
mod beneath;
#[cfg(any(unix, windows, target_os = "wasi"))]
mod disk;
mod memory;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod ofd;

use std::borrow::Cow;
use std::sync::Mutex;

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Map, Opaque, Shared, Str, Value};

use crate::ask::{begin, Operation, Turn, Wants};
use crate::encoding::hex_encode;
use crate::io_error::{reply, settle, text, At, Did, IoError, CLOSED};
use crate::json::put;
use crate::streams::{locked, Input, Reader, CHUNK, MOST};
use crate::value::{wrapped, Answer};
use crate::writers::{Sink, Writer};
use crate::{argument, fault, random, Acting, Context, Reply};
use memory::{Act, Memory, View};

/// std::fs's `WriteMode`, in the order it declares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WriteMode {
    Replace,
    ReplaceAtomically,
    Append,
    New,
}

/// std::fs's `Access`, in the order it declares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Read,
    ReadWrite,
    /// Makes the file when it is missing.
    Create,
}

/// What a handle's lock on some bytes becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lock {
    None,
    Shared,
    Exclusive,
}

/// std::fs's `Kind`, in the order it declares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    File,
    Directory,
    Symlink,
    Other,
}

/// What a file system says of a file. A field is `None` when it keeps none.
/// A time is in nanoseconds since 1970.
struct Info {
    kind: Kind,
    size: u64,
    mode: i64,
    modified: Int,
    accessed: Option<Int>,
    changed: Option<Int>,
    created: Option<Int>,
    links: Option<u64>,
    /// The device, and the file's number on it.
    id: Option<(u64, u64)>,
    /// The user and the group.
    owner: Option<(u64, u64)>,
}

impl Info {
    fn fields(self) -> Vec<Option<Int>> {
        let (device, number) = self.id.unzip();
        let (user, group) = self.owner.unzip();
        vec![
            Some((self.kind as i64).into()),
            Some(self.size.into()),
            Some(self.modified),
            Some(self.mode.into()),
            self.accessed,
            self.changed,
            self.created,
            self.links.map(Int::from),
            device.map(Int::from),
            number.map(Int::from),
            user.map(Int::from),
            group.map(Int::from),
        ]
    }
}

/// A file system. Every path it is given is one a file can have.
trait Backend: Send + Sync {
    /// Tells it the program's time, before each operation.
    fn clock(&self, _now: i64) {}

    /// The memory that all of it is.
    fn sandbox(&self) -> Option<Shared<Memory>> {
        None
    }

    /// Whether a writer of a file holds back what it is given.
    fn buffers(&self) -> bool {
        true
    }

    fn open(&self, path: &str) -> Did<Box<dyn Input>>;
    fn create(&self, path: &str, mode: WriteMode) -> Did<Box<dyn Sink>>;
    fn open_file(&self, path: &str, access: Access) -> Did<Box<dyn Opened>>;
    fn sync_dir(&self, path: &str) -> Did<()>;
    /// Its entries by name, in the order of their octets.
    fn list(&self, path: &str) -> Did<Vec<(Vec<u8>, Kind)>>;
    fn create_dir(&self, path: &str, parents: bool) -> Did<()>;
    fn remove(&self, path: &str) -> Did<()>;
    fn remove_all(&self, path: &str) -> Did<()>;
    fn rename(&self, from: &str, to: &str) -> Did<()>;
    fn info(&self, path: &str, follow: bool) -> Did<Info>;
    /// Whether both paths lead to one file, whatever names it has. They do not
    /// when one leads to nothing. A sandbox notes no operation for it.
    fn is_same_file(&self, a: &str, b: &str) -> bool;
    fn symlink(&self, path: &str, target: &str) -> Did<()>;
    fn read_link(&self, path: &str) -> Did<String>;
    fn set_mode(&self, path: &str, mode: u32) -> Did<()>;
    fn set_times(&self, path: &str, modified: Option<i64>, accessed: Option<i64>) -> Did<()>;
    fn link(&self, path: &str, target: &str) -> Did<()>;
    fn set_owner(&self, path: &str, owner: (u32, u32), follow: bool) -> Did<()>;
    /// What it holds, what is free and what this program may use.
    fn disk_usage(&self, path: &str) -> Did<[u64; 3]>;
    fn owner_name(&self, id: u32, group: bool) -> Did<Option<String>>;
    /// What is under a directory, as a file system.
    fn within(&self, path: &str) -> Did<Shared<dyn Backend>>;
    fn temp_dir(&self) -> Did<String>;
    fn make_temp_dir(&self) -> Did<String>;
    fn current_dir(&self) -> Did<String>;
}

/// A file that is open for reads and writes at a place.
trait Opened: Send {
    /// Up to `max` octets, and none at the end.
    fn read_at(&mut self, at: u64, max: usize) -> Did<Vec<u8>>;
    fn write_at(&mut self, now: i64, at: u64, octets: &[u8]) -> Did<()>;
    fn truncate(&mut self, now: i64, size: u64) -> Did<()>;
    fn size(&mut self) -> Did<u64>;
    fn sync(&mut self, data_only: bool) -> Did<()>;
    /// Whether no other handle's lock is in the way. `length` is 0 for every
    /// octet from `start` on.
    fn lock(&mut self, lock: Lock, start: i64, length: i64) -> Did<bool>;
    fn close(&mut self) -> Did<()>;
}

/// std's `FileSystem`.
pub struct FileSystem {
    /// Or why no file is reached through it: the program let go of it, or the
    /// engine has none here. What is under a directory holds that open until
    /// the program lets go of it.
    backend: Mutex<Did<Shared<dyn Backend>>>,
    /// Whether `fs.open_dir` made it.
    confined: bool,
}

impl Opaque for FileSystem {
    fn type_name(&self) -> &str {
        "fs/host.FileSystem"
    }
}

impl FileSystem {
    fn of(backend: Did<Shared<dyn Backend>>, confined: bool) -> Shared<FileSystem> {
        Shared::new(FileSystem {
            backend: Mutex::new(backend),
            confined,
        })
    }

    /// The operating system's. A relative path is under `cwd`, or under the
    /// process's working directory.
    #[cfg(any(unix, windows, target_os = "wasi"))]
    pub fn disk(cwd: Option<String>) -> Shared<FileSystem> {
        FileSystem::of(Ok(Shared::new(disk::Disk::whole(cwd.as_deref()))), false)
    }

    #[cfg(not(any(unix, windows, target_os = "wasi")))]
    pub fn disk(_: Option<String>) -> Shared<FileSystem> {
        let why = Halt::unsupported("files on this operating system");
        FileSystem::of(Err(why.into()), false)
    }

    /// One in memory that holds these files, by their paths.
    pub fn memory(cwd: &str, now: i64, files: &[(String, Vec<u8>)]) -> Shared<FileSystem> {
        let memory = Memory::new(cwd, now);
        for (path, data) in files {
            memory.seed_file(path, data);
        }
        FileSystem::over(memory)
    }

    /// What one in memory holds now, by the path of each file.
    pub fn held(&self) -> Vec<(String, Vec<u8>)> {
        let memory = self.backend().ok().and_then(|x| x.sandbox());
        memory.map_or(Vec::new(), |x| x.files())
    }

    /// The path of each file whose contents were read in one in memory.
    pub fn read(&self) -> Vec<String> {
        let memory = self.backend().ok().and_then(|x| x.sandbox());
        memory.map_or(Vec::new(), |x| x.read())
    }

    fn over(memory: Memory) -> Shared<FileSystem> {
        FileSystem::of(Ok(Shared::new(View::whole(Shared::new(memory)))), false)
    }

    fn backend(&self) -> Did<Shared<dyn Backend>> {
        locked(&self.backend).clone()
    }

    /// What an operation on `paths` acts through.
    fn reach(&self, now: i64, paths: &[&str]) -> Did<Shared<dyn Backend>> {
        for path in paths {
            let reason = match path {
                &"" => "the path is empty",
                path if path.contains('\0') => "the path holds a NUL byte",
                _ => continue,
            };
            let path = (*path).into();
            return Err(IoError::InvalidPath { path, reason });
        }
        let backend = self.backend()?;
        backend.clock(now);
        Ok(backend)
    }

    /// Where a program that is to run in `dir` runs, or `None` for where this
    /// one does. A sandbox is no place for one.
    #[cfg(any(unix, windows))]
    pub(crate) fn working_dir(&self, now: i64, dir: &str) -> Option<String> {
        let dir = &*disk::system::slashed(dir);
        let asked = (!dir.is_empty()).then(|| dir.to_owned());
        if disk::system::is_rooted(dir) || self.sandbox().is_ok() {
            return asked;
        }
        match self.reach(now, &[]).and_then(|files| files.current_dir()) {
            Ok(here) => Some(disk::system::clean(&disk::system::join(&here, dir))),
            Err(_) => asked,
        }
    }

    fn sandbox(&self) -> Result<Shared<Memory>, Halt> {
        let sandbox = self.backend().ok().and_then(|x| x.sandbox());
        sandbox.ok_or_else(|| fault("std::fs::testing: the file system is not a sandbox"))
    }
}

/// A path of the system's as a program has it.
#[cfg(windows)]
pub(crate) fn slashed(path: &str) -> String {
    disk::system::slashed(path).into_owned()
}

/// What an error calls an operation: of the whole disk, and under a directory.
type Word = [&'static str; 2];

const OPEN: Word = ["open", "openat"];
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

/// What is left of an absolute path after the directory it is confined to, as it
/// is written, or `None` when it does not start with that directory.
fn inside(path: &str, is_root: impl Fn(&str) -> bool) -> Option<&str> {
    let slashes = path.match_indices('/').map(|(at, _)| at + 1);
    let mut ends = slashes.chain([path.len()]);
    let end = ends.find(|&end| is_root(&path[..end]))?;
    match path[end..].trim_start_matches('/') {
        "" => Some("."),
        inside => Some(inside),
    }
}

/// The error of a path that leaves the directory it is confined to.
fn escapes(path: &str) -> IoError {
    IoError::InvalidPath {
        path: path.into(),
        reason: "the path leads outside the directory it is confined to",
    }
}

/// The error of a temporary directory for what is confined to a directory,
/// since the temporary one would not be in it.
const NO_TEMP_DIR: IoError = IoError::Unsupported {
    operation: Cow::Borrowed("fs.make_temp_dir"),
    target: Cow::Borrowed("fs.within"),
};

/// The directory a path is in, or `None` for one without a directory part.
fn parent_of(path: &str) -> Option<&str> {
    let path = path.trim_end_matches('/');
    match path.rfind('/')? {
        0 => Some("/"),
        slash => Some(&path[..slash]),
    }
}

/// A path without the slashes at its end, but for the one that is all of it.
fn unslashed(path: &str) -> &str {
    match path.trim_end_matches('/') {
        "" => path,
        name => name,
    }
}

/// Whether the last name of a path is `.` or `..`. No operation removes or moves
/// a directory by such a name.
fn is_dot(path: &str) -> bool {
    matches!(unslashed(path).rsplit('/').next(), Some("." | ".."))
}

/// std's `File`: a file, and the place its next read or write is at.
struct File(Mutex<Option<OpenFile>>);

struct OpenFile {
    name: Str,
    file: Box<dyn Opened>,
    writable: bool,
    at: i64,
}

impl Opaque for File {
    fn type_name(&self) -> &str {
        "io.File"
    }
}

impl OpenFile {
    /// Checks that it may be written, and that `at` is a place a file has. An
    /// operating system's error for one that is not is `code`.
    fn place(&self, operation: &'static str, at: &Int, code: &str) -> Did<i64> {
        if !self.writable {
            return Err(IoError::at(At::PermissionDenied, &self.name));
        }
        self.known(operation, at, code)
    }

    fn known(&self, operation: &'static str, at: &Int, code: &str) -> Did<i64> {
        let past = || IoError::other(operation, &self.name, code);
        at.as_i64().ok_or_else(past)
    }

    /// Up to `max` octets, or `None` at the end. No file has a place past
    /// i64, and Linux refuses a read that asks for octets there.
    fn read(&mut self, at: &Int, max: &Int) -> Did<Option<Bytes>> {
        let Some(at) = at.as_i64().and_then(|at| u64::try_from(at).ok()) else {
            return Ok(None);
        };
        let mut most = usize::try_from(max.saturated()).unwrap_or(0);
        if most > MOST {
            // No more is set aside than the file holds.
            if let Ok(size) = self.file.size() {
                most = most.min(usize::try_from(size.saturating_sub(at)).unwrap_or(usize::MAX));
            }
        }
        let before_the_last = i64::MAX.unsigned_abs().saturating_sub(at);
        let most = most.min(usize::try_from(before_the_last).unwrap_or(usize::MAX));
        let read = self.file.read_at(at, most)?;
        Ok((!read.is_empty()).then(|| Bytes::from(&read[..])))
    }

    /// A write that ends past i64 is one of a file that is too large, which
    /// Linux has another code for.
    fn write(&mut self, now: i64, at: &Int, octets: &[u8]) -> Did<()> {
        let at = self.place("write", at, "EFBIG")?;
        let end = &Int::from(at) + &Int::from(octets.len() as u64);
        self.known("write", &end, "EFBIG")?;
        self.file.write_at(now, at.unsigned_abs(), octets)
    }

    fn lock(&mut self, lock: Lock, start: &Int, length: &Int) -> Did<bool> {
        let start = match lock {
            Lock::Exclusive => self.place("lock", start, "EOVERFLOW")?,
            _ => self.known("lock", start, "EOVERFLOW")?,
        };
        let length = length.saturated();
        let to_the_end = length > i64::MAX - start;
        let length = if to_the_end { 0 } else { length };
        self.file.lock(lock, start, length)
    }
}

impl File {
    fn with<T>(&self, act: impl FnOnce(&mut OpenFile) -> Did<T>) -> Did<T> {
        locked(&self.0).as_mut().ok_or(CLOSED).and_then(act)
    }
}

/// `fs.lock`, which asks again until it has the lock or the wait is over.
struct Locking {
    file: Shared<File>,
    lock: Lock,
    start: Int,
    length: Int,
    wait: Int,
    /// When the wait is over.
    until: Option<Int>,
    pause: i64,
}

const MILLISECOND: i64 = 1_000_000;

impl Operation for Locking {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let now = Int::from(cx.now());
        let until = self.until.get_or_insert_with(|| &now + &self.wait);
        let left = (&*until - &now).saturated();
        let got = self
            .file
            .with(|f| f.lock(self.lock, &self.start, &self.length));
        if !matches!(got, Ok(false)) || left <= 0 {
            return settle(got).map(Turn::Done);
        }
        let pause = self.pause.min(left);
        self.pause = (2 * self.pause).min(50 * MILLISECOND);
        Ok(Turn::Wait(Wants::Time(pause.unsigned_abs())))
    }
}

/// Every octet of a file.
fn read(files: &dyn Backend, path: &str) -> Did<Vec<u8>> {
    let mut input = files.open(path)?;
    let mut octets = Vec::new();
    let read = input.read_to_end(&mut octets);
    let closed = input.close();
    read.map_err(|error| IoError::of("read", path, &error))?;
    closed.map(|()| octets)
}

/// Ends what was written to a file, which a failure gives up.
fn finish(mut sink: Box<dyn Sink>, written: Did<()>) -> Did<()> {
    match written {
        Ok(()) => sink.commit(),
        Err(error) => {
            sink.abort();
            Err(error)
        }
    }
}

fn copy(files: &dyn Backend, now: i64, from: &str, to: &str) -> Did<()> {
    let mut input = files.open(from)?;
    // Opening the target empties it, and with it a source that is the same file.
    let target = match files.is_same_file(from, to) {
        true => Err(IoError::InvalidPath {
            path: to.into(),
            reason: "the source and the target are the same file",
        }),
        false => files.create(to, WriteMode::Replace),
    };
    let copied = target.and_then(|mut sink| {
        let mut chunk = vec![0; CHUNK];
        let written = loop {
            match input.read(&mut chunk) {
                Ok(0) => break Ok(()),
                Ok(count) => match sink.write(now, &chunk[..count]) {
                    Ok(()) => {}
                    failed => break failed,
                },
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => break Err(IoError::of("read", from, &error)),
            }
        };
        finish(sink, written)
    });
    // The copy is made or not, whatever becomes of what it is made from.
    let _ = input.close();
    copied
}

fn touch(files: &dyn Backend, now: i64, path: &str) -> Did<()> {
    match files.set_times(path, Some(now), Some(now)) {
        Err(error) if error.is(At::NotFound) => {}
        done => return done,
    }
    files.open_file(path, Access::Create)?.close()?;
    files.set_times(path, Some(now), Some(now))
}

/// Makes something with a name nothing has yet.
fn make_temp(files: &dyn Backend, directory: bool) -> Did<String> {
    let mut tries = 0;
    loop {
        let name = format!("nomi-{}", hex_encode(&random::drawn::<8>()?));
        let made = match directory {
            true => files.create_dir(&name, false),
            false => files
                .create(&name, WriteMode::New)
                .and_then(|sink| finish(sink, Ok(()))),
        };
        match made {
            Ok(()) => return Ok(name),
            Err(error) if error.is(At::AlreadyExists) && tries < 100 => tries += 1,
            Err(error) => return Err(error),
        }
    }
}

/// What std::fs reads an entry from: its kind's letter and its name, or `!`
/// and the name when that is no text.
fn entry((name, kind): (Vec<u8>, Kind)) -> String {
    let letter = match kind {
        Kind::File => 'f',
        Kind::Directory => 'd',
        Kind::Symlink => 'l',
        Kind::Other => 'o',
    };
    if let Ok(name) = std::str::from_utf8(&name) {
        return format!("{letter}{name}");
    }
    let mut shown = "!".to_owned();
    // One mark stands for every octet of a run that is not text.
    let mut marked = false;
    for chunk in name.utf8_chunks() {
        shown.push_str(chunk.valid());
        marked &= chunk.valid().is_empty();
        if !marked && !chunk.invalid().is_empty() {
            shown.push(char::REPLACEMENT_CHARACTER);
            marked = true;
        }
    }
    shown
}

/// Runs an operation of the file system in the first argument.
fn on<T: Answer>(
    cx: &mut dyn Context,
    args: &[Value],
    paths: &[&str],
    act: impl FnOnce(&dyn Backend) -> Did<T>,
) -> Result<Reply, Halt> {
    let files: Shared<FileSystem> = argument(args, 0)?;
    let did = files.reach(cx.now(), paths).and_then(|files| act(&*files));
    reply(did)
}

/// Runs an operation on the file in the first argument.
fn on_file<T: Answer>(
    args: &[Value],
    act: impl FnOnce(&mut OpenFile) -> Did<T>,
) -> Result<Reply, Halt> {
    let file: Shared<File> = argument(args, 0)?;
    reply(file.with(act))
}

/// The files, the directories and the symlinks of `new_sandbox`.
fn new_sandbox(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let map = |at: usize| -> Result<&Map, Halt> {
        let map = a.get(at).and_then(Value::as_map);
        map.ok_or_else(|| crate::refused(a))
    };
    let memory = Memory::new(argument(a, 0)?, cx.now());
    for (path, data) in map(1)?.iter() {
        let entry = [path.clone(), data.clone()];
        memory.seed_file(argument(&entry, 0)?, argument(&entry, 1)?);
    }
    for dir in argument::<Vec<&str>>(a, 2)? {
        memory.seed_dir(dir);
    }
    for (path, target) in map(3)?.iter() {
        let entry = [path.clone(), target.clone()];
        memory.seed_link(argument(&entry, 0)?, argument(&entry, 1)?);
    }
    Ok(Reply::Value(FileSystem::over(memory).answer()))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "fs/host.here" => |cx, _| Ok(Reply::Value(cx.files().answer())),
        "fs/host.read" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                read(files, path).map(|octets| Bytes::from(&octets[..]))
            })
        },
        "fs/host.read_text" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                read(files, path).and_then(|octets| text(path, octets))
            })
        },
        "fs/host.write" => |cx, a| {
            let (path, data) = (argument(a, 1)?, argument::<&[u8]>(a, 2)?);
            let (mode, now) = (argument(a, 3)?, cx.now());
            on(cx, a, &[path], |files| {
                let mut sink = files.create(path, write_mode(mode)?)?;
                let written = sink.write(now, data);
                finish(sink, written)
            })
        },
        "fs/host.open" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                Ok(Reader::over(path, files.open(path)?))
            })
        },
        "fs/host.create" => |cx, a| {
            let (path, mode) = (argument(a, 1)?, argument(a, 2)?);
            on(cx, a, &[path], |files| {
                let sink = files.create(path, write_mode(mode)?)?;
                Ok(Writer::over(sink, files.buffers()))
            })
        },
        "fs/host.list" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                let entries = files.list(path)?.into_iter();
                Ok(entries.map(entry).collect::<Vec<_>>())
            })
        },
        "fs/host.create_dir" => |cx, a| {
            let (path, parents) = (argument(a, 1)?, argument(a, 2)?);
            on(cx, a, &[path], |files| files.create_dir(path, parents))
        },
        "fs/host.remove" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| files.remove(path))
        },
        "fs/host.remove_all" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| files.remove_all(path))
        },
        "fs/host.sync_dir" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| files.sync_dir(path))
        },
        "fs/host.rename" => |cx, a| {
            let (from, to) = (argument(a, 1)?, argument(a, 2)?);
            on(cx, a, &[from, to], |files| files.rename(from, to))
        },
        "fs/host.copy" => |cx, a| {
            let (from, to, now) = (argument(a, 1)?, argument(a, 2)?, cx.now());
            on(cx, a, &[from, to], |files| copy(files, now, from, to))
        },
        "fs/host.metadata" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                files.info(path, true).map(Info::fields)
            })
        },
        "fs/host.link_metadata" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                files.info(path, false).map(Info::fields)
            })
        },
        "fs/host.create_symlink" => |cx, a| {
            let (path, target) = (argument(a, 1)?, argument(a, 2)?);
            on(cx, a, &[path, target], |files| files.symlink(path, target))
        },
        "fs/host.create_link" => |cx, a| {
            let (path, target) = (argument(a, 1)?, argument(a, 2)?);
            on(cx, a, &[path, target], |files| files.link(path, target))
        },
        "fs/host.read_link" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| files.read_link(path))
        },
        "fs/host.set_mode" => |cx, a| {
            let (path, mode) = (argument(a, 1)?, argument::<&Int>(a, 2)?);
            on(cx, a, &[path], |files| {
                let mode = u32::try_from(mode.saturated()).ok();
                let wrong = || IoError::other("chmod", path, "EINVAL");
                let mode = mode.filter(|&mode| mode <= 0o7777).ok_or_else(wrong)?;
                files.set_mode(path, mode)
            })
        },
        "fs/host.set_times" => |cx, a| {
            let path = argument(a, 1)?;
            let [modified, accessed] = [argument(a, 2)?, argument(a, 3)?].map(moment);
            on(cx, a, &[path], |files| {
                files.set_times(path, modified, accessed)
            })
        },
        "fs/host.touch" => |cx, a| {
            let (path, now) = (argument(a, 1)?, cx.now());
            on(cx, a, &[path], |files| touch(files, now, path))
        },
        "fs/host.set_owner" => |cx, a| {
            let path = argument(a, 1)?;
            let owner = [argument::<&Int>(a, 2)?, argument(a, 3)?];
            let follow = argument(a, 4)?;
            on(cx, a, &[path], |files| {
                let [Ok(user), Ok(group)] = owner.map(|id| u32::try_from(id.saturated())) else {
                    return Err(IoError::other("chown", path, "EINVAL"));
                };
                files.set_owner(path, (user, group), follow)
            })
        },
        "fs/host.disk_usage" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                files
                    .disk_usage(path)
                    .map(|usage| usage.map(Int::from).to_vec())
            })
        },
        "fs/host.owner_name" => |cx, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            let (id, group) = (argument::<&Int>(a, 1)?, argument(a, 2)?);
            let name = match (files.reach(cx.now(), &[]), u32::try_from(id.saturated())) {
                (Ok(files), Ok(id)) => files.owner_name(id, group),
                _ => Ok(None),
            };
            name.map_or_else(IoError::halt, |name| Ok(Reply::Value(name.answer())))
        },
        "fs/host.open_file" => |cx, a| {
            let (path, access) = (argument(a, 1)?, argument::<i64>(a, 2)?);
            on(cx, a, &[path], |files| {
                let access = match access {
                    0 => Access::Read,
                    1 => Access::ReadWrite,
                    2 => Access::Create,
                    _ => {
                        let what = format!("fs.open_file: access {access} is not an Access");
                        return Err(fault(what).into());
                    }
                };
                let file = files.open_file(path, access)?;
                Ok(Shared::new(File(Mutex::new(Some(OpenFile {
                    name: path.into(),
                    file,
                    writable: access != Access::Read,
                    at: 0,
                })))))
            })
        },
        "fs/host.lock" => |cx, a| {
            let lock = match argument::<i64>(a, 1)? {
                1 => Lock::Shared,
                2 => Lock::Exclusive,
                _ => Lock::None,
            };
            let wait: Option<&Int> = a.get(4).and_then(|a| wrapped(a, "duration.Duration"));
            let locking = Locking {
                file: argument(a, 0)?,
                lock,
                start: argument::<&Int>(a, 2)?.clone(),
                length: argument::<&Int>(a, 3)?.clone(),
                wait: wait.ok_or_else(|| crate::refused(a))?.clone(),
                until: None,
                pause: MILLISECOND,
            };
            begin(cx, locking)
        },
        "fs/host.within" => |cx, a| {
            let path = argument(a, 1)?;
            on(cx, a, &[path], |files| {
                Ok(FileSystem::of(Ok(files.within(path)?), true))
            })
        },
        "fs/host.release" => |_, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            if files.confined {
                *locked(&files.backend) = Err(CLOSED);
            }
            Ok(Reply::Value(Value::Unit))
        },
        "fs/host.temp_dir" => |cx, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            let dir = match files.reach(cx.now(), &[]) {
                Ok(files) => files.temp_dir(),
                // One let go of has none, and this is the machine's.
                Err(_) => FileSystem::disk(None).backend().and_then(|b| b.temp_dir()),
            };
            dir.map_or_else(IoError::halt, |dir| Ok(Reply::Value(dir.answer())))
        },
        "fs/host.make_temp_dir" => |cx, a| on(cx, a, &[], |files| files.make_temp_dir()),
        "fs/host.make_temp" => |cx, a| {
            let directory = argument(a, 1)?;
            on(cx, a, &[], |files| make_temp(files, directory))
        },
        "fs/host.current_dir" => |cx, a| on(cx, a, &[], |files| files.current_dir()),

        "fs/host.new_sandbox" => new_sandbox,
        "fs/host.sandbox_fail" => |_, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            let not_one = || fault("std::fs::testing: the operation is not an Operation");
            let act = Act::numbered(argument(a, 2)?).ok_or_else(not_one)?;
            let (error, nth) = (argument::<&Value>(a, 3)?, argument::<&Int>(a, 4)?);
            files
                .sandbox()?
                .fail(argument(a, 1)?, act, error.clone(), nth.saturated());
            Ok(Reply::Value(Value::Unit))
        },
        "fs/host.sandbox_files" => |_, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            let mut map = Map::default();
            for (path, data) in files.sandbox()?.files() {
                map = put(map, path.answer(), Bytes::from(&data[..]).answer())?;
            }
            Ok(Reply::Value(Value::Map(map)))
        },
        "fs/host.sandbox_log" => |_, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            Ok(Reply::Value(files.sandbox()?.log().answer()))
        },
        "fs/host.sandbox_open" => |_, a| {
            let files: Shared<FileSystem> = argument(a, 0)?;
            Ok(Reply::Value(files.sandbox()?.open_handles().answer()))
        },

        "io.file_read" => |_, a| {
            let max = argument(a, 1)?;
            on_file(a, |f| {
                let read = f.read(&f.at.into(), max)?;
                f.at += read.as_ref().map_or(0, |octets| octets.len() as i64);
                Ok(read)
            })
        },
        "io.File.read_at" => |_, a| {
            let (at, max) = (argument(a, 1)?, argument(a, 2)?);
            on_file(a, |f| f.read(at, max))
        },
        "io.File.write" => |cx, a| {
            let (octets, now) = (argument::<&[u8]>(a, 1)?, cx.now());
            on_file(a, |f| {
                f.write(now, &f.at.into(), octets)?;
                f.at += octets.len() as i64;
                Ok(())
            })
        },
        "io.File.write_at" => |cx, a| {
            let (at, octets, now) = (argument(a, 1)?, argument(a, 2)?, cx.now());
            on_file(a, |f| f.write(now, at, octets))
        },
        "io.File.seek" => |_, a| {
            let to = argument(a, 1)?;
            on_file(a, |f| {
                f.at = f.known("seek", to, "EOVERFLOW")?;
                Ok(())
            })
        },
        "io.File.position" => |_, a| on_file(a, |f| Ok(f.at)),
        "io.File.size" => |_, a| on_file(a, |f| f.file.size().map(Int::from)),
        "io.File.truncate" => |cx, a| {
            let (size, now) = (argument(a, 1)?, cx.now());
            on_file(a, |f| {
                let size = f.place("truncate", size, "EFBIG")?;
                f.file.truncate(now, size.unsigned_abs())
            })
        },
        "io.File.sync" => |_, a| on_file(a, |f| f.file.sync(false)),
        "io.File.sync_data" => |_, a| on_file(a, |f| f.file.sync(true)),
        "io.File.close" => |_, a| {
            let file: Shared<File> = argument(a, 0)?;
            let open = locked(&file.0).take();
            reply(open.ok_or(CLOSED).and_then(|mut f| f.file.close()))
        },
        _ => return None,
    })
}

fn write_mode(mode: i64) -> Did<WriteMode> {
    Ok(match mode {
        0 => WriteMode::Replace,
        1 => WriteMode::ReplaceAtomically,
        2 => WriteMode::Append,
        3 => WriteMode::New,
        _ => {
            let what = format!("fs.create: write mode {mode} is not a WriteMode");
            return Err(fault(what).into());
        }
    })
}

/// The last moment, in nanoseconds, of the 2^62 seconds that a time is held
/// to.
const FURTHEST: i128 = (1 << 62) * 1_000_000_000;

/// A file system keeps the low 64 bits of a time.
fn moment(at: Option<&Int>) -> Option<i64> {
    let at = at?;
    let furthest = Int::from(nomi_num::BigInt::from(FURTHEST));
    // What is left of a moment past that is 0.
    if *at > furthest || *at < -&furthest {
        return Some(0);
    }
    Some(at.low64() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of one octet that refuses what Linux refuses: a read or a write
    /// whose end is past i64.
    struct Short;

    impl Short {
        fn checked(&self, operation: &'static str, at: u64, count: usize) -> Did<()> {
            match at + count as u64 > i64::MAX.unsigned_abs() {
                true => Err(IoError::other(operation, "far", "EINVAL")),
                false => Ok(()),
            }
        }
    }

    impl Opened for Short {
        fn read_at(&mut self, at: u64, max: usize) -> Did<Vec<u8>> {
            self.checked("read", at, max)?;
            Ok(vec![b'x'; max.min(usize::from(at == 0))])
        }

        fn write_at(&mut self, _: i64, at: u64, octets: &[u8]) -> Did<()> {
            self.checked("write", at, octets.len())
        }

        fn truncate(&mut self, _: i64, _: u64) -> Did<()> {
            Ok(())
        }

        fn size(&mut self) -> Did<u64> {
            Ok(1)
        }

        fn sync(&mut self, _: bool) -> Did<()> {
            Ok(())
        }

        fn lock(&mut self, _: Lock, _: i64, _: i64) -> Did<bool> {
            Ok(true)
        }

        fn close(&mut self) -> Did<()> {
            Ok(())
        }
    }

    #[test]
    fn a_read_at_the_last_place_is_at_the_end_and_a_write_there_is_too_large() {
        let mut file = OpenFile {
            name: "far".into(),
            file: Box::new(Short),
            writable: true,
            at: 0,
        };
        let last = i64::MAX;
        for (at, max, want) in [
            (0, 1, Some(1)),
            (0, last, Some(1)),
            (1, last, None),
            (last - 1, 1, None),
            (last - 1, 2, None),
            (last - 10, 100_000, None),
            (last, 1, None),
            (last, last, None),
        ] {
            let read = file.read(&at.into(), &max.into());
            let read = read.unwrap_or_else(|error| panic!("{at}, {max}: {error:?}"));
            assert_eq!(read.map(|octets| octets.len()), want, "{at}, {max}");
        }
        for (at, count, fits) in [
            (last, 0, true),
            (last - 1, 1, true),
            (last - 1, 2, false),
            (last, 1, false),
        ] {
            let wrote = file.write(0, &at.into(), &vec![b'x'; count]);
            let too_large = matches!(&wrote, Err(IoError::Other { operation: "write", code, .. })
                if &**code == "EFBIG");
            assert_eq!((wrote.is_ok(), too_large), (fits, !fits), "{at}, {count}");
        }
    }
}
