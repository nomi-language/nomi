//! The standard library that the server runs: its files, parsed, and where an
//! editor opens one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use nomi_check::source::Sources;
use nomi_syntax::diagnostic::Failure;

use crate::view::View;

/// How many hexadecimal digits name a version's directory.
const VERSION: usize = 16;

pub struct Library {
    /// Std's files, which every program's are added to.
    pub sources: Sources,
    /// Where the copy of this version is.
    copy: OnceLock<PathBuf>,
    view: OnceLock<Arc<View>>,
}

impl Library {
    /// Std checked by itself, for a request in one of its files. The first
    /// that asks waits for the check.
    pub fn view(self: &Arc<Library>) -> Arc<View> {
        let made = self.view.get_or_init(|| Arc::new(View::of_std(self)));
        made.clone()
    }

    pub fn load() -> Result<Library, Failure> {
        Ok(Library {
            sources: nomi_compile::std::shared().cloned().map_err(Clone::clone)?,
            copy: OnceLock::new(),
            view: OnceLock::new(),
        })
    }

    /// The text of the module `std/<name>`.
    pub fn text(&self, name: &str) -> Option<&str> {
        let file = self.sources.find(&format!("std/{name}"))?;
        Some(&self.sources[file].text)
    }

    /// A file on the disk with the text of the module `std/<name>`: the source
    /// tree's when it is there and is what this server was built from, and
    /// else a copy in the user's cache.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        let text = self.text(name)?;
        let tree = std::env::var_os("NOMI_STD_PATH").filter(|x| !x.is_empty());
        let tree = tree.map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std"),
            PathBuf::from,
        );
        let named = format!("{name}.nomi");
        let own = tree.canonicalize().map(|x| x.join(&named)).ok();
        if let Some(own) = own.filter(|x| fs::read(x).is_ok_and(|x| x == text.as_bytes())) {
            return Some(own);
        }
        let copy = self.copy.get_or_init(|| root().join(self.version()));
        if !copy.join(&named).is_file() {
            // An editor that opens the path finds no file when this fails.
            _ = self.write(copy);
        }
        Some(copy.join(named))
    }

    /// Each module's path under `std/`, with its text, in the order of the
    /// paths.
    fn files(&self) -> Vec<(String, &str)> {
        let files = self.sources.ids().map(|x| &self.sources[x]);
        let named = files.filter_map(|x| {
            let name = x.module.strip_prefix("std/")?;
            Some((format!("{name}.nomi"), &*x.text))
        });
        let mut out: Vec<_> = named.collect();
        out.sort();
        out
    }

    /// The name of this version's directory: a hash of its files, made as the
    /// Go server makes its own (`internal/stdcache`). `nomi cache` knows the
    /// directory by it. The Go server's std has the fixtures of std's tests
    /// too, so the two never have the same name.
    fn version(&self) -> String {
        let files = self.files().into_iter();
        let all: Vec<u8> = files
            .flat_map(|(path, text)| [path.as_bytes(), b"\0", text.as_bytes(), b"\0"].concat())
            .collect();
        let hex = nomi_crypto::sha256(&all).into_iter();
        let mut hex: String = hex.map(|x| format!("{x:02x}")).collect();
        hex.truncate(VERSION);
        hex
    }

    /// Writes the files beside `to` and then names their directory that, so a
    /// reader finds all of them or none.
    fn write(&self, to: &Path) -> io::Result<()> {
        let made = to.with_file_name(format!(".tmp-{}", std::process::id()));
        let written = self.files().into_iter().try_for_each(|(path, text)| {
            let path = made.join(path);
            path.parent().map_or(Ok(()), fs::create_dir_all)?;
            fs::write(&path, text)?;
            let mut may = fs::metadata(&path)?.permissions();
            may.set_readonly(true);
            fs::set_permissions(&path, may)
        });
        let done = written.and_then(|()| fs::rename(&made, to));
        if done.is_err() {
            _ = fs::remove_dir_all(&made);
        }
        done
    }
}

/// The directory of the copies, which `nomi cache clean std` empties.
fn root() -> PathBuf {
    let set = |name| std::env::var_os(name).filter(|x| !x.is_empty());
    let home = || {
        let home = set("HOME").or_else(|| set("USERPROFILE"));
        home.map(|x| Path::new(&x).join(".cache/nomi"))
    };
    let cache = set("NOMI_STD_CACHE_ROOT").map(PathBuf::from).or_else(home);
    let cache = cache.unwrap_or_else(|| std::env::temp_dir().join("nomi-cache"));
    cache.join("std")
}

/// The name under `std/` of the module that the file at `path` is, when the
/// file is one of a standard library: this server's, another version's, or a
/// source tree's.
pub fn module_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?.strip_suffix(".nomi")?;
    let dir = path.parent()?;
    if is_root(dir) {
        return Some(name.to_string());
    }
    let above = dir.file_name()?.to_str()?;
    if !dir.parent().is_some_and(is_root) || above == name {
        return None;
    }
    // A module that is nested has its parent's file beside its directory. A
    // project below some directory called `std` has none.
    let is_nested = above == "_fixtures" || dir.with_extension("nomi").is_file();
    is_nested.then(|| format!("{above}/{name}"))
}

/// Whether `dir` holds a standard library: `std`, or a version of the copies.
pub fn is_root(dir: &Path) -> bool {
    let name = |x: &Path| x.file_name().and_then(|x| x.to_str()).map(String::from);
    let is_version = |x: String| {
        let is_digit = |x: u8| matches!(x, b'0'..=b'9' | b'a'..=b'f');
        x.len() == VERSION && x.bytes().all(is_digit)
    };
    let is_std = |x: &Path| name(x).is_some_and(|x| x == "std");
    is_std(dir) || name(dir).is_some_and(is_version) && dir.parent().is_some_and(is_std)
}
