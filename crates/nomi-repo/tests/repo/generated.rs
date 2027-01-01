//! The queries of an editor are those that its script writes from the
//! canonical ones, so nobody edited one, or changed a canonical one alone.
//! `nomi editor install` writes them as they are committed.

#![cfg(unix)]

use std::process::Command;

use crate::files::root;

fn check(script: &str) {
    let mut run = Command::new("bash");
    run.arg(root().join("scripts").join(script)).arg("--check");
    let ran = run.output().unwrap();
    let said = [ran.stdout, ran.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    assert!(ran.status.success(), "{script} --check: {said}");
}

#[test]
fn the_queries_of_zed_are_generated() {
    check("sync-zed-highlights.sh");
}

#[test]
fn the_queries_of_helix_are_generated() {
    check("sync-helix-runtime.sh");
}

#[test]
fn the_queries_of_neovim_are_generated() {
    check("sync-nvim-runtime.sh");
}
