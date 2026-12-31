//! What `install.sh` downloads, checks and writes, and what it refuses.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::host::Host;
use crate::read;
use crate::run::{each_shell, names, platform, says, Machine};

const LATEST: &str = "/releases/latest";

/// What an archive has beside `nomi`, for these tests.
const REST: [&str; 2] = ["nomi-engine", "nomi-engine.wasm"];
const ALL: [&str; 3] = ["nomi", "nomi-engine", "nomi-engine.wasm"];

fn publish(host: &Host, version: &str, line: &str, sum: Option<&str>) -> String {
    let nomi = says(line);
    let rest = REST.map(|x| (x, line));
    let files = [[("nomi", &nomi[..])].as_slice(), &rest].concat();
    host.publish_as(version, platform(), &files, sum)
}

fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().permissions().mode() & 0o777
}

/// Piped into a shell, it takes the latest release, which `latest` leads to,
/// and writes every file of the archive.
#[test]
fn the_latest_release_is_installed() {
    each_shell(|machine| {
        let host = Host::new();
        host.is_latest("v0.0.1");
        publish(&host, "v0.0.1", "nomi v0.0.1 (first)", None);
        let ran = machine.install_piped(&host, &[], &[]).ends(0);
        let bin = machine.bin();
        assert_eq!(names(&bin), ALL);
        assert_eq!(read(bin.join("nomi")), says("nomi v0.0.1 (first)"));
        let modes = ALL.map(|x| mode(&bin.join(x)));
        assert_eq!(modes, [0o755, 0o755, 0o644]);
        let asked = host.asked().into_iter().filter(|x| x == LATEST);
        assert_eq!(asked.count(), 1);
        let at = bin.display();
        ran.prints(&format!("Installed nomi v0.0.1 (first) at {at}/nomi\n"));
        ran.prints(&format!("{at} is not on your PATH"));
        ran.prints("export PATH=\"$HOME/.nomi/bin:$PATH\"");
        ran.prints("nomi editor install <editor>");
    });
}

/// A file is replaced by another of its name, so what runs keeps its own.
#[test]
fn a_release_is_replaced_by_the_one_that_is_named() {
    each_shell(|machine| {
        let host = Host::new();
        publish(&host, "v0.0.1", "nomi v0.0.1 (first)", None);
        machine
            .install(&host, &[], &[("NOMI_VERSION", "0.0.1")])
            .ends(0);
        let bin = machine.bin();
        let mut old = ALL.map(|x| File::open(bin.join(x)).unwrap());
        // What `nomi --version` says after its line is of the editors.
        let lines = "nomi v0.0.2 (second)\nnvim: its Nomi support is from v0.0.1 (first)";
        publish(&host, "v0.0.2", lines, None);
        let ran = machine.install(&host, &[&bin], &[("NOMI_VERSION", "v0.0.2")]);
        let ran = ran.ends(0);
        assert_eq!(names(&bin), ALL);
        for (name, old) in ALL.into_iter().zip(&mut old) {
            let (mut was, is) = (String::new(), read(bin.join(name)));
            old.read_to_string(&mut was).unwrap();
            assert!(was.contains("(first)"), "{name} was written over: {was}");
            assert!(is.contains("(second)"), "{name} was not replaced: {is}");
        }
        assert!(!host.asked().contains(&LATEST.to_string()));
        let first = lines.replacen('\n', &format!(" at {}/nomi\n", bin.display()), 1);
        ran.prints(&format!("Installed {first}\n"));
        ran.prints_no("not on your PATH");
        ran.prints("Next, set up your editor");
    });
}

#[test]
fn an_archive_with_another_sum_is_refused() {
    each_shell(|machine| {
        let (host, wrong) = (Host::new(), "ab".repeat(32));
        let archive = publish(&host, "v0.0.3", "nomi v0.0.3 (tampered)", Some(&wrong));
        let ran = machine.install(&host, &[], &[("NOMI_VERSION", "v0.0.3")]);
        let ran = ran.ends(1);
        ran.refuses(&format!("install.sh: the SHA-256 of {archive} is "));
        ran.refuses(&format!(
            ", and nomi_v0.0.3_checksums.txt says {wrong}; nothing was installed\n"
        ));
        assert!(names(&machine.bin()).is_empty());
    });
}

#[test]
fn an_archive_without_a_sum_or_without_nomi_is_refused() {
    each_shell(|machine| {
        let host = Host::new();
        host.publish("v0.0.4", platform(), &[("nomi-engine", "an engine")]);
        let ran = machine.install(&host, &[], &[("NOMI_VERSION", "v0.0.4")]);
        ran.ends(1).refuses("holds no nomi; nothing was installed");
        let sums = "nomi_v0.0.4_checksums.txt";
        host.add("v0.0.4", sums, b"0  ./another.tar.gz\n".to_vec());
        let ran = machine.install(&host, &[], &[("NOMI_VERSION", "v0.0.4")]);
        ran.ends(1).refuses(&format!("{sums} lists no nomi_v0.0.4"));
        assert!(names(&machine.bin()).is_empty());
    });
}

/// It says what it found, and asks for nothing and writes nothing.
#[test]
fn a_machine_that_no_release_is_for_is_refused() {
    let page = "https://nomi-lang.org/tooling/install/";
    let cases: [(&str, &str, [&str; 2]); 3] = [
        ("FreeBSD", "x86_64", ["the operating system FreeBSD", page]),
        ("Linux", "riscv64", ["the architecture riscv64", page]),
        (
            "MINGW64_NT-10.0-26100",
            "x86_64",
            [
                "found MINGW64_NT-10.0-26100",
                "irm https://nomi-lang.org/install.ps1 | iex",
            ],
        ),
    ];
    let host = Host::new();
    let machine = Machine::new("/bin/sh");
    for (os, arch, said) in cases {
        let env = [("NOMI_INSTALL_OS", os), ("NOMI_INSTALL_ARCH", arch)];
        let ran = machine.install(&host, &[], &env).ends(1);
        said.iter().for_each(|x| ran.refuses(x));
    }
    machine.sums_nothing();
    let ran = machine.install(&host, &[], &[]).ends(1);
    ran.refuses("needs sha256sum or shasum to check the download");
    assert_eq!(host.asked(), [""; 0]);
    assert!(!machine.bin().exists());
}
