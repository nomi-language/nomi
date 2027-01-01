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
//! written once for both. What it does there is the system's (`disk::system`).

use std::io::{Error, ErrorKind};

use super::disk::system::{self, Entered, Errno, Place};
use super::Kind;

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
    /// What Go says when the directory to be confined to is none, which has no
    /// code.
    pub(super) fn no_directory() -> Fault {
        Fault::Step("open", Error::other("not a directory"))
    }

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
}

pub(super) struct Root {
    pub(super) dir: Entered,
    /// Its absolute path, as the program sees it.
    pub(super) path: String,
}

impl Root {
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
        enter: impl Fn(&Place) -> Result<Entered, Stop>,
        mut act: impl FnMut(&Place) -> Result<T, Stop>,
    ) -> Result<T, Fault> {
        // The names that are left to find, the next one last. Those found are
        // directories and no links, and the last of them is open.
        let (mut names, mut ends) = split(path.as_bytes(), Vec::new())?;
        names.reverse();
        let mut found: Vec<Vec<u8>> = Vec::new();
        let mut open: Option<Entered> = None;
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
            let dir = open.as_ref().unwrap_or(&self.dir);
            let place = Place::beneath(dir, &name, ends && last);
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

    pub(super) fn make_dir(&self, path: &str) -> Result<(), Fault> {
        self.at(path, Slash::DirectoryToBe, |place| Ok(place.make_dir()?))
    }

    /// Makes a directory and those above it, but for the ones that are there.
    pub(super) fn make_dirs(&self, path: &str) -> Result<(), Fault> {
        let opening = |stop| match stop {
            Stop::Fault(Fault::Os(error)) => Fault::Step("openat", error).into(),
            stop => stop,
        };
        let enter = |place: &Place| match place.enter() {
            Err(Stop::Fault(fault)) if fault.is_missing() => {
                match place.make_dir() {
                    // Another may have made it since.
                    Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                        return Err(error.into());
                    }
                    _ => {}
                }
                place.enter().map_err(opening)
            }
            entered => entered.map_err(opening),
        };
        self.search(path, Slash::DirectoryToBe, enter, |place| {
            let made = place.make_dir();
            let there = match &made {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    place.stat(false).ok().map(|info| system::kind(&info))
                }
                _ => None,
            };
            match there {
                Some(Kind::Directory) => Ok(()),
                // A link will do when it leads to a directory. One that leads
                // to nothing is not to have it made.
                Some(Kind::Symlink) => {
                    match self.at(path, Slash::Directory, |place| place.stat(true)) {
                        Ok(info) if system::kind(&info) == Kind::Directory => Ok(()),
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
pub(super) fn ends_in_slash(place: &Place, slash: Slash) -> Result<(), Stop> {
    if !place.slash {
        return Ok(());
    }
    match place.stat(false) {
        Err(Stop::Fault(fault)) if slash == Slash::DirectoryToBe && fault.is_missing() => Ok(()),
        Err(stop) => Err(stop),
        Ok(info) => match system::kind(&info) {
            Kind::Directory => Ok(()),
            Kind::Symlink => Err(place.link_or(Errno::NOTDIR)),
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
    let mut names = system::names(parts.map(<[u8]>::to_vec).collect())?;
    names.extend(rest);
    let last = names.pop();
    names.retain(|name| name != b".");
    names.extend(last);
    Ok((names, path.ends_with(b"/")))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::super::disk::{Disk, How};
    use super::super::Backend;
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
            let disk = Disk::whole(self.0.to_str());
            disk.symlink(name, target).unwrap();
        }

        fn anchored(&self, name: &str) -> Result<Root, Stop> {
            let dir = Place::whole(self.0.join(name).to_str().unwrap()).anchor()?;
            let path = "/the/root".to_owned();
            Ok(Root { dir, path })
        }

        fn root(&self, name: &str) -> Root {
            self.anchored(name).ok().unwrap()
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What a file holds, or why it is not read.
    fn read(root: &Root, path: &str) -> String {
        match root.at(path, Slash::Directory, |place| place.open(How::Read)) {
            Ok(file) => std::io::read_to_string(file).unwrap(),
            Err(fault) => why(&fault),
        }
    }

    fn why(fault: &Fault) -> String {
        match fault {
            Fault::Escapes => "escapes".to_owned(),
            Fault::Os(error) | Fault::Step(_, error) => format!("{:?}", error.kind()),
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
        // Windows takes the `..` off before it looks for the name.
        let [missing, file] = match cfg!(windows) {
            true => ["escapes", "escapes"].map(str::to_owned),
            false => [code(Errno::NOENT), code(Errno::NOTDIR)],
        };
        assert_eq!(read(&root, "missing/../../secret"), missing);
        assert_eq!(read(&root, "in/../../secret"), file);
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
        // On Windows nothing is left of it but the last name.
        let long = "d/../".repeat(200) + "in";
        let want = match cfg!(windows) {
            true => "root/in".to_owned(),
            false => code(Errno::NAMETOOLONG),
        };
        assert_eq!(read(&root, &long), want);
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
        // Windows moves no directory that a search is in, so this waits for the
        // search to leave it.
        let moved = |from: &PathBuf, to: &PathBuf| {
            while let Err(error) = fs::rename(from, to) {
                if !cfg!(windows) {
                    panic!("{error}");
                }
            }
        };
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    moved(&d, &was);
                    moved(&link, &d);
                    moved(&d, &link);
                    moved(&was, &d);
                }
            });
            let mut wrong = None;
            for _ in 0..20_000 {
                match &*read(&root, "d/deep") {
                    "root/d/deep" => seen += 1,
                    "escapes" => refused += 1,
                    // The name is there and is not, by turns.
                    other if other == code(Errno::NOENT) || other == code(Errno::NOTDIR) => {}
                    // Windows opens nothing that is being moved.
                    "Uncategorized" | "PermissionDenied" if cfg!(windows) => {}
                    other => wrong = Some(other.to_owned()),
                }
            }
            done.store(true, Ordering::Relaxed);
            assert_eq!(wrong, None);
        });
        println!("{seen} read, {refused} refused");
    }

    /// On Windows it can be neither moved nor removed (`disk/windows.rs`).
    #[cfg(not(windows))]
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
        assert!(tree.anchored("secret").is_err());
    }
}
