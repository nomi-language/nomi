//! The file system in memory: the sandbox `std::fs::testing.run` makes, and the
//! one a tour block starts from.
//!
//! It answers what the disk answers for the same operation. Beside the files
//! it keeps what a test asks for: each operation in order, the handles still
//! open, and the failures to answer with.
//!
//! A path is resolved a name at a time, as a kernel does it. Each name before
//! the last is a directory, or a symlink to one, which is followed, and `..`
//! goes to the parent of the directory reached. Modes and owners are kept, and
//! nothing is refused for them. Nor is a name for its length.
//!
//! A lock is on the bytes of a file and belongs to one handle, by the rules
//! of the locks an operating system keeps for an open file.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::sync::{Mutex, MutexGuard};

use nomi_rt::{Shared, Value};

use super::{
    escapes, parent_of, Access, Backend, Info, Kind, Lock, Opened, Word, WriteMode, CHMOD, CHOWN,
    CHTIMES, LCHOWN, LINK, LSTAT, MKDIR, NO_TEMP_DIR, OPEN, READLINK, REMOVE, REMOVE_ALL, RENAME,
    STAT, SYMLINK,
};
use crate::io_error::{At, Did, IoError};
use crate::path::{base, clean, dir};
use crate::streams::{locked, Input};
use crate::writers::Sink;

/// How many symlinks one path may pass through, and how many one beneath a
/// directory that it may not leave.
const MOST_LINKS: usize = 40;
const LINKS_BENEATH: usize = 8;

/// The size it says it has. It refuses nothing for space.
const CAPACITY: u64 = 1 << 30;

/// What a failure is of: `Operation` in std/fs/testing.nomi, numbered from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Read,
    Write,
    Create,
    Remove,
    Rename,
    List,
    Metadata,
    Close,
    Sync,
}

impl Act {
    pub(crate) fn numbered(n: i64) -> Option<Act> {
        const ALL: [Act; 9] = [
            Act::Read,
            Act::Write,
            Act::Create,
            Act::Remove,
            Act::Rename,
            Act::List,
            Act::Metadata,
            Act::Close,
            Act::Sync,
        ];
        let at = usize::try_from(n).ok()?.checked_sub(1)?;
        ALL.get(at).copied()
    }
}

struct Failure {
    path: String,
    act: Act,
    error: Value,
    /// Which of the operations fails, from 1, or 0 for each.
    nth: i64,
    seen: i64,
}

enum Holds {
    File(Vec<u8>),
    Directory,
    /// A symlink's target.
    Link(String),
}

struct Node {
    holds: Holds,
    mode: i64,
    modified: i64,
    accessed: i64,
    /// When its contents or what is said of it last changed.
    changed: i64,
    created: i64,
    number: u64,
    owner: Option<(u64, u64)>,
    locks: Vec<Held>,
}

/// One handle's lock on the bytes from `start` up to `end`.
#[derive(Clone, Copy)]
pub(super) struct Held {
    handle: usize,
    start: i64,
    end: i64,
    exclusive: bool,
}

/// A node, which each name and each handle of it shares.
type Shares = Shared<Mutex<Node>>;

impl Node {
    fn is_dir(&self) -> bool {
        matches!(self.holds, Holds::Directory)
    }

    fn data(&mut self) -> &mut Vec<u8> {
        if !matches!(self.holds, Holds::File(_)) {
            self.holds = Holds::File(Vec::new());
        }
        match &mut self.holds {
            Holds::File(data) => data,
            // It is a file by now.
            _ => unreachable!(),
        }
    }

    fn wrote(&mut self, now: i64) {
        self.modified = now;
        self.changed = now;
    }
}

pub(crate) struct Memory {
    cwd: String,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The program's time.
    now: i64,
    nodes: BTreeMap<String, Shares>,
    log: Vec<String>,
    /// Each file whose contents were read, by the path its symlinks lead to.
    read: BTreeSet<String>,
    /// The path of each handle that is open, by its number.
    open: BTreeMap<usize, String>,
    handles: usize,
    failures: Vec<Failure>,
    temporary: usize,
    numbers: u64,
}

impl State {
    fn node(&mut self, holds: Holds, mode: i64) -> Shares {
        self.numbers += 1;
        let now = self.now;
        Shared::new(Mutex::new(Node {
            holds,
            mode,
            modified: now,
            accessed: now,
            changed: now,
            created: now,
            number: self.numbers,
            owner: None,
            locks: Vec::new(),
        }))
    }

    fn put(&mut self, path: &str, holds: Holds, mode: i64) -> Shares {
        let node = self.node(holds, mode);
        self.nodes.insert(path.to_owned(), node.clone());
        node
    }

    fn is_dir(&self, path: &str) -> Option<bool> {
        self.nodes.get(path).map(|node| locked(node).is_dir())
    }

    /// Makes a directory and those above it.
    fn make_dirs(&mut self, path: &str) {
        if path != "/" {
            self.make_dirs(&dir(path));
        }
        if self.is_dir(path) != Some(true) {
            self.put(path, Holds::Directory, 0o755);
        }
    }

    /// Notes an operation. Answers the failure it is to end with.
    fn note(&mut self, word: &str, act: Act, path: &str) -> Did<()> {
        self.log.push(format!("{word} {path}"));
        self.check(act, path)
    }

    fn check(&mut self, act: Act, path: &str) -> Did<()> {
        let matching = |f: &&mut Failure| f.act == act && f.path == path;
        for failure in self.failures.iter_mut().filter(matching) {
            failure.seen += 1;
            if failure.nth == 0 || failure.seen == failure.nth {
                return Err(IoError::Made(failure.error.clone()));
            }
        }
        Ok(())
    }

    /// The paths under a directory.
    fn under<'a>(&'a self, path: &str) -> impl Iterator<Item = &'a String> {
        let start = format!("{}/", path.trim_end_matches('/'));
        let from = self.nodes.range(start.clone()..);
        from.map(|(path, _)| path)
            .take_while(move |path| path.starts_with(&start))
            .filter(|path| *path != "/")
    }

    fn links(&self, node: &Shares) -> u64 {
        let names = self.nodes.values().filter(|n| Shared::ptr_eq(n, node));
        names.count() as u64
    }

    fn info(&self, node: &Shares) -> Info {
        let links = self.links(node);
        let node = locked(node);
        let (kind, size) = match &node.holds {
            Holds::File(data) => (Kind::File, data.len()),
            Holds::Directory => (Kind::Directory, 0),
            Holds::Link(target) => (Kind::Symlink, target.len()),
        };
        Info {
            kind,
            size: size as u64,
            mode: node.mode,
            modified: node.modified.into(),
            accessed: Some(node.accessed.into()),
            changed: Some(node.changed.into()),
            created: Some(node.created.into()),
            links: (kind != Kind::Directory).then_some(links),
            id: Some((0, node.number)),
            owner: node.owner,
        }
    }
}

impl Memory {
    /// An empty one, but for its working directory and `/tmp`. `now` is the
    /// program's time.
    pub(crate) fn new(cwd: &str, now: i64) -> Memory {
        let cwd = clean(&format!("/{cwd}"));
        let mut state = State {
            now,
            ..State::default()
        };
        state.make_dirs(&cwd);
        state.make_dirs("/tmp");
        Memory {
            cwd,
            state: Mutex::new(state),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// A path from the working directory, cleaned as text: the one that an
    /// operation is logged by, and a failure is found by.
    fn absolute(cwd: &str, path: &str) -> String {
        match path.starts_with('/') {
            true => clean(path),
            false => clean(&format!("{cwd}/{path}")),
        }
    }

    fn seed(&self, path: &str, holds: Holds, mode: i64) {
        let path = Memory::absolute(&self.cwd, path);
        let mut state = self.state();
        state.make_dirs(&dir(&path));
        state.put(&path, holds, mode);
    }

    pub(crate) fn seed_file(&self, path: &str, data: &[u8]) {
        self.seed(path, Holds::File(data.to_vec()), 0o644);
    }

    pub(crate) fn seed_link(&self, path: &str, target: &str) {
        self.seed(path, Holds::Link(target.to_owned()), 0o777);
    }

    pub(crate) fn seed_dir(&self, path: &str) {
        let path = Memory::absolute(&self.cwd, path);
        self.state().make_dirs(&path);
    }

    /// Has the `nth` operation of a kind on a path fail, or each when it is 0.
    pub(crate) fn fail(&self, path: &str, act: Act, error: Value, nth: i64) {
        let path = Memory::absolute(&self.cwd, path);
        self.state().failures.push(Failure {
            path,
            act,
            error,
            nth,
            seen: 0,
        });
    }

    /// Every file, by its absolute path.
    pub(crate) fn files(&self) -> Vec<(String, Vec<u8>)> {
        let state = self.state();
        let file = |(path, node): (&String, &Shares)| match &locked(node).holds {
            Holds::File(data) => Some((path.clone(), data.clone())),
            _ => None,
        };
        state.nodes.iter().filter_map(file).collect()
    }

    /// Each file whose contents were read. What failed is not a read, and nor
    /// is a look at what files there are or at what is said of one.
    pub(crate) fn read(&self) -> Vec<String> {
        self.state().read.iter().cloned().collect()
    }

    pub(crate) fn log(&self) -> Vec<String> {
        self.state().log.clone()
    }

    pub(crate) fn open_handles(&self) -> Vec<String> {
        self.state().open.values().cloned().collect()
    }
}

/// The memory as a call reaches it: all of it, or what is under a directory
/// that a `Dir` holds.
pub(crate) struct View {
    memory: Shared<Memory>,
    cwd: String,
    /// The directory no path leads out of.
    floor: String,
}

/// An open handle. One that is dropped stays open: a test asks for those
/// that a program did not close.
struct Handle {
    memory: Shared<Memory>,
    number: usize,
    path: String,
}

impl Handle {
    fn close(&self) -> Did<()> {
        let mut state = self.memory.state();
        match state.open.remove(&self.number) {
            Some(_) => state.check(Act::Close, &self.path),
            None => Ok(()),
        }
    }
}

impl View {
    pub(crate) fn whole(memory: Shared<Memory>) -> View {
        View {
            cwd: memory.cwd.clone(),
            memory,
            floor: "/".to_owned(),
        }
    }

    fn confined(&self) -> bool {
        self.floor != "/"
    }

    fn begin(&self, word: &str, act: Act, path: &str) -> Did<(MutexGuard<'_, State>, String)> {
        let absolute = Memory::absolute(&self.cwd, path);
        let mut state = self.memory.state();
        state.note(word, act, &absolute)?;
        Ok((state, absolute))
    }

    fn handle(&self, state: &mut State, path: String) -> Handle {
        let number = state.handles;
        state.handles += 1;
        state.open.insert(number, path.clone());
        Handle {
            memory: self.memory.clone(),
            number,
            path,
        }
    }

    /// What an error calls an operation.
    fn called(&self, [whole, under]: Word) -> &'static str {
        match self.confined() {
            true => under,
            false => whole,
        }
    }

    fn other(&self, word: Word, path: &str, code: &str) -> IoError {
        IoError::other(self.called(word), path, code)
    }

    /// Why an operation on `path` failed.
    fn failure(&self, word: Word, path: &str, why: Fault) -> IoError {
        match why {
            Fault::At(kind) => IoError::at(kind, path),
            Fault::Loop => self.other(word, path, "ELOOP"),
            Fault::Escapes => escapes(path),
        }
    }

    /// The names of `path`, the next one last, from the directory that the
    /// second is.
    fn names(&self, path: &str) -> Result<(Vec<String>, String), Fault> {
        if !path.starts_with('/') {
            return Ok((named(path), self.cwd.clone()));
        }
        if !self.confined() {
            return Ok((named(path), "/".to_owned()));
        }
        let whole = clean(path);
        let inside = whole.strip_prefix(&*self.floor);
        let inside = inside.filter(|rest| rest.is_empty() || rest.starts_with('/'));
        let inside = inside.ok_or(Fault::Escapes)?;
        Ok((named(inside), self.floor.clone()))
    }

    /// The path of what `path` names, each directory of which is there. Each
    /// symlink before the last name is followed, and the last one when `follow`
    /// is set or a slash is after it. What a slash is after is a directory, or
    /// with [`Missing::Made`] nothing.
    fn walk(
        &self,
        state: &mut State,
        path: &str,
        follow: bool,
        missing: Missing,
    ) -> Result<String, Fault> {
        let most = if self.confined() {
            LINKS_BENEATH
        } else {
            MOST_LINKS
        };
        let (mut names, mut at) = self.names(path)?;
        let mut slash = path.ends_with('/');
        let mut links = 0;
        while let Some(name) = names.pop() {
            if name == "." {
                continue;
            }
            if name == ".." {
                if at != self.floor {
                    at = dir(&at);
                } else if self.confined() {
                    return Err(Fault::Escapes);
                }
                continue;
            }
            let next = format!("{}/{name}", at.trim_end_matches('/'));
            let last = names.is_empty();
            let node = state.nodes.get(&next).map(|node| locked(node));
            match node.as_ref().map(|node| &node.holds) {
                Some(Holds::Directory) => at = next,
                Some(Holds::Link(target)) if follow || !last || slash => {
                    links += 1;
                    if links > most {
                        return Err(Fault::Loop);
                    }
                    if target.starts_with('/') {
                        if self.confined() {
                            return Err(Fault::Escapes);
                        }
                        at = "/".to_owned();
                    }
                    slash |= last && target.ends_with('/');
                    names.extend(named(target));
                }
                Some(Holds::File(_)) if !last || slash => {
                    return Err(Fault::At(At::NotADirectory));
                }
                None if !last && missing == Missing::MadeWithParents => {
                    drop(node);
                    state.put(&next, Holds::Directory, 0o755);
                    at = next;
                }
                None if !last || (slash && missing == Missing::Refused) => {
                    return Err(Fault::At(At::NotFound));
                }
                _ => return Ok(next),
            }
        }
        Ok(at)
    }

    /// As `walk`, for an operation on `path`.
    fn resolve(
        &self,
        state: &mut State,
        word: Word,
        path: &str,
        follow: bool,
        missing: Missing,
    ) -> Did<String> {
        let at = self.walk(state, path, follow, missing);
        at.map_err(|why| self.failure(word, path, why))
    }

    fn lookup(state: &State, path: &str, at: &str) -> Did<Shares> {
        let node = state.nodes.get(at).cloned();
        node.ok_or_else(|| IoError::at(At::NotFound, path))
    }

    /// The path of what is there, which `path` names.
    fn there(&self, state: &mut State, word: Word, path: &str, follow: bool) -> Did<String> {
        let at = self.resolve(state, word, path, follow, Missing::Refused)?;
        View::lookup(state, path, &at).map(|_| at)
    }

    /// The node that `path` names.
    fn find(&self, state: &mut State, word: Word, path: &str, follow: bool) -> Did<Shares> {
        let at = self.there(state, word, path, follow)?;
        View::lookup(state, path, &at)
    }

    /// Why nothing is made at `path`: what is missing is the directory above it.
    fn making(&self, state: &mut State, path: &str, why: IoError) -> IoError {
        let above = parent_of(path).filter(|_| why.is(At::NotFound));
        let absent = |above: &&str| {
            let found = self.find(state, OPEN, above, true);
            found.is_err_and(|why| why.is(At::NotFound))
        };
        match above.filter(absent) {
            Some(above) => IoError::at(At::NotFound, above),
            None => why,
        }
    }

    /// The path of a directory.
    fn directory(&self, state: &mut State, path: &str) -> Did<String> {
        let at = self.there(state, OPEN, path, true)?;
        match state.is_dir(&at) {
            Some(true) => Ok(at),
            _ => Err(IoError::at(At::NotADirectory, path)),
        }
    }

    /// Where a file that is written goes, which may be there.
    fn written(&self, state: &mut State, path: &str, follow: bool) -> Did<String> {
        let at = self.resolve(state, OPEN, path, follow, Missing::Refused);
        at.map_err(|why| self.making(state, path, why))
    }

    /// Where something new goes.
    fn vacant(&self, state: &mut State, word: Word, path: &str, missing: Missing) -> Did<String> {
        let at = self.resolve(state, word, path, false, missing);
        let at = at.map_err(|why| self.making(state, path, why))?;
        match state.nodes.contains_key(&at) {
            true => Err(IoError::at(At::AlreadyExists, path)),
            false => Ok(at),
        }
    }
}

/// Why a path leads to no place.
enum Fault {
    At(At),
    Loop,
    /// It leads out of the directory it is confined to.
    Escapes,
}

/// What becomes of what a path names and is not there.
#[derive(Clone, Copy, PartialEq)]
enum Missing {
    /// Nothing, so a slash may not be after it.
    Refused,
    /// A directory is made there.
    Made,
    /// As `Made`, and so are those above it.
    MadeWithParents,
}

/// The names of a path, the first one last.
fn named(path: &str) -> Vec<String> {
    let names = path.split('/').filter(|name| !name.is_empty());
    names.rev().map(str::to_owned).collect()
}

/// Whether the last name of a path is that of the directory it is in, which no
/// operation removes or moves.
fn is_dot(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    path == "." || path.ends_with("/.")
}

struct Reading {
    data: Cursor<Vec<u8>>,
    handle: Handle,
}

impl Read for Reading {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.data.read(into)
    }
}

impl Input for Reading {
    fn close(&mut self) -> Did<()> {
        self.handle.close()
    }
}

/// A file that is written front to back, each write at once.
struct Appending {
    node: Shares,
    handle: Handle,
}

impl Sink for Appending {
    fn write(&mut self, now: i64, octets: &[u8]) -> Did<()> {
        let mut state = self.handle.memory.state();
        state.check(Act::Write, &self.handle.path)?;
        let mut node = locked(&self.node);
        node.data().extend_from_slice(octets);
        node.wrote(now);
        Ok(())
    }

    fn commit(&mut self) -> Did<()> {
        self.handle.close()
    }
}

/// A file that takes the place of another when it is closed.
struct Replacing {
    data: Vec<u8>,
    mode: i64,
    handle: Handle,
    view: View,
    path: String,
}

impl Sink for Replacing {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        let mut state = self.handle.memory.state();
        state.check(Act::Write, &self.handle.path)?;
        self.data.extend_from_slice(octets);
        Ok(())
    }

    fn commit(&mut self) -> Did<()> {
        self.handle.close()?;
        let (view, path) = (&self.view, &*self.path);
        let mut state = view.memory.state();
        // A symlink is replaced itself.
        let at = view.resolve(&mut state, RENAME, path, false, Missing::Made)?;
        if state.is_dir(&at) == Some(true) {
            return Err(IoError::at(At::AlreadyExists, path));
        }
        if path.ends_with('/') {
            return Err(IoError::at(At::NotADirectory, path));
        }
        let data = std::mem::take(&mut self.data);
        state.put(&at, Holds::File(data), self.mode);
        Ok(())
    }

    fn abort(&mut self) {
        // There is nobody to tell.
        let _ = self.handle.close();
    }
}

struct Random {
    /// The path it was opened by.
    name: String,
    /// The path that its symlinks lead to.
    at: String,
    node: Shares,
    handle: Handle,
}

impl Random {
    /// Changes the contents, which are `size` long after. A file that memory
    /// has no room for is past the largest there can be.
    fn change(
        &mut self,
        operation: &'static str,
        now: i64,
        size: impl FnOnce(usize) -> usize,
        change: impl FnOnce(&mut Vec<u8>),
    ) -> Did<()> {
        let mut state = self.handle.memory.state();
        state.check(Act::Write, &self.handle.path)?;
        let mut node = locked(&self.node);
        let data = node.data();
        let size = size(data.len());
        if data.try_reserve(size.saturating_sub(data.len())).is_err() {
            return Err(IoError::other(operation, &self.name, "EFBIG"));
        }
        data.resize(size, 0);
        change(data);
        node.wrote(now);
        Ok(())
    }
}

/// A place in a file. No file in memory gets to one past what memory holds.
fn place(at: u64) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

impl Opened for Random {
    fn read_at(&mut self, at: u64, max: usize) -> Did<Vec<u8>> {
        let mut state = self.handle.memory.state();
        state.read.insert(self.at.clone());
        let mut node = locked(&self.node);
        let rest = node.data().get(place(at)..).unwrap_or_default();
        Ok(rest[..rest.len().min(max)].to_vec())
    }

    fn write_at(&mut self, now: i64, at: u64, octets: &[u8]) -> Did<()> {
        let at = place(at);
        let end = at.saturating_add(octets.len());
        let copy = |data: &mut Vec<u8>| data[at..end].copy_from_slice(octets);
        self.change("write", now, |size| size.max(end), copy)
    }

    fn truncate(&mut self, now: i64, size: u64) -> Did<()> {
        self.change("truncate", now, |_| place(size), |_| ())
    }

    fn size(&mut self) -> Did<u64> {
        let _state = self.handle.memory.state();
        Ok(locked(&self.node).data().len() as u64)
    }

    fn sync(&mut self, data_only: bool) -> Did<()> {
        let word = if data_only { "sync_data" } else { "sync" };
        let mut state = self.handle.memory.state();
        state.note(word, Act::Sync, &self.handle.path)
    }

    fn lock(&mut self, lock: Lock, start: i64, length: i64) -> Did<bool> {
        let _state = self.handle.memory.state();
        let locks = &mut locked(&self.node).locks;
        Ok(hold(locks, self.handle.number, lock, start, length))
    }

    fn close(&mut self) -> Did<()> {
        let locks = &mut locked(&self.node).locks;
        hold(locks, self.handle.number, Lock::None, 0, 0);
        self.handle.close()
    }
}

/// Makes the lock of `handle` on some bytes of a file `lock`, unless another
/// handle's is in the way. What the handle holds on other bytes stays. A
/// `length` of 0 is every byte from `start` on.
pub(super) fn hold(
    locks: &mut Vec<Held>,
    handle: usize,
    lock: Lock,
    start: i64,
    length: i64,
) -> bool {
    let end = match length {
        0 => i64::MAX,
        length => start.saturating_add(length),
    };
    let wanted = Held {
        handle,
        start,
        end,
        exclusive: lock == Lock::Exclusive,
    };
    let meets = |held: &Held| held.start < wanted.end && wanted.start < held.end;
    let own = |held: &Held| held.handle == wanted.handle;
    let blocks = |held: &Held| !own(held) && meets(held) && (wanted.exclusive || held.exclusive);
    if lock != Lock::None && locks.iter().any(blocks) {
        return false;
    }
    let mut kept = Vec::new();
    for held in locks.drain(..) {
        if !own(&held) || !meets(&held) {
            kept.push(held);
            continue;
        }
        if held.start < wanted.start {
            let end = wanted.start;
            kept.push(Held { end, ..held });
        }
        if wanted.end < held.end {
            let start = wanted.end;
            kept.push(Held { start, ..held });
        }
    }
    if lock != Lock::None {
        kept.push(wanted);
    }
    *locks = kept;
    true
}

impl Backend for View {
    fn clock(&self, now: i64) {
        self.memory.state().now = now;
    }

    fn sandbox(&self) -> Option<Shared<Memory>> {
        (!self.confined()).then(|| self.memory.clone())
    }

    fn open(&self, path: &str) -> Did<Box<dyn Input>> {
        let (mut state, absolute) = self.begin("read", Act::Read, path)?;
        let at = self.there(&mut state, OPEN, path, true)?;
        let node = View::lookup(&state, path, &at)?;
        let mut node = locked(&node);
        if node.is_dir() {
            return Err(IoError::at(At::IsADirectory, path));
        }
        state.read.insert(at);
        Ok(Box::new(Reading {
            data: Cursor::new(node.data().clone()),
            handle: self.handle(&mut state, absolute),
        }))
    }

    fn create(&self, path: &str, mode: WriteMode) -> Did<Box<dyn Sink>> {
        let (mut state, absolute) = self.begin("write", Act::Create, path)?;
        let taken = |is_dir| match is_dir {
            true => Err(IoError::at(At::IsADirectory, path)),
            false => Ok(()),
        };
        if mode == WriteMode::ReplaceAtomically {
            let mut mode = 0o644;
            if let Ok(old) = self.find(&mut state, OPEN, path, true) {
                let old = locked(&old);
                taken(old.is_dir())?;
                mode = old.mode;
            }
            // It is written beside the other, under the cleaned path.
            let (above, _) = path.split_at(path.rfind('/').map_or(0, |at| at + 1));
            let beside = clean(&format!("{above}.tmp"));
            let beside = self.walk(&mut state, &beside, false, Missing::Made);
            beside.map_err(|why| {
                let why = self.failure(OPEN, path, why);
                self.making(&mut state, path, why)
            })?;
            return Ok(Box::new(Replacing {
                data: Vec::new(),
                mode,
                handle: self.handle(&mut state, absolute),
                view: View {
                    memory: self.memory.clone(),
                    cwd: self.cwd.clone(),
                    floor: self.floor.clone(),
                },
                path: path.to_owned(),
            }));
        }
        // A symlink is in the way of a new one whether or not it leads anywhere.
        let is_new = mode == WriteMode::New;
        let at = self.written(&mut state, path, !is_new)?;
        if is_new && state.nodes.contains_key(&at) {
            return Err(IoError::at(At::AlreadyExists, path));
        }
        taken(state.is_dir(&at) == Some(true))?;
        let node = match state.nodes.get(&at).cloned() {
            None => state.put(&at, Holds::File(Vec::new()), 0o644),
            Some(node) => {
                if mode == WriteMode::Replace {
                    let mut node = locked(&node);
                    node.data().clear();
                    node.wrote(state.now);
                }
                node
            }
        };
        let handle = self.handle(&mut state, absolute);
        Ok(Box::new(Appending { node, handle }))
    }

    /// Each write is in the file when it is made.
    fn buffers(&self) -> bool {
        false
    }

    fn open_file(&self, path: &str, access: Access) -> Did<Box<dyn Opened>> {
        let act = match access {
            Access::Read => Act::Read,
            _ => Act::Create,
        };
        let (mut state, absolute) = self.begin("open", act, path)?;
        let at = match access {
            Access::Create => self.written(&mut state, path, true)?,
            _ => self.there(&mut state, OPEN, path, true)?,
        };
        let node = match state.nodes.get(&at).cloned() {
            Some(node) if locked(&node).is_dir() => {
                return Err(IoError::at(At::IsADirectory, path));
            }
            Some(node) => node,
            None => state.put(&at, Holds::File(Vec::new()), 0o644),
        };
        let handle = self.handle(&mut state, absolute);
        Ok(Box::new(Random {
            name: path.into(),
            at,
            node,
            handle,
        }))
    }

    fn sync_dir(&self, path: &str) -> Did<()> {
        let (mut state, _) = self.begin("sync_dir", Act::Sync, path)?;
        self.directory(&mut state, path).map(drop)
    }

    fn list(&self, path: &str) -> Did<Vec<(Vec<u8>, Kind)>> {
        let (mut state, _) = self.begin("list", Act::List, path)?;
        let at = self.directory(&mut state, path)?;
        let entries = state.under(&at).filter(|path| dir(path) == at);
        let entry = |path: &String| {
            let kind = match state.nodes.get(path).map(|node| state.info(node).kind) {
                Some(kind) => kind,
                None => Kind::Other,
            };
            (base(path).into_bytes(), kind)
        };
        Ok(entries.map(entry).collect())
    }

    fn create_dir(&self, path: &str, parents: bool) -> Did<()> {
        let (mut state, _) = self.begin("create_dir", Act::Create, path)?;
        if !parents {
            let at = self.vacant(&mut state, MKDIR, path, Missing::Made)?;
            state.put(&at, Holds::Directory, 0o755);
            return Ok(());
        }
        let at = self.resolve(&mut state, MKDIR, path, false, Missing::MadeWithParents)?;
        if !state.nodes.contains_key(&at) {
            state.put(&at, Holds::Directory, 0o755);
            return Ok(());
        }
        // Beneath a directory, a file is what a directory is not made over.
        let is_link = |node: &Shares| matches!(locked(node).holds, Holds::Link(_));
        let is_taken = self.confined() && !state.nodes.get(&at).is_some_and(is_link);
        // A symlink will do when it leads to a directory. One that leads to
        // nothing is not to have it made.
        match self.find(&mut state, MKDIR, path, true) {
            Ok(node) if locked(&node).is_dir() => Ok(()),
            Ok(_) if is_taken => Err(IoError::at(At::AlreadyExists, path)),
            Ok(_) => Err(IoError::at(At::NotADirectory, path)),
            Err(why) if why.is(At::NotFound) => Err(IoError::at(At::AlreadyExists, path)),
            Err(why) => Err(why),
        }
    }

    fn remove(&self, path: &str) -> Did<()> {
        let (mut state, _) = self.begin("remove", Act::Remove, path)?;
        let at = self.there(&mut state, REMOVE, path, false)?;
        if at == self.floor || is_dot(path) {
            return Err(self.other(REMOVE, path, "EINVAL"));
        }
        if state.under(&at).next().is_some() {
            return Err(IoError::at(At::DirectoryNotEmpty, path));
        }
        state.nodes.remove(&at);
        Ok(())
    }

    fn remove_all(&self, path: &str) -> Did<()> {
        let (mut state, _) = self.begin("remove_all", Act::Remove, path)?;
        let name = match path.trim_end_matches('/') {
            "" => path,
            name => name,
        };
        let at = match self.walk(&mut state, name, false, Missing::Made) {
            Ok(at) if state.nodes.contains_key(&at) => at,
            Ok(_) | Err(Fault::At(At::NotFound)) => return Ok(()),
            Err(why) => return Err(self.failure(REMOVE_ALL, path, why)),
        };
        if at == self.floor || is_dot(path) {
            return Err(IoError::other("RemoveAll", path, "EINVAL"));
        }
        let under: Vec<String> = state.under(&at).cloned().collect();
        for path in under.iter().chain([&at]) {
            state.nodes.remove(path);
        }
        Ok(())
    }

    /// No rename goes over a directory, even an empty one.
    fn rename(&self, from: &str, to: &str) -> Did<()> {
        let [old, new] = [from, to].map(|path| Memory::absolute(&self.cwd, path));
        let mut state = self.memory.state();
        state.log.push(format!("rename {old} to {new}"));
        state.check(Act::Rename, &old)?;
        let out = |path, why| self.failure(RENAME, path, why);
        self.names(from).map_err(|why| out(from, why))?;
        self.names(to).map_err(|why| out(to, why))?;
        let source = self.there(&mut state, LSTAT, from, false)?;
        let moved = View::lookup(&state, from, &source)?;
        let is_dir = locked(&moved).is_dir();
        let target = self.resolve(&mut state, RENAME, to, false, Missing::Made);
        let target = target.map_err(|why| self.making(&mut state, to, why))?;
        let there = state.nodes.get(&target);
        if to.ends_with('/') && !is_dir && (there.is_none() || self.confined()) {
            return Err(IoError::at(At::NotFound, to));
        }
        let is_named_as = match self.confined() {
            true => source == target,
            false => from == to,
        };
        match there {
            // By another name it is the directory itself, which stays.
            Some(there) if Shared::ptr_eq(there, &moved) && !(is_dir && is_named_as) => {
                return Ok(());
            }
            Some(there) if locked(there).is_dir() => {
                return Err(IoError::at(At::AlreadyExists, to));
            }
            _ if source == self.floor || is_dot(from) => {
                return Err(self.other(RENAME, to, "EINVAL"));
            }
            Some(_) if is_dir => return Err(IoError::at(At::NotADirectory, to)),
            _ => {}
        }
        let inside = format!("{}/", source.trim_end_matches('/'));
        if is_dir && target.starts_with(&inside) {
            return Err(self.other(RENAME, to, "EINVAL"));
        }
        let mut moved = vec![source.clone()];
        moved.extend(state.under(&source).cloned());
        for path in moved {
            if let Some(node) = state.nodes.remove(&path) {
                let path = format!("{target}{}", &path[source.len()..]);
                state.nodes.insert(path, node);
            }
        }
        Ok(())
    }

    fn info(&self, path: &str, follow: bool) -> Did<Info> {
        let (word, operation) = match follow {
            true => ("metadata", STAT),
            false => ("link_metadata", LSTAT),
        };
        let (mut state, _) = self.begin(word, Act::Metadata, path)?;
        let node = self.find(&mut state, operation, path, follow)?;
        Ok(state.info(&node))
    }

    fn symlink(&self, path: &str, target: &str) -> Did<()> {
        let (mut state, _) = self.begin("create_symlink", Act::Create, path)?;
        let at = self.vacant(&mut state, SYMLINK, path, Missing::Refused)?;
        state.put(&at, Holds::Link(target.to_owned()), 0o777);
        Ok(())
    }

    fn read_link(&self, path: &str) -> Did<String> {
        let (mut state, _) = self.begin("read_link", Act::Metadata, path)?;
        let node = self.find(&mut state, READLINK, path, false)?;
        let node = locked(&node);
        match &node.holds {
            Holds::Link(target) => Ok(target.clone()),
            _ => Err(self.other(READLINK, path, "EINVAL")),
        }
    }

    fn set_mode(&self, path: &str, mode: u32) -> Did<()> {
        let (mut state, _) = self.begin("set_mode", Act::Metadata, path)?;
        let node = self.find(&mut state, CHMOD, path, true)?;
        let mut node = locked(&node);
        node.mode = mode.into();
        node.changed = state.now;
        Ok(())
    }

    fn set_times(&self, path: &str, modified: Option<i64>, accessed: Option<i64>) -> Did<()> {
        let (mut state, _) = self.begin("set_times", Act::Metadata, path)?;
        let node = self.find(&mut state, CHTIMES, path, true)?;
        let mut node = locked(&node);
        node.modified = modified.unwrap_or(node.modified);
        node.accessed = accessed.unwrap_or(node.accessed);
        node.changed = state.now;
        Ok(())
    }

    fn link(&self, path: &str, target: &str) -> Did<()> {
        let (mut state, _) = self.begin("create_link", Act::Create, path)?;
        let out = |why| self.failure(LINK, path, why);
        self.names(path).map_err(out)?;
        let node = self.find(&mut state, LSTAT, target, false)?;
        if locked(&node).is_dir() {
            return Err(IoError::at(At::PermissionDenied, target));
        }
        let at = self.vacant(&mut state, LINK, path, Missing::Refused)?;
        locked(&node).changed = state.now;
        state.nodes.insert(at, node);
        Ok(())
    }

    fn set_owner(&self, path: &str, owner: (u32, u32), follow: bool) -> Did<()> {
        let (word, operation) = match follow {
            true => ("set_owner", CHOWN),
            false => ("set_link_owner", LCHOWN),
        };
        let (mut state, _) = self.begin(word, Act::Metadata, path)?;
        let node = self.find(&mut state, operation, path, follow)?;
        let mut node = locked(&node);
        node.owner = Some((owner.0.into(), owner.1.into()));
        node.changed = state.now;
        Ok(())
    }

    fn disk_usage(&self, path: &str) -> Did<[u64; 3]> {
        let (mut state, _) = self.begin("disk_usage", Act::Metadata, path)?;
        self.find(&mut state, OPEN, path, true)?;
        // A file of several names is counted once.
        let sizes: BTreeMap<u64, u64> = state
            .nodes
            .values()
            .filter_map(|node| match &*locked(node) {
                Node {
                    holds: Holds::File(data),
                    number,
                    ..
                } => Some((*number, data.len() as u64)),
                _ => None,
            })
            .collect();
        let used = sizes.values().sum();
        let free = CAPACITY.saturating_sub(used);
        Ok([CAPACITY, free, free])
    }

    /// Memory has no users.
    fn owner_name(&self, _: u32, _: bool) -> Did<Option<String>> {
        Ok(None)
    }

    fn within(&self, path: &str) -> Did<Shared<dyn Backend>> {
        let at = self.directory(&mut self.memory.state(), path)?;
        Ok(Shared::new(View {
            memory: self.memory.clone(),
            cwd: at.clone(),
            floor: at,
        }))
    }

    fn temp_dir(&self) -> Did<String> {
        Ok("/tmp".to_owned())
    }

    fn make_temp_dir(&self) -> Did<String> {
        if self.confined() {
            return Err(NO_TEMP_DIR);
        }
        let mut state = self.memory.state();
        state.make_dirs("/tmp");
        loop {
            state.temporary += 1;
            let path = format!("/tmp/nomi-{}", state.temporary);
            if !state.nodes.contains_key(&path) {
                state.log.push(format!("create_dir {path}"));
                state.put(&path, Holds::Directory, 0o700);
                return Ok(path);
            }
        }
    }

    fn current_dir(&self) -> Did<String> {
        Ok(self.cwd.clone())
    }
}
