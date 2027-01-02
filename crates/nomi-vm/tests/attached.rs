//! `nomi-engine` with a program attached, as `nomi build` makes one.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of the engine with bytes that are no image attached.
fn built(dir: &Path) -> PathBuf {
    let mut exe = std::fs::read(env!("CARGO_BIN_EXE_nomi-engine")).unwrap();
    let start = exe.len() as u64;
    let image = b"no image";
    exe.extend(image);
    for number in [start, image.len() as u64] {
        exe.extend(number.to_le_bytes());
    }
    exe.extend(b"NOMIEXE\x01");
    let path = dir.join(format!("app{}", std::env::consts::EXE_SUFFIX));
    // A copy keeps the permission to run it.
    std::fs::copy(env!("CARGO_BIN_EXE_nomi-engine"), &path).unwrap();
    std::fs::write(&path, exe).unwrap();
    path
}

fn said(exe: &Path, args: &[&str], profile: &str) -> (Option<i32>, String) {
    let ran = Command::new(exe)
        .args(args)
        .env("NOMI_PROFILE", profile)
        .output()
        .unwrap();
    (ran.status.code(), String::from_utf8(ran.stderr).unwrap())
}

#[test]
fn it_runs_its_program_whatever_its_name_and_arguments_are() {
    let dir = std::env::temp_dir().join(format!("nomi-attached-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = built(&dir);
    let linked = dir.join("linked");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&exe, &linked).unwrap();
    // Not every account of Windows may make a symlink.
    #[cfg(not(unix))]
    std::fs::hard_link(&exe, &linked).unwrap();
    for path in [&exe, &linked] {
        for args in [&[][..], &["run", "missing.bin"], &["test", "missing"]] {
            let (status, said) = said(path, args, "0");
            assert_eq!(status, Some(2));
            assert!(said.starts_with("nomi-engine: machine error: "), "{said}");
        }
    }
    let renamed = dir.join("other");
    std::fs::rename(&exe, &renamed).unwrap();
    let (status, said) = said(&renamed, &[], "1");
    assert_eq!(status, Some(2));
    assert!(said.starts_with("nomi-engine: machine error: "), "{said}");
    std::fs::remove_dir_all(&dir).unwrap();
}
