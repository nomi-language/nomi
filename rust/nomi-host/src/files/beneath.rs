//! A directory that no path leads out of, by the rules of Go's `os.Root`
//! (os/root_openat.go).
//!
//! [`Root`] holds the directory open and finds a path beneath it one name at
//! a time, each in the open directory of the one before it. No call it makes
//! follows a symlink: it reads the link and goes on with the names of its
//! target, so a link that takes a name's place at any moment is met as a link
//! or not at all. A path that starts with a slash leads out, and so does a
//! link to one, whatever it names. A `..` drops the name before it once that
//! name is known to be a directory and no link, and the search starts again
//! at the directory. One with no name before it leads out.
//!
//! An operation gets the [`Place`] that the search ends at. One of the whole
//! disk gets a [`Place`] too, whose name is the path, so an operation is
//! written once for both.

use std::fs::File;
use std::io::{Error, ErrorKind};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{
    fstat, mkdirat, openat, readlinkat, statat, unlinkat, AtFlags, Dir, FileType, Mode, OFlags,
    Stat, CWD,
};
use rustix::io::{retry_on_intr, Errno};

/// How many links a path may go through.
const MOST_LINKS: usize = 8;

/// How many names a search takes, and how many times it starts again. One that
/// is past both is given up.
const MOST_STEPS: usize = 255;
const MOST_RESTARTS: usize = 8;

/// Why an operation failed.
#[derive(Debug)]
pub(super) enum Fault {
    /// The path leads out of the directory.
    Escapes,
    Os(Error),
    /// As `Os`, in a step that the error names in the operation's place.
    Step(&'static str, Error),
}

impl Fault {
    /// This one where Go's error no longer says that the path leads out
    /// (rust/go-defects.md).
    pub(super) fn unsaid(self) -> Fault {
        match self {
            Fault::Escapes => Fault::Os(Error::other("the path leads out")),
            fault => fault,
        }
    }

    pub(super) fn is_missing(&self) -> bool {
        match self {
            Fault::Escapes => false,
            Fault::Os(error) | Fault::Step(_, error) => error.kind() == ErrorKind::NotFound,
        }
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Fault {
        Fault::Os(error)
    }
}

impl From<Errno> for Fault {
    fn from(error: Errno) -> Fault {
        Fault::Os(error.into())
    }
}

/// Why an operation did not end at a place.
pub(super) enum Stop {
    /// It is a link to this, which is to be followed.
    Link(Vec<u8>),
    Fault(Fault),
}

impl<E: Into<Fault>> From<E> for Stop {
    fn from(error: E) -> Stop {
        Stop::Fault(error.into())
    }
}

/// What a slash at the end of a path asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Slash {
    Directory,
    /// A directory, or nothing.
    DirectoryToBe,
    /// The operation does not follow a link before the slash either.
    Nothing,
}

/// What Go has a slash ask for of a directory that is made.
const OF_A_NEW_DIRECTORY: Slash = match cfg!(any(target_os = "linux", target_os = "openbsd")) {
    true => Slash::Nothing,
    false => Slash::DirectoryToBe,
};

/// A name in an open directory.
pub(super) struct Place<'a> {
    pub(super) dir: BorrowedFd<'a>,
    pub(super) name: &'a [u8],
    /// Whether the operating system may not follow a link here.
    beneath: bool,
    /// Whether the path has a slash after the name, when it is not in it.
    pub(super) slash: bool,
}

impl Place<'_> {
    /// A path of the whole disk.
    pub(super) fn whole(path: &str) -> Place<'_> {
        Place {
            dir: CWD,
            name: path.as_bytes(),
            beneath: false,
            slash: false,
        }
    }

    /// What a link here leads to, or `None` when none is here.
    fn target(&self) -> Option<Vec<u8>> {
        let target = retry_on_intr(|| readlinkat(self.dir, self.name, Vec::new()));
        target.ok().map(|target| target.into_bytes())
    }

    /// Asks to go on at the target when a link is here, and says `error` when
    /// none is.
    fn link_or(&self, error: Errno) -> Stop {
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

    pub(super) fn open(&self, flags: OFlags, mode: Mode) -> Result<File, Stop> {
        let mut flags = flags | OFlags::CLOEXEC;
        flags.set(OFlags::NOFOLLOW, self.beneath);
        let opened = retry_on_intr(|| openat(self.dir, self.name, flags, mode));
        // A file that is to be new does not take the place of a link's target.
        let follows = self.beneath && !flags.contains(OFlags::CREATE | OFlags::EXCL);
        match opened {
            // What a system says of a link.
            Err(error @ (Errno::LOOP | Errno::MLINK | Errno::NOTDIR)) if follows => {
                Err(self.link_or(error))
            }
            opened => Ok(opened?.into()),
        }
    }

    /// Opens a directory, and no link to one, to find a name in it.
    fn enter(&self) -> Result<OwnedFd, Stop> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::DIRECTORY;
        let entered = retry_on_intr(|| openat(self.dir, self.name, flags, Mode::empty()));
        entered.map_err(|error| match error {
            Errno::LOOP | Errno::MLINK | Errno::NOTDIR => self.link_or(error),
            // What some systems say of a socket.
            error if error == Errno::NOTSUP || error == Errno::OPNOTSUPP => Errno::NOTDIR.into(),
            error => error.into(),
        })
    }

    pub(super) fn stat(&self, follow: bool) -> Result<Stat, Stop> {
        let flags = match follow {
            true => self.followed()?,
            false => AtFlags::SYMLINK_NOFOLLOW,
        };
        Ok(retry_on_intr(|| statat(self.dir, self.name, flags))?)
    }

    pub(super) fn make_dir(&self, mode: Mode) -> rustix::io::Result<()> {
        retry_on_intr(|| mkdirat(self.dir, self.name, mode))
    }

    fn unlink(&self, flags: AtFlags) -> rustix::io::Result<()> {
        retry_on_intr(|| unlinkat(self.dir, self.name, flags))
    }

    /// Removes a file, or an empty directory.
    pub(super) fn remove(&self) -> rustix::io::Result<()> {
        let Err(file) = self.unlink(AtFlags::empty()) else {
            return Ok(());
        };
        match self.unlink(AtFlags::REMOVEDIR) {
            // It is no directory, so the file's error is what went wrong.
            Err(Errno::NOTDIR) => Err(file),
            removed => removed,
        }
    }

    /// Removes what is here with everything under it, and no link's target
    /// (`removeAllFrom` in os/removeall_at.go).
    pub(super) fn remove_all(&self) -> rustix::io::Result<()> {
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
                    if let Err(error) = under.remove_all() {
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
pub(super) fn entries(dir: &mut Dir) -> rustix::io::Result<Vec<(Vec<u8>, FileType)>> {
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
                Ok(info) => file_type(&info),
                Err(Errno::NOENT) => continue,
                Err(error) => return Err(error),
            },
            known => known,
        };
        found.push((name.to_vec(), kind));
    }
    Ok(found)
}

pub(super) fn file_type(info: &Stat) -> FileType {
    FileType::from_raw_mode(info.st_mode as _)
}

pub(super) struct Root {
    dir: OwnedFd,
    /// Its absolute path, as the program sees it.
    pub(super) path: String,
}

impl Root {
    /// Of an open file, which has to be a directory. `path` is its absolute
    /// path.
    pub(super) fn of(dir: File, path: String) -> Result<Root, Fault> {
        if file_type(&fstat(&dir)?) != FileType::Directory {
            // What Go says here has no code.
            return Err(Fault::Step("open", Error::other("not a directory")));
        }
        let dir = dir.into();
        Ok(Root { dir, path })
    }

    /// Does `act` at the place a path names. It is done again at a link's
    /// target when it asks for that.
    pub(super) fn at<T>(
        &self,
        path: &str,
        slash: Slash,
        act: impl FnMut(&Place) -> Result<T, Stop>,
    ) -> Result<T, Fault> {
        self.search(path, slash, |place| place.enter(), act)
    }

    /// `at`, where `enter` opens each directory that the path goes through.
    fn search<T>(
        &self,
        path: &str,
        slash: Slash,
        enter: impl Fn(&Place) -> Result<OwnedFd, Stop>,
        mut act: impl FnMut(&Place) -> Result<T, Stop>,
    ) -> Result<T, Fault> {
        // The names that are left to find, the next one last. Those found are
        // directories and no links, and the last of them is open.
        let (mut names, mut ends) = split(path.as_bytes(), Vec::new())?;
        names.reverse();
        let mut found: Vec<Vec<u8>> = Vec::new();
        let mut open: Option<OwnedFd> = None;
        let (mut steps, mut restarts, mut links) = (0, 0, 0);
        while let Some(name) = names.pop() {
            steps += 1;
            if steps > MOST_STEPS && restarts > MOST_RESTARTS {
                return Err(Errno::NAMETOOLONG.into());
            }
            if name == b".." {
                // The parent is not opened: the directory may have moved out
                // since it was found.
                restarts += 1;
                found.pop().ok_or(Fault::Escapes)?;
                while names.last().is_some_and(|name| name == b"..") {
                    names.pop();
                    found.pop().ok_or(Fault::Escapes)?;
                }
                names.extend(found.drain(..).rev());
                if names.is_empty() {
                    names.push(b".".to_vec());
                }
                open = None;
                continue;
            }
            let last = names.is_empty();
            let place = Place {
                dir: open.as_ref().map_or(self.dir.as_fd(), |dir| dir.as_fd()),
                name: &name,
                beneath: true,
                slash: ends && last,
            };
            let stop = if last {
                match ends_in_slash(&place, slash).and_then(|()| act(&place)) {
                    Ok(done) => return Ok(done),
                    Err(stop) => stop,
                }
            } else {
                match enter(&place) {
                    Ok(dir) => {
                        open = Some(dir);
                        found.push(name);
                        continue;
                    }
                    Err(stop) => stop,
                }
            };
            let target = match stop {
                Stop::Link(target) => target,
                Stop::Fault(fault) => return Err(fault),
            };
            links += 1;
            if links > MOST_LINKS {
                return Err(Errno::LOOP.into());
            }
            names.reverse();
            let (rest, target_ends) = split(&target, names)?;
            names = rest;
            names.reverse();
            ends |= last && target_ends;
        }
        // A path has a name, and each time round leaves one or ends.
        Err(Errno::NOENT.into())
    }

    pub(super) fn make_dir(&self, path: &str, mode: Mode) -> Result<(), Fault> {
        self.at(path, OF_A_NEW_DIRECTORY, |place| Ok(place.make_dir(mode)?))
    }

    /// Makes a directory and those above it, but for the ones that are there.
    pub(super) fn make_dirs(&self, path: &str, mode: Mode) -> Result<(), Fault> {
        let opening = |stop| match stop {
            Stop::Fault(Fault::Os(error)) => Fault::Step("openat", error).into(),
            stop => stop,
        };
        let enter = |place: &Place| match place.enter() {
            Err(Stop::Fault(fault)) if fault.is_missing() => {
                match place.make_dir(mode) {
                    // Another may have made it since.
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(error) => return Err(error.into()),
                }
                place.enter().map_err(opening)
            }
            entered => entered.map_err(opening),
        };
        self.search(path, OF_A_NEW_DIRECTORY, enter, |place| {
            let made = place.make_dir(mode);
            let there = match made {
                Err(Errno::EXIST) => place.stat(false).ok().map(|info| file_type(&info)),
                _ => None,
            };
            match there {
                Some(FileType::Directory) => Ok(()),
                // A link will do when it leads to a directory. One that leads
                // to nothing is not to have it made.
                Some(FileType::Symlink) => {
                    match self.at(path, Slash::Directory, |place| place.stat(true)) {
                        Ok(info) if file_type(&info) == FileType::Directory => Ok(()),
                        Ok(_) => Err(Errno::NOTDIR.into()),
                        Err(fault) if fault.is_missing() => Err(Errno::EXIST.into()),
                        Err(fault) => Err(fault.unsaid().into()),
                    }
                }
                _ => Ok(made?),
            }
        })
    }
}

/// Checks what is before the slash that a path ends in, if it does.
fn ends_in_slash(place: &Place, slash: Slash) -> Result<(), Stop> {
    if !place.slash || slash == Slash::Nothing {
        return Ok(());
    }
    match place.stat(false) {
        Err(Stop::Fault(fault)) if slash == Slash::DirectoryToBe && fault.is_missing() => Ok(()),
        Err(stop) => Err(stop),
        Ok(info) => match file_type(&info) {
            FileType::Directory => Ok(()),
            FileType::Symlink => Err(place.link_or(Errno::NOTDIR)),
            _ => Err(Errno::NOTDIR.into()),
        },
    }
}

/// The names of a path with `rest` after them, and whether it ends in a slash.
/// A `.` is left out unless it is the last name of all.
fn split(path: &[u8], rest: Vec<Vec<u8>>) -> Result<(Vec<Vec<u8>>, bool), Fault> {
    match path.first() {
        // A link to nothing. What Go says of it has no code.
        None => return Err(Error::other("empty path").into()),
        Some(b'/') => return Err(Fault::Escapes),
        Some(_) => {}
    }
    let parts = path.split(|&octet| octet == b'/');
    let parts = parts.filter(|part| !part.is_empty());
    let mut names: Vec<Vec<u8>> = parts.map(<[u8]>::to_vec).collect();
    names.extend(rest);
    let last = names.pop();
    names.retain(|name| name != b".");
    names.extend(last);
    Ok((names, path.ends_with(b"/")))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;

    /// A directory of a test's own: `secret` and `out/` in it are outside of
    /// `root/`, which has `in` and `d/deep`.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Tree {
            let name = format!("nomi-beneath-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            for made in ["out", "root/d"] {
                fs::create_dir_all(dir.join(made)).unwrap();
            }
            for file in ["secret", "out/secret", "root/in", "root/d/deep"] {
                fs::write(dir.join(file), file).unwrap();
            }
            Tree(dir)
        }

        fn link(&self, name: &str, target: &str) {
            symlink(target, self.0.join(name)).unwrap();
        }

        fn root(&self, name: &str) -> Root {
            let dir = File::open(self.0.join(name)).unwrap();
            Root::of(dir, "/the/root".to_owned()).unwrap()
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What a file holds, or why it is not read.
    fn read(root: &Root, path: &str) -> String {
        let open = |place: &Place| place.open(OFlags::RDONLY, Mode::empty());
        match root.at(path, Slash::Directory, open) {
            Ok(file) => std::io::read_to_string(file).unwrap(),
            Err(fault) => why(&fault),
        }
    }

    fn why(fault: &Fault) -> String {
        match fault {
            Fault::Escapes => "escapes".to_owned(),
            Fault::Os(error) | Fault::Step(_, error) => {
                format!("{:?}", Errno::from_io_error(error))
            }
        }
    }

    fn code(error: Errno) -> String {
        why(&error.into())
    }

    #[test]
    fn no_path_leads_out() {
        let tree = Tree::new("paths");
        tree.link("root/up", "..");
        tree.link("root/file", "../secret");
        tree.link("root/first", "second");
        tree.link("root/second", "d/third");
        tree.link("root/d/third", "../../secret");
        tree.link("root/whole", tree.0.join("secret").to_str().unwrap());
        // Even one to what is inside.
        tree.link("root/home", tree.0.join("root/in").to_str().unwrap());
        tree.link("root/d/over", "../../root/in");
        let root = tree.root("root");
        let refused = [
            "..",
            "../secret",
            "./../secret",
            "d/../../secret",
            "d/../../root/in",
            "d/./.././../secret",
            "../root/in",
            "/",
            "/secret",
            "up",
            "up/secret",
            "up/out/secret",
            "up/root/in",
            "file",
            "first",
            "second",
            "d/third",
            "d/../first",
            "whole",
            "home",
            "d/over",
        ];
        for path in refused {
            assert_eq!(read(&root, path), "escapes", "{path}");
        }
        assert_eq!(read(&root, "missing/../../secret"), code(Errno::NOENT));
        assert_eq!(read(&root, "in/../../secret"), code(Errno::NOTDIR));
    }

    #[test]
    fn a_link_that_stays_inside_is_followed() {
        let tree = Tree::new("inside");
        tree.link("root/file", "in");
        tree.link("root/dir", "d");
        tree.link("root/d/back", "../in");
        tree.link("root/round", "round");
        tree.link("root/slash", "in/");
        let mut before = "in".to_owned();
        for n in 1..=9 {
            tree.link(&format!("root/{n}"), &before);
            before = n.to_string();
        }
        let root = tree.root("root");
        for path in [
            "in",
            "./in",
            "d/../in",
            "dir/../in",
            "dir/back",
            "file",
            "8",
        ] {
            assert_eq!(read(&root, path), "root/in", "{path}");
        }
        assert_eq!(read(&root, "dir//deep"), "root/d/deep");
        for path in ["round", "9"] {
            assert_eq!(read(&root, path), code(Errno::LOOP), "{path}");
        }
        for path in ["in/", "file/", "slash", "in/x"] {
            assert_eq!(read(&root, path), code(Errno::NOTDIR), "{path}");
        }
        let long = "d/../".repeat(200) + "in";
        assert_eq!(read(&root, &long), code(Errno::NAMETOOLONG));
    }

    #[test]
    fn a_link_that_takes_a_name_is_met_as_a_link() {
        let tree = Tree::new("swap");
        let root = tree.root("root");
        assert_eq!(read(&root, "d/deep"), "root/d/deep");
        fs::rename(tree.0.join("root/d"), tree.0.join("root/was")).unwrap();
        tree.link("root/d", "../out");
        assert_eq!(read(&root, "d/secret"), "escapes");
        fs::remove_file(tree.0.join("root/in")).unwrap();
        tree.link("root/in", "../secret");
        assert_eq!(read(&root, "in"), "escapes");
    }

    /// Another thread has `d` be a directory and a link to one outside by
    /// turns, while this one reads through it.
    #[test]
    fn a_link_that_takes_a_name_during_a_search_leads_nowhere() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let tree = Tree::new("race");
        fs::write(tree.0.join("out/deep"), "outside").unwrap();
        tree.link("root/link", "../out");
        let root = tree.root("root");
        let done = AtomicBool::new(false);
        let [d, was, link] = ["root/d", "root/was", "root/link"].map(|name| tree.0.join(name));
        let (mut seen, mut refused) = (0, 0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    fs::rename(&d, &was).unwrap();
                    fs::rename(&link, &d).unwrap();
                    fs::rename(&d, &link).unwrap();
                    fs::rename(&was, &d).unwrap();
                }
            });
            let mut wrong = None;
            for _ in 0..20_000 {
                match &*read(&root, "d/deep") {
                    "root/d/deep" => seen += 1,
                    "escapes" => refused += 1,
                    // The name is there and is not, by turns.
                    other if other == code(Errno::NOENT) || other == code(Errno::NOTDIR) => {}
                    other => wrong = Some(other.to_owned()),
                }
            }
            done.store(true, Ordering::Relaxed);
            assert_eq!(wrong, None);
        });
        println!("{seen} read, {refused} refused");
    }

    #[test]
    fn a_root_is_the_directory_that_was_opened() {
        let tree = Tree::new("root");
        tree.link("here", "root");
        let root = tree.root("here");
        assert_eq!(read(&root, "in"), "root/in");
        assert_eq!(read(&root, "../secret"), "escapes");
        // Neither the link nor the directory's name matters any more.
        fs::remove_file(tree.0.join("here")).unwrap();
        tree.link("here", "out");
        fs::rename(tree.0.join("root"), tree.0.join("out/moved")).unwrap();
        assert_eq!(read(&root, "in"), "root/in");
        assert_eq!(read(&root, "secret"), code(Errno::NOENT));
        assert_eq!(read(&root, "../secret"), "escapes");
        let file = File::open(tree.0.join("secret")).unwrap();
        assert!(Root::of(file, String::new()).is_err());
    }
}
