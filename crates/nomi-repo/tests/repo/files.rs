//! The files that git tracks.

use std::path::{Path, PathBuf};
use std::process::Command;

use nomi_regex::Regex;

pub fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.ancestors().nth(2).unwrap().to_path_buf()
}

pub fn git(words: &[&str]) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(root()).args(words);
    git
}

/// The tracked files that one of the pathspecs `of` matches, by their paths
/// from the root. One that is deleted and not yet committed is none.
pub fn tracked(of: &[&str]) -> Vec<String> {
    let list = git(&["ls-files", "-z", "--"]).args(of).output();
    let list = String::from_utf8(list.unwrap().stdout).unwrap();
    let names = list.split_terminator('\0').map(str::to_string);
    let root = root();
    names.filter(|x| root.join(x).is_file()).collect()
}

/// The text of a tracked file.
pub fn read(name: &str) -> String {
    let text = std::fs::read(root().join(name));
    let text = text.unwrap_or_else(|why| panic!("{name}: {why}"));
    String::from_utf8_lossy(&text).into_owned()
}

/// Fails with every one of `problems`.
pub fn none(problems: &[String]) {
    let count = problems.len();
    assert!(count == 0, "{count} problems:\n{}", problems.join("\n"));
}

pub fn regex(pattern: &str) -> Regex {
    Regex::compile(pattern).unwrap()
}

/// What the first group of `pattern` is in each match that `text` has.
pub fn firsts<'t>(pattern: &str, text: &'t str) -> Vec<&'t str> {
    let all = regex(pattern).capture_groups_all(text);
    all.iter().filter_map(|x| x[0]).collect()
}
