//! A release that `scripts/release.sh` built for this machine, installed by
//! `scripts/install.sh` and used. The script takes minutes, so this has one to
//! check only when `NOMI_RELEASE_DIST` names the directory that it wrote:
//!
//! ```text
//! NOMI_RELEASE_DIST=<dir> scripts/release.sh v0.0.0-dryrun
//! NOMI_RELEASE_DIST=<dir> cargo test --manifest-path rust/Cargo.toml -p nomi-repo --test release whole
//! ```

use std::path::Path;
use std::process::Command;

use crate::host::Host;
use crate::run::{names, platform, ran, Machine};

const HELLO: &str = "import std::io\n\nfn main()\n  io.print(\"hello\")\nend\n";

/// What reads std beyond `io`, and starts with a boot.
const BOOTED: &str = "import
  std::calendar.Date
  std::io
end

struct App
  port: Int
end

fn boot(_startup: Startup) -> Result<App, String>
  Ok(App{port: 8080})
end

fn main()
  io.print(\"port ${App.port}, day ${Date.day(Date\"2026-09-12\")}\")
end
";

const ENGINES: [&str; 2] = ["nomi-engine", "nomi-engine-compiler"];
const MODULES: [&str; 3] = [
    "nomi-engine-web.wasm",
    "nomi-engine.wasm",
    "nomi_engine_reactor.wasm",
];

fn held(archive: &Path) -> Vec<String> {
    let listed = ran(Command::new("tar").arg("-tzf").arg(archive)).ends(0);
    let mut names: Vec<_> = listed.out.lines().map(str::to_string).collect();
    names.sort();
    names
}

#[test]
fn a_whole_release_installs_and_builds() {
    let Some(dist) = std::env::var_os("NOMI_RELEASE_DIST") else {
        println!("NOMI_RELEASE_DIST names no release, so this checks nothing");
        return;
    };
    let dist = Path::new(&dist);
    let all = names(dist);
    let version = all.iter().find_map(|x| {
        x.strip_prefix("nomi_")?
            .strip_suffix("_checksums.txt")
            .map(str::to_string)
    });
    let version = version.expect("no checksums there");
    let of = |part: &str| dist.join(format!("nomi_{version}_{part}.tar.gz"));
    let own = platform();
    let whole = [&["nomi"][..], &ENGINES, &MODULES].concat();
    let mut sorted = whole.clone();
    sorted.sort_unstable();
    assert_eq!(held(&of(own)), sorted);
    assert_eq!(held(&of(&format!("{own}_engines"))), ENGINES);
    assert_eq!(held(&of("wasip1_wasm_engines")), MODULES);

    let host = Host::new();
    host.is_latest(&version);
    for name in all.iter().filter(|x| x.starts_with("nomi_")) {
        host.add(&version, name, std::fs::read(dist.join(name)).unwrap());
    }
    let machine = Machine::new("/bin/sh");
    let bin = machine.bin();
    let no_path = ("NOMI_NO_MODIFY_PATH", "1");
    let installed = machine.install(&host, &[], &[no_path]).ends(0);
    installed.prints(&format!("Installed nomi {version} ("));
    assert_eq!(names(&bin), sorted);

    let work = machine.home.join("work");
    machine.write(&work.join("hello.nomi"), HELLO);
    let run = |nomi: &Path, words: &[&str]| {
        let mut nomi = Command::new(nomi);
        nomi.env_clear().envs(machine.own()).env("PATH", &bin);
        nomi.env("NOMI_RELEASE_BASE_URL", &host.url);
        let ran = ran(nomi.args(words).current_dir(&work));
        println!("$ nomi {}\n{}{}", words.join(" "), ran.out, ran.err);
        ran.ends(0)
    };
    let own_nomi = bin.join("nomi");
    let nomi = |words: &[&str]| run(&own_nomi, words);
    let said = nomi(&["--version"]);
    let at = own.replace('_', "/");
    let is_named = said.out.starts_with(&format!("nomi {version} ("));
    assert!(is_named && said.out.ends_with(&format!(", {at})\n")));
    assert_eq!(nomi(&["run", "hello.nomi"]).out, "hello\n");
    machine.write(&work.join("booted.nomi"), BOOTED);
    let booted = nomi(&["run", "booted.nomi"]);
    assert_eq!(booted.out, "port 8080, day 12\n");

    let before = host.asked().len();
    nomi(&["build", "hello.nomi", "-o", "hello"]);
    assert_eq!(host.asked().len(), before, "an engine was downloaded");
    let built = ran(Command::new(work.join("hello")).env_clear()).ends(0);
    assert_eq!(built.out, "hello\n");

    let check = nomi(&["upgrade", "--check"]);
    check.prints(&format!("The latest release is {version}\n"));
    check.prints(&format!("is already the latest release, {version}\n"));

    // Homebrew links `nomi` alone to where PATH finds it, from the directory
    // that has the engines too (packaging/homebrew/nomi.rb).
    let link = machine.links("brew/bin", &own_nomi);
    let before = host.asked().len();
    run(&link, &["build", "hello.nomi", "-o", "linked"]);
    assert_eq!(host.asked().len(), before, "an engine was downloaded");

    // A module that is not beside `nomi` is in the archive of the modules.
    let wasm = ["build", "hello.nomi", "--target", "wasip1/wasm", "-o"];
    nomi(&[&wasm[..], &["here.wasm"]].concat());
    std::fs::remove_file(bin.join("nomi-engine.wasm")).unwrap();
    nomi(&[&wasm[..], &["there.wasm"]].concat());
    let modules = format!("nomi_{version}_wasip1_wasm_engines.tar.gz");
    assert!(host.asked().iter().any(|x| x.ends_with(&modules)));
    let [here, there] = ["here.wasm", "there.wasm"].map(|x| std::fs::read(work.join(x)).unwrap());
    assert!(here == there, "the two modules differ");
}
