//! All that a cache or a project has written to a disk. A file is replaced whole, so that no
//! reader sees a part of one, and a directory is made beside its place.

use std::fs::{self, File, OpenOptions};
use std::io::{Result, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// What starts the name of an entry that is being written.
pub const TEMPORARY: &str = ".tmp-";

/// Who may use an entry, as a Unix mode.
#[derive(Clone, Copy)]
pub struct Mode(pub u32);

/// A file of a project.
pub const SHARED: Mode = Mode(0o644);
/// A file that `nomi` keeps for itself.
pub const PRIVATE: Mode = Mode(0o600);

/// A path in `dir` that nothing has, for what will be called `name`.
pub fn beside(dir: &Path, name: &str) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    let time = time.map_or(0, |x| x.as_nanos());
    let process = std::process::id();
    dir.join(format!("{TEMPORARY}{name}-{process}-{time}-{count}"))
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Puts `data` at `path`, in place of what is there.
pub fn replace(path: &Path, data: &[u8], mode: Mode) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let made = beside(dir, &name_of(path));
    let write = || {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&made)?;
        file.write_all(data)?;
        set_mode(&made, mode)?;
        drop(file);
        fs::rename(&made, path)
    };
    let done = write();
    if done.is_err() {
        // What was written of it is of no use.
        let _ = fs::remove_file(&made);
    }
    done
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: Mode) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode.0))
}

#[cfg(not(unix))]
fn set_mode(path: &Path, mode: Mode) -> Result<()> {
    let mut now = fs::metadata(path)?.permissions();
    now.set_readonly(mode.0 & 0o200 == 0);
    fs::set_permissions(path, now)
}

/// Sets when the file or the directory at `path` was last changed.
pub fn set_modified(path: &Path, time: SystemTime) -> Result<()> {
    to_set_times(path)?.set_modified(time)
}

#[cfg(not(windows))]
fn to_set_times(path: &Path) -> Result<File> {
    File::open(path)
}

/// Windows sets no time through a file that was opened to be read, and opens a
/// directory only when it is asked to.
#[cfg(windows)]
fn to_set_times(path: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// A directory that goes with what is in it when this does, unless it was
/// renamed.
pub struct Temporary(PathBuf);

impl Temporary {
    /// An empty one in `dir`, for what will be called `name`.
    pub fn new(dir: &Path, name: &str) -> Result<Temporary> {
        fs::create_dir_all(dir)?;
        let path = beside(dir, name);
        fs::create_dir(&path)?;
        Ok(Temporary(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // One that stays is removed when the cache is next cleared of what is
        // old.
        let _ = remove_tree(&self.0);
    }
}

/// Does `act` to `path` and to all below it, a directory before what it holds.
/// Links are not followed.
fn each(path: &Path, act: &mut dyn FnMut(&Path, bool)) {
    let is_dir = fs::symlink_metadata(path).is_ok_and(|x| x.is_dir());
    act(path, is_dir);
    if is_dir {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            each(&entry.path(), act);
        }
    }
}

/// Takes the right to write from a tree.
pub fn seal(path: &Path) {
    // A tree that keeps it is read all the same.
    each(path, &mut |path, is_dir| {
        let _ = set_mode(path, Mode(if is_dir { 0o555 } else { 0o444 }));
    });
}

/// Removes a tree, and one that is sealed too.
pub fn remove_tree(path: &Path) -> Result<()> {
    each(path, &mut |path, is_dir| {
        if is_dir || cfg!(windows) {
            let _ = set_mode(path, Mode(0o755));
        }
    });
    match fs::symlink_metadata(path) {
        Ok(x) if x.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    }
}

/// The names in the directory `dir`, in order, each with whether it is a
/// directory and no link to one. None when `dir` cannot be read.
pub fn names(dir: &Path) -> Option<Vec<(String, bool)>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let is_dir = entry.file_type().is_ok_and(|x| x.is_dir());
        out.push((entry.file_name().to_string_lossy().into_owned(), is_dir));
    }
    out.sort();
    Some(out)
}
