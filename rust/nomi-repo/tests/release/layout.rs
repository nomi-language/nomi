//! The names that `scripts/release.sh`, the workflow and `nomi` each have for
//! what a release holds.

use nomi_regex::Regex;

use crate::{read, root};

/// What the first group of `pattern` is in each match that `text` has.
fn firsts(pattern: &str, text: &str) -> Vec<String> {
    let all = Regex::compile(pattern).unwrap().capture_groups_all(text);
    let mut all: Vec<_> = all.iter().filter_map(|x| Some(x[0]?.to_string())).collect();
    all.sort();
    all
}

const SCRIPT: &str = "scripts/release.sh";
const ENGINES: &str = "rust/nomi-compile/src/command/engine.rs";

#[test]
fn the_workflow_builds_each_platform_of_the_script() {
    let script = read(root().join(SCRIPT));
    let workflow = read(root().join(".github/workflows/release.yml"));
    let platforms = firsts("(?m)^\t\"(\\S+) \\w+\"$", &script);
    assert_eq!(platforms.len(), 4, "{SCRIPT} names {platforms:?}");
    let built = firsts(r"(?m)^\s+- triple: (\S+)$", &workflow);
    assert_eq!(built, platforms);
}

/// The system that `nomi build` writes for only with an engine that the user
/// built, since no release has one.
const UNRELEASED: &str = "windows/amd64";

/// `nomi build` asks for the archive of a platform, and for a module in the one
/// of the modules, by these names.
#[test]
fn the_script_writes_what_nomi_downloads() {
    let script = read(root().join(SCRIPT));
    let engines = read(root().join(ENGINES));
    let systems = engines.split_once("const SYSTEMS").unwrap().1;
    let systems = systems.split_once("];").unwrap().0;
    let systems = firsts(r#""(\w+/\w+)""#, systems);
    let platforms = firsts("(?m)^\t\"\\S+ (\\w+)\"$", &script);
    let released = systems.iter().filter(|x| *x != UNRELEASED);
    let named: Vec<_> = released.map(|x| x.replace('/', "_")).collect();
    assert_eq!(
        named.len() + 1,
        systems.len(),
        "{ENGINES} names {systems:?}"
    );
    assert_eq!(platforms, named);

    let modules = firsts(r"(?m)^modules=\((.*)\)$", &script);
    let mut modules: Vec<_> = modules[0].split(' ').collect();
    modules.sort_unstable();
    assert_eq!(modules, firsts(r#"file: "(\S+\.wasm)""#, &engines));
}

/// A step that is none is refused before any other step runs.
#[test]
fn a_step_that_is_none_is_refused() {
    let dir = crate::run::Dir::new();
    let mut script = std::process::Command::new("bash");
    script
        .arg(root().join(SCRIPT))
        .env("NOMI_RELEASE_DIST", &*dir);
    script.args(["v0.0.0-dryrun", "parts", "riscv64gc-unknown-linux-gnu"]);
    let ran = crate::run::ran(&mut script).ends(1);
    ran.refuses("release.sh: riscv64gc-unknown-linux-gnu is no step: parts, checksums, or one of");
    assert!(crate::run::names(&dir).is_empty());
}

/// A release that lacks an archive has no checksums.
#[test]
fn a_release_with_an_archive_missing_is_refused() {
    let dir = crate::run::Dir::new();
    let version = "v0.0.0-dryrun";
    let script = read(root().join(SCRIPT));
    let mut parts = firsts("(?m)^\t\"\\S+ (\\w+)\"$", &script);
    parts.extend(parts.clone().iter().map(|x| format!("{x}_engines")));
    parts.push("wasip1_wasm_engines".to_string());
    let archive = |part: &str| dir.join(format!("nomi_{version}_{part}.tar.gz"));
    for part in &parts {
        std::fs::write(archive(part), part).unwrap();
    }
    let run = || {
        let mut script = std::process::Command::new("bash");
        script.arg(root().join(SCRIPT)).args([version, "checksums"]);
        crate::run::ran(script.env("NOMI_RELEASE_DIST", &*dir))
    };
    let sums = dir.join(format!("nomi_{version}_checksums.txt"));
    std::fs::remove_file(archive("linux_arm64_engines")).unwrap();
    let missing = "nomi_v0.0.0-dryrun_linux_arm64_engines.tar.gz";
    run().ends(1).refuses(&format!("lacks {missing}\n"));
    assert!(!sums.exists());

    std::fs::write(archive("linux_arm64_engines"), "again").unwrap();
    run().ends(0);
    assert_eq!(read(sums).lines().count(), 9);
    assert!(read(dir.join("nomi.rb")).contains("version \"0.0.0-dryrun\""));
}
