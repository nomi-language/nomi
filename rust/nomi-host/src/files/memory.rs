//! The file system in memory: the sandbox `std::fs::testing.run` makes, and
//! the one a tour block starts from (internal/stdio/memfs.go).
//!
//! It answers what the disk answers for the same operation. Beside the files
//! it keeps what a test asks for: each operation in order, the handles still
//! open, and the failures to answer with.
//!
//! A path is resolved a name at a time, as a kernel does it. A symlink before
//! the last name is followed, and `..` goes to the parent of the directory
//! reached. Modes and owners are kept, and nothing is refused for them.
//!
//! A lock is on the bytes of a file and belongs to one handle, by the rules
//! of the locks an operating system keeps for an open file.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::sync::{Mutex, MutexGuard};

use nomi_rt::{Shared, Value};

use super::{
    escapes, parent_of, Access, Backend, Info, Kind, Lock, Opened, WriteMode, NO_TEMP_DIR,
};
use crate::io_error::{At, Did, IoError};
use crate::path::{base, clean, dir};
use crate::streams::{locked, Input};
use crate::writers::Sink;

/// How many symlinks one path may pass through.
const MOST_LINKS: usize = 40;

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

    /// The path of the node that `path` names. Each symlink before the last
    /// name is followed, and the last one when `follow` is set. A path that
    /// comes to something missing, or to a file where there has to be a
    /// directory, is as far as it got with the rest of its names after it.
    fn resolve(
        &self,
        state: &State,
        operation: &'static str,
        path: &str,
        follow: bool,
    ) -> Did<String> {
        let mut at = self.cwd.clone();
        let mut rest = path.to_owned();
        if path.starts_with('/') {
            at = self.floor.clone();
            if self.confined() {
                let whole = clean(path);
                let inside = whole.strip_prefix(&*self.floor);
                match inside.filter(|rest| rest.is_empty() || rest.starts_with('/')) {
                    Some(inside) => rest = inside.to_owned(),
                    None => return Err(escapes(path)),
                }
            }
        }
        let named = |path: &str| -> Vec<String> {
            let names = path.split('/').filter(|name| !name.is_empty());
            names.rev().map(str::to_owned).collect()
        };
        // The next name is the last.
        let mut names = named(&rest);
        let mut links = 0;
        while let Some(name) = names.pop() {
            if name == "." {
                continue;
            }
            if name == ".." {
                if at != self.floor {
                    at = dir(&at);
                } else if self.confined() {
                    return Err(escapes(path));
                }
                continue;
            }
            let next = format!("{}/{name}", at.trim_end_matches('/'));
            let node = state.nodes.get(&next).map(|node| locked(node));
            match node.as_ref().map(|node| &node.holds) {
                Some(Holds::Link(target)) if follow || !names.is_empty() => {
                    links += 1;
                    if links > MOST_LINKS {
                        return Err(IoError::other(operation, path, "ELOOP"));
                    }
                    if target.starts_with('/') {
                        if self.confined() {
                            return Err(escapes(path));
                        }
                        at = "/".to_owned();
                    }
                    names.extend(named(target));
                }
                Some(Holds::Directory) => at = next,
                _ => {
                    names.push(next);
                    names.reverse();
                    return Ok(names.join("/"));
                }
            }
        }
        Ok(at)
    }

    /// Why nothing is at `at`.
    fn absent(state: &State, path: &str, at: &str) -> IoError {
        let mut above = dir(at);
        while above != "/" {
            match state.is_dir(&above) {
                Some(true) => break,
                Some(false) => return IoError::at(At::NotADirectory, path),
                None => above = dir(&above),
            }
        }
        IoError::at(At::NotFound, path)
    }

    fn lookup(state: &State, path: &str, at: &str) -> Did<Shares> {
        let node = state.nodes.get(at).cloned();
        node.ok_or_else(|| View::absent(state, path, at))
    }

    /// Whether what is at `at` is a directory.
    fn is_dir(state: &State, path: &str, at: &str) -> Did<bool> {
        let is_dir = state.is_dir(at);
        is_dir.ok_or_else(|| View::absent(state, path, at))
    }

    /// The node that `path` names.
    fn find(
        &self,
        state: &State,
        operation: &'static str,
        path: &str,
        follow: bool,
    ) -> Did<Shares> {
        let at = self.resolve(state, operation, path, follow)?;
        View::lookup(state, path, &at)
    }

    /// Checks that the directory `at` would be made in is there. A missing one
    /// is named as `path` writes it.
    fn parent_for(state: &State, path: &str, at: &str) -> Did<()> {
        let above = dir(at);
        match state.is_dir(&above) {
            Some(true) => return Ok(()),
            Some(false) => return Err(IoError::at(At::NotADirectory, path)),
            None => {}
        }
        let absent = View::absent(state, path, &above);
        if absent.is(At::NotADirectory) {
            return Err(absent);
        }
        let named = parent_of(path).unwrap_or(".");
        Err(IoError::at(At::NotFound, named))
    }

    /// The node of a directory.
    fn directory(&self, state: &State, path: &str) -> Did<String> {
        let at = self.resolve(state, "open", path, true)?;
        match View::is_dir(state, path, &at)? {
            true => Ok(at),
            false => Err(IoError::at(At::NotADirectory, path)),
        }
    }

    /// Where something new goes.
    fn vacant(&self, state: &State, operation: &'static str, path: &str) -> Did<String> {
        let at = self.resolve(state, operation, path, false)?;
        if state.nodes.contains_key(&at) {
            return Err(IoError::at(At::AlreadyExists, path));
        }
        View::parent_for(state, path, &at)?;
        Ok(at)
    }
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
    handle: Handle,
    view: View,
    path: String,
    at: String,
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
        let mut state = self.view.memory.state();
        View::parent_for(&state, &self.path, &self.at)?;
        let mut mode = 0o644;
        if let Ok(old) = self.view.find(&state, "open", &self.path, true) {
            let old = locked(&old);
            if old.is_dir() {
                return Err(IoError::at(At::IsADirectory, &self.path));
            }
            mode = old.mode;
        }
        let data = std::mem::take(&mut self.data);
        state.put(&self.at, Holds::File(data), mode);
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

    fn sandbox(&self) -> Option<&Memory> {
        (!self.confined()).then_some(&self.memory)
    }

    fn open(&self, path: &str) -> Did<Box<dyn Input>> {
        let (mut state, absolute) = self.begin("read", Act::Read, path)?;
        let at = self.resolve(&state, "open", path, true)?;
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
        let taken = |state: &State, at: &str| match state.is_dir(at) {
            Some(true) => Err(IoError::at(At::IsADirectory, path)),
            _ => Ok(()),
        };
        if mode == WriteMode::ReplaceAtomically {
            if let Ok(led_to) = self.resolve(&state, "open", path, true) {
                taken(&state, &led_to)?;
            }
            // A symlink is replaced itself.
            let at = self.resolve(&state, "open", path, false)?;
            View::parent_for(&state, path, &at)?;
            return Ok(Box::new(Replacing {
                data: Vec::new(),
                handle: self.handle(&mut state, absolute),
                view: View {
                    memory: self.memory.clone(),
                    cwd: self.cwd.clone(),
                    floor: self.floor.clone(),
                },
                path: path.to_owned(),
                at,
            }));
        }
        if mode == WriteMode::New {
            // A symlink is in the way whether or not it leads anywhere.
            let at = self.resolve(&state, "open", path, false)?;
            if state.nodes.contains_key(&at) {
                return Err(IoError::at(At::AlreadyExists, path));
            }
        }
        let at = self.resolve(&state, "open", path, true)?;
        View::parent_for(&state, path, &at)?;
        taken(&state, &at)?;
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
        let at = self.resolve(&state, "open", path, true)?;
        let node = match state.nodes.get(&at).cloned() {
            Some(node) if locked(&node).is_dir() => {
                return Err(IoError::at(At::IsADirectory, path));
            }
            Some(node) => node,
            None if access == Access::Create => {
                View::parent_for(&state, path, &at)?;
                state.put(&at, Holds::File(Vec::new()), 0o644)
            }
            None => return Err(View::absent(&state, path, &at)),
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
        let (state, _) = self.begin("sync_dir", Act::Sync, path)?;
        self.directory(&state, path).map(drop)
    }

    fn list(&self, path: &str) -> Did<Vec<(Vec<u8>, Kind)>> {
        let (state, _) = self.begin("list", Act::List, path)?;
        let at = self.directory(&state, path)?;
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
            let at = self.vacant(&state, "mkdir", path)?;
            state.put(&at, Holds::Directory, 0o755);
            return Ok(());
        }
        let at = self.resolve(&state, "mkdir", path, true)?;
        match state.is_dir(&at) {
            Some(true) => return Ok(()),
            Some(false) => return Err(IoError::at(At::AlreadyExists, path)),
            None => {}
        }
        let absent = View::absent(&state, path, &at);
        if absent.is(At::NotADirectory) {
            return Err(absent);
        }
        state.make_dirs(&clean(&at));
        Ok(())
    }

    fn remove(&self, path: &str) -> Did<()> {
        let (mut state, _) = self.begin("remove", Act::Remove, path)?;
        let at = self.resolve(&state, "remove", path, false)?;
        let is_dir = View::is_dir(&state, path, &at)?;
        if is_dir && state.under(&at).next().is_some() {
            return Err(IoError::at(At::DirectoryNotEmpty, path));
        }
        if at == self.floor {
            return Err(IoError::other("remove", path, "EBUSY"));
        }
        state.nodes.remove(&at);
        Ok(())
    }

    fn remove_all(&self, path: &str) -> Did<()> {
        let (mut state, _) = self.begin("remove_all", Act::Remove, path)?;
        let at = self.resolve(&state, "remove", path, false)?;
        if state.is_dir(&at) == Some(true) {
            let under: Vec<String> = state.under(&at).cloned().collect();
            for path in under {
                state.nodes.remove(&path);
            }
        }
        if at != self.floor {
            state.nodes.remove(&at);
        }
        Ok(())
    }

    fn rename(&self, from: &str, to: &str) -> Did<()> {
        let [old, new] = [from, to].map(|path| Memory::absolute(&self.cwd, path));
        let mut state = self.memory.state();
        state.log.push(format!("rename {old} to {new}"));
        state.check(Act::Rename, &old)?;
        let source = self.resolve(&state, "rename", from, false)?;
        let target = self.resolve(&state, "rename", to, false)?;
        let is_dir = View::is_dir(&state, from, &source)?;
        View::parent_for(&state, to, &target)?;
        if source == target {
            return Ok(());
        }
        let inside = format!("{}/", source.trim_end_matches('/'));
        if is_dir && target.starts_with(&inside) {
            return Err(IoError::other("rename", to, "EINVAL"));
        }
        match (state.is_dir(&target), is_dir) {
            (Some(true), false) => return Err(IoError::at(At::IsADirectory, to)),
            (Some(false), true) => return Err(IoError::at(At::NotADirectory, to)),
            (Some(true), true) if state.under(&target).next().is_some() => {
                return Err(IoError::at(At::DirectoryNotEmpty, to));
            }
            _ => {}
        }
        let mut moved = vec![source.clone()];
        if is_dir {
            moved.extend(state.under(&source).cloned());
        }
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
            true => ("metadata", "stat"),
            false => ("link_metadata", "lstat"),
        };
        let (state, _) = self.begin(word, Act::Metadata, path)?;
        let node = self.find(&state, operation, path, follow)?;
        Ok(state.info(&node))
    }

    fn symlink(&self, path: &str, target: &str) -> Did<()> {
        let (mut state, _) = self.begin("create_symlink", Act::Create, path)?;
        let at = self.vacant(&state, "symlink", path)?;
        state.put(&at, Holds::Link(target.to_owned()), 0o777);
        Ok(())
    }

    fn read_link(&self, path: &str) -> Did<String> {
        let (state, _) = self.begin("read_link", Act::Metadata, path)?;
        let node = self.find(&state, "readlink", path, false)?;
        let node = locked(&node);
        match &node.holds {
            Holds::Link(target) => Ok(target.clone()),
            _ => Err(IoError::other("readlink", path, "EINVAL")),
        }
    }

    fn set_mode(&self, path: &str, mode: u32) -> Did<()> {
        let (state, _) = self.begin("set_mode", Act::Metadata, path)?;
        let node = self.find(&state, "chmod", path, true)?;
        let mut node = locked(&node);
        node.mode = mode.into();
        node.changed = state.now;
        Ok(())
    }

    fn set_times(&self, path: &str, modified: Option<i64>, accessed: Option<i64>) -> Did<()> {
        let (state, _) = self.begin("set_times", Act::Metadata, path)?;
        let node = self.find(&state, "chtimes", path, true)?;
        let mut node = locked(&node);
        node.modified = modified.unwrap_or(node.modified);
        node.accessed = accessed.unwrap_or(node.accessed);
        node.changed = state.now;
        Ok(())
    }

    fn link(&self, path: &str, target: &str) -> Did<()> {
        let (mut state, _) = self.begin("create_link", Act::Create, path)?;
        let node = self.find(&state, "link", target, false)?;
        if locked(&node).is_dir() {
            return Err(IoError::at(At::PermissionDenied, target));
        }
        let at = self.vacant(&state, "link", path)?;
        locked(&node).changed = state.now;
        state.nodes.insert(at, node);
        Ok(())
    }

    fn set_owner(&self, path: &str, owner: (u32, u32), follow: bool) -> Did<()> {
        let word = if follow {
            "set_owner"
        } else {
            "set_link_owner"
        };
        let (state, _) = self.begin(word, Act::Metadata, path)?;
        let node = self.find(&state, "chown", path, follow)?;
        let mut node = locked(&node);
        node.owner = Some((owner.0.into(), owner.1.into()));
        node.changed = state.now;
        Ok(())
    }

    fn disk_usage(&self, path: &str) -> Did<[u64; 3]> {
        let (state, _) = self.begin("disk_usage", Act::Metadata, path)?;
        self.find(&state, "statfs", path, true)?;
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

    fn within(&self, path: &str) -> Did<Box<dyn Backend>> {
        let at = self.directory(&self.memory.state(), path)?;
        Ok(Box::new(View {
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
