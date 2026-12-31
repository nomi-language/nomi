//! What `install.sh` does with a `nomi` on PATH that is not the one it
//! installed. Each here is a script that prints what a build of its kind prints
//! of its version.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::host::Host;
use crate::read;
use crate::run::{each_shell, names, platform, says, Machine};

const CLONE: &str = "nomi e8635380091f (darwin/arm64)";
const GO_INSTALL: &str = "nomi v0.0.1 (darwin/arm64)";
const RELEASE: &str = "nomi v0.0.1 (e8635380091f, darwin/arm64)";

const VERSION: (&str, &str) = ("NOMI_VERSION", "v0.2.0");
const REPLACE: (&str, &str) = ("NOMI_REPLACE", "1");

/// A host of `v0.2.0`, whose `nomi` answers as a release's does, adds what else
/// it is asked to the file `log` of the home, and then ends with `status`.
fn host(status: i32, sum: Option<&str>) -> Host {
    let host = Host::new();
    let nomi = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'nomi v0.2.0 (e8635380091f, linux/amd64)'; exit 0; fi\n\
         printf '%s\\n' \"$*\" >> \"$HOME/log\"\nexit {status}\n"
    );
    host.publish_as("v0.2.0", platform(), &[("nomi", &nomi)], sum);
    host
}

/// Homebrew's: a file of its Cellar, and the link to it that is on PATH.
fn homebrew(machine: &Machine) -> PathBuf {
    let kept = machine.has("brew/Cellar/nomi/0.0.1/bin", &says(RELEASE));
    machine.links("brew/bin", &kept)
}

fn dirs(files: &[&PathBuf]) -> Vec<PathBuf> {
    let dir = |x: &&PathBuf| x.parent().unwrap().to_path_buf();
    files.iter().map(dir).collect()
}

fn of(dirs: &[PathBuf]) -> Vec<&Path> {
    dirs.iter().map(PathBuf::as_path).collect()
}

/// It says which file that is, what it is and what removes it, and leaves it.
#[test]
fn another_nomi_that_is_first_is_named() {
    type Has = fn(&Machine) -> PathBuf;
    let source = "\nTo remove it and move your editors to this release, run: \
                  curl -fsSL https://nomi-lang.org/install.sh | NOMI_REPLACE=1 sh\n";
    let own = "\nRemove it yourself, or put <dir> ahead of it on your PATH.\n";
    let cases: [(Has, String); 5] = [
        (
            |x| x.has("clone", &says(CLONE)),
            format!("a build from source ({CLONE}).{source}"),
        ),
        (
            |x| x.has("gobin", &says(GO_INSTALL)),
            format!("a build from source ({GO_INSTALL}).{source}"),
        ),
        (
            homebrew,
            "installed by Homebrew.\nTo remove it, run: brew uninstall nomi\n".to_string(),
        ),
        (
            |x| x.has("release", &says(RELEASE)),
            format!("a release installed another way ({RELEASE}).{own}"),
        ),
        (
            |x| x.has("broken", "#!/bin/sh\nexit 1\n"),
            format!("which this script cannot identify.{own}"),
        ),
    ];
    let host = host(0, None);
    for (has, said) in cases {
        let machine = Machine::new("/bin/sh");
        let first = has(&machine);
        let before = read(&first);
        let path = [first.parent().unwrap(), &machine.bin()];
        let ran = machine.install(&host, &path, &[VERSION]).ends(0);
        let said = said.replace("<dir>", machine.bin().to_str().unwrap());
        let first_is = first.display();
        let want = format!("\nYour PATH finds another nomi first: {first_is}, {said}");
        assert!(
            ran.out.ends_with(&want),
            "{}\nis not after\n{want}",
            ran.out
        );
        assert_eq!(read(&first), before);
        assert!(!machine.home.join("log").exists());
    }
}

#[test]
fn nothing_is_said_when_the_new_nomi_is_first() {
    type Path = fn(&Machine) -> Vec<PathBuf>;
    let clone = |x: &Machine| dirs(&[&x.has("clone", &says(CLONE))]);
    let cases: [(&str, Path); 4] = [
        ("no other", |x| vec![x.bin()]),
        ("another after it", |x| {
            [vec![x.bin()], dirs(&[&x.has("clone", &says(CLONE))])].concat()
        }),
        ("its directory is not on PATH yet", clone),
        ("a link to it", |x| {
            [
                dirs(&[&x.links("links", &x.bin().join("nomi"))]),
                vec![x.bin()],
            ]
            .concat()
        }),
    ];
    let host = host(0, None);
    for (name, path) in cases {
        println!("{name}");
        let machine = Machine::new("/bin/sh");
        let path = path(&machine);
        let ran = machine.install(&host, &of(&path), &[VERSION]).ends(0);
        ran.prints_no("another nomi");
        ran.prints("nomi editor install <editor>");
    }
}

/// `NOMI_REPLACE=1` removes each that is built from source, names each other,
/// and has the new `nomi` write what the editors have.
#[test]
fn a_nomi_built_from_source_is_replaced() {
    each_shell(|machine| {
        let host = host(0, None);
        let ours = machine.bin().join("nomi");
        let clone = machine.has("clone", &says(CLONE));
        let beside = clone.with_file_name("nomi-engine");
        machine.write(&beside, "an engine\n");
        let gobin = machine.has("gobin", &says(GO_INSTALL));
        let built = machine.has("checkout", &says(CLONE));
        let linked = machine.links("linked", &built);
        let to_ours = machine.links("links", &ours);
        let brew = homebrew(machine);
        let release = machine.has("release", &says(RELEASE));
        let broken = machine.has("broken", &says("not a nomi"));
        let folder = machine.home.join("folder/nomi");
        machine.write(&folder.join("kept"), "kept\n");
        // Homebrew's directory is on PATH twice, and is named once.
        let path = dirs(&[
            &clone, &gobin, &linked, &to_ours, &brew, &release, &broken, &folder, &brew, &ours,
        ]);
        let ran = machine.install_piped(&host, &of(&path), &[VERSION, REPLACE]);
        let ran = ran.ends(0);
        for gone in [&clone, &gobin, &linked] {
            assert!(fs::symlink_metadata(gone).is_err(), "{}", gone.display());
        }
        let kept = folder.join("kept");
        for kept in [
            &beside, &built, &to_ours, &brew, &release, &broken, &kept, &ours,
        ] {
            assert!(kept.exists(), "{}", kept.display());
        }
        let [clone, gobin, linked, brew, release, broken] =
            [clone, gobin, linked, brew, release, broken].map(|x| x.display().to_string());
        let yours = "Remove it yourself if it is not wanted.";
        let want = format!(
            "Removed {clone}, a build from source ({CLONE})\n\
             Removed {gobin}, a build from source ({GO_INSTALL})\n\
             Removed {linked}, a build from source ({CLONE})\n\
             Left {brew}, installed by Homebrew. To remove it, run: brew uninstall nomi\n\
             Left {release}, a release installed another way ({RELEASE}). {yours}\n\
             Left {broken}, which this script cannot identify. {yours}\n\
             \n\nA clone of the repository that an old nomi was built in can be deleted by hand."
        );
        ran.prints(&want);
        ran.prints_no("nomi editor install <editor>");
        let log = read(machine.home.join("log"));
        assert_eq!(log, "editor install --installed --force\n");
    });
}

/// Each step that fails has a line, and the others are done.
#[test]
fn what_cannot_be_replaced_is_said() {
    let (host, machine) = (host(3, None), Machine::new("/bin/sh"));
    let locked = machine.has("locked", &says(CLONE));
    let clone = machine.has("clone", &says(CLONE));
    let may = |mode| {
        let dir = locked.parent().unwrap();
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    };
    may(0o555);
    let is_root = fs::write(locked.with_file_name("any"), "").is_ok();
    let path = dirs(&[&locked, &clone]);
    let ran = machine.install(&host, &of(&path), &[VERSION, REPLACE]);
    may(0o755);
    if is_root {
        println!("root writes into any directory, so this checks nothing");
        return;
    }
    let ran = ran.ends(1);
    let ours = machine.bin().join("nomi").display().to_string();
    let was = format!("a build from source ({CLONE})\n");
    ran.refuses(&format!(
        "install.sh: could not remove {}, {was}",
        locked.display()
    ));
    ran.refuses(&format!(
        "install.sh: {ours} editor install --installed --force failed. \
         Set up each editor with: {ours} editor install <editor>\n"
    ));
    ran.prints(&format!("Removed {}, {was}", clone.display()));
    assert!(locked.exists() && !clone.exists());
}

#[test]
fn nothing_is_replaced_by_an_archive_that_is_refused() {
    let host = host(0, Some(&"cd".repeat(32)));
    let machine = Machine::new("/bin/sh");
    let clone = machine.has("clone", &says(CLONE));
    let path = dirs(&[&clone]);
    let ran = machine.install(&host, &of(&path), &[VERSION, REPLACE]);
    let ran = ran.ends(1);
    ran.refuses("nothing was installed");
    ran.prints_no("Removed");
    assert!(clone.exists() && !machine.home.join("log").exists());
    assert!(names(&machine.bin()).is_empty());
}
