use std::cell::RefCell;

use nomi_cache::disk::Temporary;

use super::*;

#[path = "../../../nomi-compile/tests/release/mod.rs"]
mod release;

use release::Host;

const OLD: &str = "v0.0.1 (aaaaaaaaaaaa)";

/// A `nomi` v0.0.1 in a directory of its own, with its engine beside it, and
/// what an upgrade of it does.
struct Case {
    dir: Temporary,
    host: Host,
    kind: Kind,
    editors: Vec<(&'static str, String)>,
    lists_vscode: bool,
    /// What a run of the new `nomi` says when it fails.
    broken: Option<&'static str>,
    /// The editors that were written, each with the file that wrote it.
    wrote: RefCell<Vec<String>>,
}

impl Case {
    fn new(kind: Kind) -> Case {
        let dir = Temporary::new(&std::env::temp_dir(), "upgrade").unwrap();
        for (name, text) in [("nomi", "old nomi"), ("nomi-engine", "old engine")] {
            fs::write(dir.path().join(name), text).unwrap();
        }
        Case {
            dir,
            host: Host::new("v0.0.2"),
            kind,
            editors: vec![("nvim", OLD.to_string())],
            lists_vscode: false,
            broken: None,
            wrote: RefCell::default(),
        }
    }

    fn publish(&self, version: &str, right: bool) {
        let end = format!("{}_{}", nomi_host::os(), nomi_host::arch());
        let nomi = format!("nomi {version}");
        let engine = format!("engine {version}");
        let files = [
            ("nomi", nomi.as_bytes()),
            ("nomi-engine", engine.as_bytes()),
            ("nomi-engine.wasm", &b"\0asm"[..]),
        ];
        self.host.publish(version, &end, &files, right);
    }

    /// What `nomi upgrade` with the words `args` prints, and how it ends.
    fn upgrade(&self, args: &str) -> (String, Ended) {
        let exe = self.dir.path().join("nomi");
        let write = |nomi: &Path, editor: &str| {
            let by = fs::read_to_string(nomi).unwrap();
            self.wrote.borrow_mut().push(format!("{editor} by {by}"));
            self.broken.map_or(Ok(()), |why| Err(why.to_string()))
        };
        let holds = |x: &String| match x.strip_prefix("other: ") {
            Some(what) => Holds::Other(what.to_string()),
            None => Holds::Version(x.clone()),
        };
        let installed = Installed {
            exe,
            kind: self.kind,
            release: Some("v0.0.1".to_string()),
            name: "v0.0.1 (bbbbbbbbbbbb)".to_string(),
            releases: Releases::at(&self.host.url),
            write: &write,
            editors: self.editors.iter().map(|x| (x.0, holds(&x.1))).collect(),
            has_vscode: if self.lists_vscode { || true } else { || false },
        };
        let mut said = String::new();
        let args: Vec<String> = args.split_whitespace().map(String::from).collect();
        let ended = Asked::of(&args).and_then(|asked| {
            installed.upgrade(asked, &mut |_, line| said += &format!("{line}\n"))
        });
        let said = said.replace(&self.shown(), "<dir>");
        (said.replace("<dir>\\", "<dir>/"), ended)
    }

    fn shown(&self) -> String {
        self.dir.path().display().to_string()
    }

    /// Each file beside `nomi`, with its text.
    fn files(&self) -> Vec<(String, String)> {
        let entries = fs::read_dir(self.dir.path()).unwrap().flatten();
        let read = |x: fs::DirEntry| {
            let text = String::from_utf8(fs::read(x.path()).unwrap()).unwrap();
            (x.file_name().into_string().unwrap(), text)
        };
        let mut out: Vec<_> = entries.map(read).collect();
        out.sort();
        out
    }

    fn is_as_it_was(&self) {
        let old = [("nomi", "old nomi"), ("nomi-engine", "old engine")];
        assert_eq!(self.files(), old.map(|x| (x.0.into(), x.1.into())));
    }
}

/// The new files are the archive's, nothing else is left beside them, and the
/// new `nomi` writes the editors' support.
#[test]
fn an_older_release_is_replaced_with_its_engines() {
    let mut case = Case::new(Kind::Release);
    case.editors
        .push(("zed", "other: a dev extension".to_string()));
    case.lists_vscode = true;
    case.publish("v0.0.2", true);
    let (said, ended) = case.upgrade("");
    assert_eq!(ended, Ok(0));
    let want = "Upgraded nomi from v0.0.1 to v0.0.2 at <dir>/nomi\n\
                zed: left alone (a dev extension)\n\
                Rewrote nvim's Nomi support\n\
                Rewrote vscode's Nomi support\n\
                Restart your editor to load the new files.\n";
    assert_eq!(said, want);
    let files = [
        ("nomi", "nomi v0.0.2"),
        ("nomi-engine", "engine v0.0.2"),
        ("nomi-engine.wasm", "\0asm"),
    ];
    assert_eq!(case.files(), files.map(|x| (x.0.into(), x.1.into())));
    let wrote = ["nvim by nomi v0.0.2", "vscode by nomi v0.0.2"];
    assert_eq!(*case.wrote.borrow(), wrote);
    #[cfg(unix)]
    for (name, mode) in [
        ("nomi", 0o755),
        ("nomi-engine", 0o755),
        ("nomi-engine.wasm", 0o644),
    ] {
        use std::os::unix::fs::PermissionsExt;
        let of = fs::metadata(case.dir.path().join(name)).unwrap();
        assert_eq!(of.permissions().mode() & 0o777, mode, "{name}");
    }
}

#[test]
fn a_release_is_named_with_or_without_its_v() {
    let case = Case::new(Kind::Release);
    case.publish("v0.0.0", true);
    let (said, ended) = case.upgrade("0.0.0");
    assert_eq!(ended, Ok(0));
    assert!(
        said.starts_with("Upgraded nomi from v0.0.1 to v0.0.0 at "),
        "{said}"
    );
    assert!(!case.host.asked().contains(&"latest".to_string()));
    for (bad, named) in [
        ("main", "vmain"),
        ("v1", "v1"),
        ("v0.0.1-3-gabcdef1", "v0.0.1-3-gabcdef1"),
    ] {
        let want = format!("nomi upgrade: {named} is not a release version such as v0.0.1");
        assert_eq!(case.upgrade(bad).1, Err(want));
    }
}

#[test]
fn an_archive_that_is_not_the_releases_changes_nothing() {
    let case = Case::new(Kind::Release);
    case.publish("v0.0.2", false);
    let why = case.upgrade("").1.unwrap_err();
    assert!(
        why.contains("does not match the release's checksum file"),
        "{why}"
    );
    assert!(why.ends_with("Nothing was installed"), "{why}");
    case.is_as_it_was();
    let why = case.upgrade("v0.0.3").1.unwrap_err();
    let sums = format!(
        "{}/download/v0.0.3/nomi_v0.0.3_checksums.txt",
        case.host.url
    );
    assert_eq!(why, format!("nomi upgrade: {sums}: HTTP 404 Not Found"));
    case.is_as_it_was();
    assert!(case.wrote.borrow().is_empty());
}

#[test]
fn an_archive_with_no_nomi_changes_nothing() {
    let case = Case::new(Kind::Release);
    let end = format!("{}_{}", nomi_host::os(), nomi_host::arch());
    let files = [("nomi-engine", &b"new"[..])];
    case.host.publish("v0.0.2", &end, &files, true);
    let why = case.upgrade("").1.unwrap_err();
    assert!(why.ends_with(" holds no nomi"), "{why}");
    case.is_as_it_was();
}

/// The latest release downloads nothing, and has its editors' support written
/// by itself when that is from another build.
#[test]
fn the_latest_release_only_writes_the_editors_support() {
    let mut case = Case::new(Kind::Release);
    case.host = Host::new("v0.0.1");
    let (said, ended) = case.upgrade("");
    assert_eq!(ended, Ok(0));
    let want = "nomi at <dir>/nomi is already the latest release, v0.0.1\n\
                Rewrote nvim's Nomi support\n\
                Restart your editor to load the new files.\n";
    assert_eq!(said, want);
    assert_eq!(*case.wrote.borrow(), ["nvim by old nomi"]);
    assert_eq!(case.host.asked(), ["latest", "tag/v0.0.1"]);
    case.is_as_it_was();
    case.editors = vec![("nvim", "v0.0.1 (bbbbbbbbbbbb)".to_string())];
    let (said, ended) = case.upgrade("v0.0.1");
    assert_eq!(ended, Ok(0));
    assert_eq!(said, "nomi at <dir>/nomi is already v0.0.1\n");
}

#[test]
fn a_check_changes_nothing() {
    let mut case = Case::new(Kind::Release);
    case.publish("v0.0.2", true);
    case.editors
        .push(("zed", "other: a dev extension".to_string()));
    case.lists_vscode = true;
    let (said, ended) = case.upgrade("--check");
    assert_eq!(ended, Ok(0));
    let want = "This nomi is v0.0.1 (bbbbbbbbbbbb), at <dir>/nomi\n\
                The latest release is v0.0.2\n\
                nomi upgrade would install v0.0.2\n\
                It would rewrite the Nomi support of nvim (from v0.0.1 (aaaaaaaaaaaa)) and vscode\n\
                It would leave zed alone (a dev extension)\n";
    assert_eq!(said, want);
    assert_eq!(case.host.asked(), ["latest", "tag/v0.0.2"]);
    assert!(case.wrote.borrow().is_empty());
    case.is_as_it_was();
}

/// What another tool updates is not replaced, and says what does.
#[test]
fn another_install_is_told_what_updates_it() {
    for kind in [Kind::Homebrew, Kind::Source] {
        let case = Case::new(kind);
        let (said, ended) = case.upgrade("");
        assert_eq!(ended, Ok(1));
        let instead = kind.instead();
        let rewrote = "Rewrote nvim's Nomi support\nRestart your editor to load the new files.\n";
        assert_eq!(said, format!("{instead}\n{rewrote}"));
        assert_eq!(*case.wrote.borrow(), ["nvim by old nomi"]);
        assert!(case.host.asked().is_empty());
        case.is_as_it_was();
        let (said, ended) = case.upgrade("--check");
        assert_eq!(ended, Ok(0));
        assert!(said.contains(instead), "{said}");
    }
}

#[test]
fn an_editor_that_fails_is_named() {
    let mut case = Case::new(Kind::Release);
    case.publish("v0.0.2", true);
    case.broken = Some("no compiler");
    let (said, ended) = case.upgrade("");
    assert_eq!(said, "Upgraded nomi from v0.0.1 to v0.0.2 at <dir>/nomi\n");
    let want = "nomi v0.0.2 is installed; nomi upgrade: nvim: no compiler";
    assert_eq!(ended, Err(want.to_string()));
}

#[test]
fn who_updates_each_install() {
    let cases = [
        (
            "/opt/homebrew/Cellar/nomi/0.0.1/bin/nomi",
            true,
            Kind::Homebrew,
        ),
        (
            "/home/linuxbrew/.linuxbrew/Cellar/nomi/0.0.1/bin/nomi",
            false,
            Kind::Homebrew,
        ),
        ("/home/me/.nomi/bin/nomi", true, Kind::Release),
        ("/home/me/go/bin/nomi", false, Kind::Source),
    ];
    for (exe, is_of_an_archive, kind) in cases {
        assert_eq!(Kind::of(Path::new(exe), is_of_an_archive), kind, "{exe}");
    }
}

/// When one file cannot be put in its place, those before it are put back.
#[test]
fn a_file_that_cannot_be_replaced_leaves_the_others() {
    let case = Case::new(Kind::Release);
    // A directory with something in it is no place for a file.
    let taken = case.dir.path().join("taken");
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("x"), "").unwrap();
    let files =
        ["nomi", "nomi-engine", "nomi-new", "taken"].map(|x| (x.to_string(), b"new".to_vec()));
    let why = replace_all(&case.dir.path().join("nomi"), files.to_vec()).unwrap_err();
    assert!(why.starts_with("moving the new nomi to "), "{why}");
    fs::remove_dir_all(taken).unwrap();
    case.is_as_it_was();
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_written_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let case = Case::new(Kind::Release);
    let set = |mode| fs::set_permissions(case.dir.path(), fs::Permissions::from_mode(mode));
    set(0o555).unwrap();
    let files = vec![("nomi".to_string(), b"new".to_vec())];
    let done = replace_all(&case.dir.path().join("nomi"), files);
    set(0o755).unwrap();
    let start = format!(
        "{}, the directory nomi is in, is not writable: ",
        case.shown()
    );
    let why = done.unwrap_err();
    assert!(why.starts_with(&start), "{why}");
    case.is_as_it_was();
}
