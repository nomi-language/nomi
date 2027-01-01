//! What reads the version that `build.rs` stamps, beside `nomi version`.

use std::io::{BufReader, Write as _};
use std::process::{Command, Stdio};

use nomi_host::{find, HostFn};
use nomi_lsp::rpc::{self, Read};
use nomi_project::Settings;
use serde_json::json;

/// An editor shows what `nomi version` calls this build.
#[test]
fn the_language_server_names_its_build() {
    let nomi = || Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    let said = nomi().arg("version").output().unwrap();
    let said = String::from_utf8(said.stdout).unwrap();
    let mut server = nomi()
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = server.stdin.take().unwrap();
    let params = json!({"capabilities": {}});
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params});
    rpc::write(&mut to, &ask).unwrap();
    to.flush().unwrap();
    let answer = rpc::read(&mut BufReader::new(server.stdout.take().unwrap()));
    _ = server.kill();
    server.wait().unwrap();
    let Ok(Read::Message(answer)) = answer else {
        panic!("no answer")
    };
    let version = answer["result"]["serverInfo"]["version"].as_str().unwrap();
    // `nomi v1.2.3 (0123456789ab, darwin/arm64)`, or without the release.
    let commit = version.rsplit([' ', '(']).next().unwrap();
    let commit = commit.trim_end_matches(')');
    assert_ne!(commit, "");
    assert!(said.contains(commit), "{version}: {said}");
}

/// A command that is a release takes the first-party packages at its version,
/// and a program that it runs is told of it.
#[test]
fn a_release_is_known_to_what_it_runs() {
    nomi_cache::version::built_from("v0.0.2 (0123456789ab)".to_string());
    let settings = Settings::of_command(nomi_compile::std::locale_data);
    assert_eq!(settings.release.as_deref(), Some("v0.0.2"));
    let Some(HostFn::Pure(release)) = find("system/host.nomi_release") else {
        panic!("no such function")
    };
    let answer = release(&[]).unwrap();
    let [release] = answer.as_variant().unwrap().fields() else {
        panic!("{answer:?} is no release")
    };
    let release = release.as_str().unwrap();
    assert_eq!(&release[..], "v0.0.2");
}
