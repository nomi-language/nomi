use std::cell::RefCell;
use std::io::ErrorKind;
use std::process::{Child, Stdio};
use std::time::Duration;

use nomi_cache::disk::Temporary;

use super::*;

#[path = "../../../nomi-compile/tests/release/mod.rs"]
mod release;

use release::Host;

const OLD: &str = "v0.0.1 (aaaaaaaaaaaa)";

/// A system of each way to name an executable and to replace one.
const TARGETS: [&str; 2] = ["linux/amd64", "windows/amd64"];

/// A `nomi` v0.0.1 in a directory of its own, with its engine beside it, and
/// what an upgrade of it does.
struct Case {
    dir: Temporary,
    target: String,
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
        Case::on(&host(), kind)
    }

    fn on(target: &str, kind: Kind) -> Case {
        let dir = Temporary::new(&std::env::temp_dir(), "upgrade").unwrap();
        for (name, text) in [("nomi", "old nomi"), ("nomi-engine", "old engine")] {
            let name = format!("{name}{}", suffix(target));
            fs::write(dir.path().join(name), text).unwrap();
        }
        Case {
            dir,
            target: target.to_string(),
            host: Host::new("v0.0.2"),
            kind,
            editors: vec![("nvim", OLD.to_string())],
            lists_vscode: false,
            broken: None,
            wrote: RefCell::default(),
        }
    }

    /// What an executable is called on the system.
    fn named(&self, name: &str) -> String {
        format!("{name}{}", suffix(&self.target))
    }

    fn nomi(&self) -> PathBuf {
        self.dir.path().join(self.named("nomi"))
    }

    fn publish(&self, version: &str, right: bool) {
        let [nomi, engine] = ["nomi", "nomi-engine"].map(|x| self.named(x));
        let files = [
            (&*nomi, format!("nomi {version}")),
            (&*engine, format!("engine {version}")),
            ("nomi-engine.wasm", "\0asm".to_string()),
        ];
        let files = files.each_ref().map(|x| (x.0, x.1.as_bytes()));
        let end = self.target.replace('/', "_");
        self.host.publish(version, &end, &files, right);
    }

    /// What `nomi upgrade` with the words `args` prints, and how it ends.
    fn upgrade(&self, args: &str) -> (String, Ended) {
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
            exe: self.nomi(),
            target: self.target.clone(),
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
        (said.replace(&self.shown(), "<dir>"), ended)
    }

    fn shown(&self) -> String {
        slashed(self.dir.path())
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

    /// Holds that the files are these, each with its text.
    fn holds(&self, files: &[(&str, &str)]) {
        let files = files
            .iter()
            .map(|(name, text)| match name.ends_with(".wasm") {
                true => (name.to_string(), text.to_string()),
                false => (self.named(name), text.to_string()),
            });
        let mut files: Vec<_> = files.collect();
        files.sort();
        assert_eq!(self.files(), files);
    }

    fn is_as_it_was(&self) {
        self.holds(&[("nomi", "old nomi"), ("nomi-engine", "old engine")]);
    }
}

/// The new files are the archive's, nothing else is left beside them, and the
/// new `nomi` writes the editors' support.
#[test]
fn an_older_release_is_replaced_with_its_engines() {
    for target in TARGETS {
        let mut case = Case::on(target, Kind::Release);
        case.editors
            .push(("zed", "other: a dev extension".to_string()));
        case.lists_vscode = true;
        case.publish("v0.0.2", true);
        let (said, ended) = case.upgrade("");
        assert_eq!(ended, Ok(0));
        let nomi = case.named("nomi");
        let want = format!(
            "Upgraded nomi from v0.0.1 to v0.0.2 at <dir>/{nomi}\n\
             zed: left alone (a dev extension)\n\
             Rewrote nvim's Nomi support\n\
             Rewrote vscode's Nomi support\n\
             Restart your editor to load the new files.\n"
        );
        assert_eq!(said, want);
        case.holds(&[
            ("nomi", "nomi v0.0.2"),
            ("nomi-engine", "engine v0.0.2"),
            ("nomi-engine.wasm", "\0asm"),
        ]);
        let wrote = ["nvim by nomi v0.0.2", "vscode by nomi v0.0.2"];
        assert_eq!(*case.wrote.borrow(), wrote);
        #[cfg(unix)]
        for (name, mode) in [
            (nomi, 0o755),
            (case.named("nomi-engine"), 0o755),
            ("nomi-engine.wasm".to_string(), 0o644),
        ] {
            use std::os::unix::fs::PermissionsExt;
            let of = fs::metadata(case.dir.path().join(&name)).unwrap();
            assert_eq!(of.permissions().mode() & 0o777, mode, "{name}");
        }
    }
}

#[test]
#[ignore = "the test below starts it as a nomi"]
fn a_nomi_that_reads_a_line() {
    std::io::stdin().read_line(&mut String::new()).unwrap();
}

/// Starts a command whose file this process has just written. Linux runs no file
/// that is open to be written, and a process that another test starts at the same
/// time has this one's open files until it runs its own program.
fn started(command: &mut Command) -> Child {
    for _ in 0..1000 {
        match command.spawn() {
            Err(why) if why.kind() == ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(5));
            }
            started => return started.unwrap(),
        }
    }
    panic!("the file of {command:?} stays busy");
}

/// An executable that runs is replaced, as this command's own is. What Windows
/// keeps of it goes with the next upgrade.
#[test]
fn a_nomi_that_runs_is_replaced() {
    let case = Case::new(Kind::Release);
    fs::copy(std::env::current_exe().unwrap(), case.nomi()).unwrap();
    let mut command = Command::new(case.nomi());
    command.args(["--ignored", "a_nomi_that_reads_a_line"]);
    command.stdin(Stdio::piped()).stdout(Stdio::null());
    let mut runs = started(&mut command);
    case.publish("v0.0.2", true);
    let (said, ended) = case.upgrade("");
    let new = fs::read_to_string(case.nomi());
    let old = case.dir.path().join("nomi.exe.old");
    let is_kept = old.exists();
    assert!(runs.try_wait().unwrap().is_none(), "it ended by itself");
    drop(runs.stdin.take());
    assert!(runs.wait().unwrap().success());
    assert_eq!(ended, Ok(0), "{said}");
    assert_eq!(new.unwrap(), "nomi v0.0.2");
    assert_eq!(is_kept, cfg!(windows));
    case.publish("v0.0.3", true);
    assert_eq!(case.upgrade("v0.0.3").1, Ok(0));
    case.holds(&[
        ("nomi", "nomi v0.0.3"),
        ("nomi-engine", "engine v0.0.3"),
        ("nomi-engine.wasm", "\0asm"),
    ]);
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
    for (target, other, lacks) in [
        ("linux/amd64", "nomi.exe", "linux/amd64 holds no nomi"),
        ("windows/amd64", "nomi", "windows/amd64 holds no nomi.exe"),
    ] {
        let case = Case::on(target, Kind::Release);
        let end = target.replace('/', "_");
        let files = [(other, &b"new"[..])];
        case.host.publish("v0.0.2", &end, &files, true);
        let why = case.upgrade("").1.unwrap_err();
        assert!(why.ends_with(lacks), "{why}");
        case.is_as_it_was();
    }
}

/// The latest release downloads nothing, and has its editors' support written
/// by itself when that is from another build.
#[test]
fn the_latest_release_only_writes_the_editors_support() {
    let mut case = Case::new(Kind::Release);
    case.host = Host::new("v0.0.1");
    let (said, ended) = case.upgrade("");
    assert_eq!(ended, Ok(0));
    let nomi = case.named("nomi");
    let want = format!(
        "nomi at <dir>/{nomi} is already the latest release, v0.0.1\n\
         Rewrote nvim's Nomi support\n\
         Restart your editor to load the new files.\n"
    );
    assert_eq!(said, want);
    assert_eq!(*case.wrote.borrow(), ["nvim by old nomi"]);
    assert_eq!(case.host.asked(), ["latest", "tag/v0.0.1"]);
    case.is_as_it_was();
    case.editors = vec![("nvim", "v0.0.1 (bbbbbbbbbbbb)".to_string())];
    let (said, ended) = case.upgrade("v0.0.1");
    assert_eq!(ended, Ok(0));
    assert_eq!(said, format!("nomi at <dir>/{nomi} is already v0.0.1\n"));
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
    let want = format!(
        "This nomi is v0.0.1 (bbbbbbbbbbbb), at <dir>/{}\n\
         The latest release is v0.0.2\n\
         nomi upgrade would install v0.0.2\n\
         It would rewrite the Nomi support of nvim (from v0.0.1 (aaaaaaaaaaaa)) and vscode\n\
         It would leave zed alone (a dev extension)\n",
        case.named("nomi")
    );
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
    let nomi = case.named("nomi");
    let want = format!("Upgraded nomi from v0.0.1 to v0.0.2 at <dir>/{nomi}\n");
    assert_eq!(said, want);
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
    for (target, starts) in [
        ("linux/amd64", "moving the new nomi to <dir>/taken: "),
        ("windows/amd64", "moving <dir>/taken to <dir>/taken.old: "),
    ] {
        let case = Case::on(target, Kind::Release);
        // A directory with something in it is no place for a file, nor one that
        // a file of another name can have.
        let taken = ["taken", "taken.old"].map(|x| case.dir.path().join(x));
        for dir in &taken {
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("x"), "").unwrap();
        }
        let [nomi, engine] = ["nomi", "nomi-engine"].map(|x| case.named(x));
        let files = [&*nomi, &*engine, "nomi-new", "taken"];
        let files = files.map(|x| (x.to_string(), b"new".to_vec()));
        let why = replace_all(&case.nomi(), target, files.to_vec()).unwrap_err();
        let why = why.replace(&case.shown(), "<dir>");
        assert!(why.starts_with(starts), "{why}");
        taken.iter().for_each(|x| fs::remove_dir_all(x).unwrap());
        case.is_as_it_was();
    }
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_written_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let case = Case::new(Kind::Release);
    let set = |mode| fs::set_permissions(case.dir.path(), fs::Permissions::from_mode(mode));
    set(0o555).unwrap();
    let files = vec![("nomi".to_string(), b"new".to_vec())];
    let done = replace_all(&case.nomi(), &case.target, files);
    set(0o755).unwrap();
    let start = format!(
        "{}, the directory nomi is in, is not writable: ",
        case.shown()
    );
    let why = done.unwrap_err();
    assert!(why.starts_with(&start), "{why}");
    case.is_as_it_was();
}
