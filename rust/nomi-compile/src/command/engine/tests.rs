use std::io::Cursor;

use nomi_cache::disk::Temporary;
use nomi_vm::{attached_image, attached_trailer};

use super::*;

#[path = "../../../tests/release/mod.rs"]
mod release;

use release::Host;

/// A system that this machine is not.
fn other() -> &'static str {
    match host() == "linux/amd64" {
        true => "linux/arm64",
        false => "linux/amd64",
    }
}

/// What an engine for `target` starts with, with `text` after it.
fn engine(target: &str, text: &str) -> Vec<u8> {
    let mut out = match target {
        "linux/amd64" | "linux/arm64" => b"\x7fELF\x02\x01\x01".to_vec(),
        "darwin/amd64" => [0xfeed_facf_u32, 0x0100_0007]
            .map(u32::to_le_bytes)
            .concat(),
        "darwin/arm64" => [0xfeed_facf_u32, 0x0100_000c]
            .map(u32::to_le_bytes)
            .concat(),
        "windows/amd64" => b"MZ".to_vec(),
        _ => b"\0asm\x01\0\0\0".to_vec(),
    };
    out.resize(0x80, 0);
    match target {
        "linux/amd64" => out[18] = 0x3e,
        "linux/arm64" => out[18] = 0xb7,
        "windows/amd64" => {
            out[0x3c] = 0x40;
            out[0x40..0x46].copy_from_slice(b"PE\0\0\x64\x86");
        }
        _ => {}
    }
    out.extend(text.bytes());
    out
}

/// A machine whose command is in `bin` of the directory, and which has nothing
/// anywhere.
fn places(dir: &Path, releases: &str) -> Places {
    Places {
        variable: |_| None,
        named: None,
        beside: vec![dir.join("bin")],
        cache: Ok(dir.join("cache")),
        release: Some("v0.0.2".to_string()),
        is_offline: false,
        releases: Releases::at(releases),
    }
}

fn scratch() -> Temporary {
    Temporary::new(&std::env::temp_dir(), "engine").unwrap()
}

fn put(path: &Path, octets: &[u8]) {
    replace(path, octets, Mode(0o755)).unwrap();
}

/// What was read, by the text after its head.
fn text(read: Result<Vec<u8>, String>) -> String {
    let octets = read.unwrap();
    String::from_utf8(octets[0x80..].to_vec()).unwrap()
}

/// An unreachable host: what is found before it never asks.
const NOWHERE: &str = "http://127.0.0.1:1/releases";

#[test]
fn the_engine_of_another_system_is_looked_for_in_order() {
    let dir = scratch();
    let target = other();
    let below = target.replace('/', "_");
    let mut places = places(dir.path(), NOWHERE);
    places.named = Some(dir.path().join("named"));
    let at = |place: &str| dir.path().join(place).join(&below).join("nomi-engine");
    let read = |places: &Places| Engine::of(target, false).read_from(places);
    // An engine of this system, beside the command, is none for the other.
    let own = Engine::of(&host(), false);
    put(
        &dir.path().join("bin").join(&own.file),
        &engine(&host(), "own"),
    );
    for place in ["cache/nomi-vm/v0.0.2", "bin/engines", "named"] {
        put(&at(place), &engine(target, place));
        assert_eq!(text(read(&places)), place);
    }
    assert_eq!(text(own.read_from(&places)), "own");
}

#[test]
fn an_engine_for_another_system_than_asked_for_is_refused() {
    let dir = scratch();
    let mut places = places(dir.path(), NOWHERE);
    places.named = Some(dir.path().to_path_buf());
    let below = other().replace('/', "_");
    let path = dir.path().join(below).join("nomi-engine");
    let read = |octets: &[u8]| {
        put(&path, octets);
        Engine::of(other(), false).read_from(&places).unwrap_err()
    };
    let shown = slashed(&path);
    let wrong = read(&engine("windows/amd64", ""));
    let want = format!("{shown} is built for windows/amd64, not {}", other());
    assert_eq!(wrong, want);
    let wrong = read(b"#!/bin/sh");
    let want = format!("{shown} is not an executable for {}", other());
    assert_eq!(wrong, want);
}

#[test]
fn a_file_says_what_it_is_for() {
    for target in SYSTEMS.into_iter().chain([WASM]) {
        assert_eq!(target_of(&engine(target, "")), Some(target));
    }
    let own = std::env::current_exe().and_then(std::fs::read).unwrap();
    if is_known(&host()) {
        assert_eq!(target_of(&own), Some(&*host()));
    }
    let cut = |target: &str, at: usize| engine(target, "")[..at].to_vec();
    for none in [
        Vec::new(),
        b"MZ".to_vec(),
        b"#!/bin/sh\n".to_vec(),
        cut("linux/amd64", 18),
        cut("darwin/arm64", 6),
        cut("windows/amd64", 0x44),
    ] {
        assert_eq!(target_of(&none), None, "{none:?}");
    }
}

/// The archive of the target goes into the cache whole, so that a second build
/// asks for nothing.
#[test]
fn an_engine_is_downloaded_once() {
    let own = super::host();
    for target in SYSTEMS.into_iter().filter(|x| *x != own) {
        let dir = scratch();
        let host = Host::new("v0.0.2");
        let below = target.replace('/', "_");
        // As scripts/release.sh names them.
        let [plain, compiler] = match target {
            "windows/amd64" => ["nomi-engine.exe", "nomi-engine-compiler.exe"],
            _ => ["nomi-engine", "nomi-engine-compiler"],
        };
        let engines = [
            (plain, engine(target, "plain")),
            (compiler, engine(target, "compiler")),
        ];
        let engines = engines.each_ref().map(|x| (x.0, &*x.1));
        host.publish("v0.0.2", &format!("{below}_engines"), &engines, true);
        let places = places(dir.path(), &host.url);
        let read = |compiles| text(Engine::of(target, compiles).read_from(&places));
        assert_eq!(read(false), "plain");
        let asked = [
            "download/v0.0.2/nomi_v0.0.2_checksums.txt".to_string(),
            format!("download/v0.0.2/nomi_v0.0.2_{below}_engines.tar.gz"),
        ];
        assert_eq!(host.asked(), asked);
        assert_eq!(read(true), "compiler");
        assert_eq!(read(false), "plain");
        assert_eq!(host.asked(), asked);
        let kept = dir.path().join("cache/nomi-vm/v0.0.2").join(below);
        assert!(runs(&kept.join(plain)));
    }
}

/// Nothing is kept of an archive that is not the one of the release.
#[test]
fn an_archive_with_another_sum_is_refused() {
    let dir = scratch();
    let host = Host::new("v0.0.2");
    let end = format!("{}_engines", other().replace('/', "_"));
    let files = [("nomi-engine", &*engine(other(), ""))];
    host.publish("v0.0.2", &end, &files, false);
    let places = places(dir.path(), &host.url);
    let why = Engine::of(other(), false).read_from(&places).unwrap_err();
    assert!(
        why.contains("does not match the release's checksum file"),
        "{why}"
    );
    assert!(!dir.path().join("cache").exists());
}

/// A message says for which target there is no engine, where it was looked for,
/// why none was downloaded, and how to get one.
#[test]
fn an_engine_that_is_nowhere_is_named() {
    let dir = scratch();
    let target = other();
    let below = target.replace('/', "_");
    let of = |places: &Places| {
        let why = Engine::of(target, false).read_from(places).unwrap_err();
        let shown = slashed(dir.path());
        assert!(
            why.starts_with(&format!("no nomi-engine for {target}, which ")),
            "{why}"
        );
        assert!(
            why.contains(&format!("\n  {shown}/bin/engines/{below}\n")),
            "{why}"
        );
        assert!(
            why.ends_with(&format!("as {below}/nomi-engine with NOMI_ENGINE_DIR")),
            "{why}"
        );
        why
    };
    let host = Host::new("v0.0.2");
    let mut places = places(dir.path(), &host.url);
    let why = of(&places);
    let sums = format!("{}/download/v0.0.2/nomi_v0.0.2_checksums.txt", host.url);
    let failed = format!("and downloading it failed: {sums}: HTTP 404 Not Found.");
    assert!(why.contains(&failed), "{why}");
    assert!(why.contains("/cache/nomi-vm/v0.0.2/"), "{why}");
    let asked = host.asked().len();
    places.is_offline = true;
    let why = of(&places);
    let forbidden = "and --offline forbids downloading it from release v0.0.2.";
    assert!(why.contains(forbidden), "{why}");
    places.release = None;
    let why = of(&places);
    assert!(why.contains("and this nomi is no release, "), "{why}");
    assert_eq!(host.asked().len(), asked);
}

/// The program is found from the end of the file, whatever the form of the
/// engine is.
#[test]
fn a_program_follows_an_engine_of_each_form() {
    for target in SYSTEMS {
        let engine = engine(target, "an engine");
        let trailer = attached_trailer(engine.len() as u64, 5);
        let exe = [&*engine, b"image", &trailer].concat();
        assert_eq!(target_of(&exe), Some(target));
        let image = attached_image(&mut Cursor::new(&exe));
        assert_eq!(image, Ok(Some(b"image".to_vec())));
    }
}

#[test]
fn a_target_that_no_engine_is_for_is_refused() {
    let system = |target: &str| super::super::build::system("nomi build", target.to_string());
    for target in SYSTEMS {
        assert_eq!(system(target), Ok(target.to_string()));
    }
    let why = system("plan9/amd64").unwrap_err();
    let want = "nomi build: there is no engine for plan9/amd64; the targets are darwin/arm64, \
                darwin/amd64, linux/amd64, linux/arm64, windows/amd64 and wasip1/wasm";
    assert_eq!(why, want);
    let why = system("js/wasm").unwrap_err();
    assert!(why.contains("nomi build --web"), "{why}");
}
