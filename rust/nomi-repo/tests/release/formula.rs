//! `scripts/homebrew-formula.sh`, over the checksums of a release that is made
//! up, `homebrew/nomi_v0.0.1_checksums.txt`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use nomi_regex::Regex;

use crate::run::{ran, Dir, Ran};
use crate::{read, root};

const SUMS: &str = "nomi_v0.0.1_checksums.txt";

fn kept(name: &str) -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.join("tests/release/homebrew").join(name)
}

fn formula(sums: &Path) -> Ran {
    let mut script = Command::new("bash");
    script.arg(root().join("scripts/homebrew-formula.sh"));
    ran(script.arg("v0.0.1").arg(sums))
}

/// The formula is the one that is kept beside the checksums, and each archive
/// in it has its own sum.
#[test]
fn a_formula_has_the_sum_of_each_archive() {
    let made = formula(&kept(SUMS)).ends(0).out;
    assert_eq!(made, read(kept("nomi.rb")));

    let sums = read(kept(SUMS));
    let sums = sums.lines().filter_map(|x| x.split_once("  ./"));
    let sums: BTreeMap<_, _> = sums.map(|(sum, name)| (name, sum)).collect();
    let pair = r##"/nomi_v#\{version\}_(\w+)\.tar\.gz"\n\s+sha256 "([0-9a-f]{64})""##;
    let pairs = Regex::compile(pair).unwrap().capture_groups_all(&made);
    let mut platforms = Vec::new();
    for pair in &pairs {
        let (platform, sum) = (pair[0].unwrap(), pair[1].unwrap());
        let archive = format!("nomi_v0.0.1_{platform}.tar.gz");
        assert_eq!(sums.get(&archive[..]), Some(&sum), "{archive}");
        platforms.push(platform);
    }
    platforms.sort_unstable();
    let four = ["darwin_amd64", "darwin_arm64", "linux_amd64", "linux_arm64"];
    assert_eq!(platforms, four);
    assert!(!made.contains('@') && !made.contains("depends_on"));
}

#[test]
fn a_release_without_one_of_them_has_no_formula() {
    let dir = Dir::new();
    let sums = read(kept(SUMS));
    let lacks = "nomi_v0.0.1_linux_arm64.tar.gz";
    let short: Vec<_> = sums.lines().filter(|x| !x.ends_with(lacks)).collect();
    let file = dir.join(SUMS);
    std::fs::write(&file, short.join("\n")).unwrap();
    let ran = formula(&file).ends(1);
    ran.refuses(&format!("gives no SHA-256 for {lacks}"));
    assert_eq!(ran.out, "");
}
