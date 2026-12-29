//! Holds the REPL to what Go's says for the same inputs.
//!
//! `scripts.txt` has the scripts, and `TestReplExport` (cmd/nomi) writes what
//! Go's REPL says for each to the directory that `NOMI_REPL_EXPORT` names:
//!
//! ```sh
//! NOMI_REPL_EXPORT=<an empty directory> go test ./cmd/nomi -run '^TestReplExport$' -count=1
//! NOMI_REPL_EXPORT=<it> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test repl -- --nocapture
//! ```
//!
//! `differ.txt` lists the scripts whose transcripts differ, each with its reason.
//! `NOMI_REPL_ONLY=<text>` runs only the scripts whose names hold the text, and
//! prints both transcripts of each that differs.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use nomi_compile::repl::{lines, run, Session};
use nomi_vm::Standard;

const SCRIPTS: &str = include_str!("scripts.txt");
const DIFFER: &str = include_str!("differ.txt");

/// Each script's name and lines.
fn scripts() -> Vec<(&'static str, &'static str)> {
    let all = SCRIPTS
        .strip_prefix("=== ")
        .expect("scripts.txt starts with a name");
    let all = all.split("\n=== ");
    all.map(|x| x.split_once('\n').unwrap_or((x, ""))).collect()
}

/// What went to each stream, in order.
type Written = Vec<(Standard, Vec<u8>)>;

/// What a session over `script` in the directory `at` says, as `TestReplExport`
/// writes it.
fn transcript(script: &str, at: &Path) -> String {
    let said: Arc<Mutex<Written>> = Arc::default();
    let to = said.clone();
    let sink = move |on: Standard, octets: &[u8]| {
        let mut said = to.lock().expect("no writer panics");
        match said.last_mut() {
            Some((last, text)) if *last == on => text.extend(octets),
            _ => said.push((on, octets.to_vec())),
        }
    };
    let nothing = Box::new(std::io::empty());
    let session = Session::new(at.into(), nothing, Box::new(sink));
    let mut session = session.expect("std is whole");
    run(&mut session, lines(script.as_bytes()));
    let said = said.lock().expect("no writer panics");
    let mut out = String::new();
    for (on, text) in &*said {
        let mark = if *on == Standard::Output { 1 } else { 2 };
        let text = String::from_utf8_lossy(text);
        for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
            out += &format!("{mark} {line}\n");
        }
        if !text.ends_with('\n') {
            out += "\\\n";
        }
    }
    out
}

/// An empty directory that holds notes/a.txt. Programs name files from it.
fn directory(name: &str) -> std::path::PathBuf {
    let at = std::env::temp_dir().join(format!("nomi-repl-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&at);
    std::fs::create_dir_all(at.join("notes")).expect("a directory of its own");
    std::fs::write(at.join("notes/a.txt"), "alpha\n").expect("a file in it");
    std::env::set_current_dir(&at).expect("it is there");
    at
}

#[test]
fn a_session_says_what_gos_does() {
    let Ok(export) = std::env::var("NOMI_REPL_EXPORT") else {
        println!("no transcripts of Go's REPL: set NOMI_REPL_EXPORT");
        return;
    };
    let only = std::env::var("NOMI_REPL_ONLY").ok();
    let mut listed: BTreeMap<&str, &str> = BTreeMap::new();
    for line in DIFFER
        .lines()
        .filter(|x| !x.is_empty() && !x.starts_with('#'))
    {
        let (name, why) = line.split_once(": ").expect("a name and a reason");
        listed.insert(name, why);
    }
    let (mut same, mut differs) = (0, Vec::new());
    for (i, (name, script)) in scripts().into_iter().enumerate() {
        if only.as_ref().is_some_and(|x| !name.contains(&**x)) {
            continue;
        }
        let of_go = Path::new(&export).join(format!("{i}.txt"));
        let of_go = std::fs::read_to_string(of_go).expect("a transcript of each script");
        let at = directory(&i.to_string());
        let own = transcript(script, &at);
        let _ = std::fs::remove_dir_all(&at);
        if own == of_go {
            same += 1;
            continue;
        }
        if only.is_some() || !listed.contains_key(name) {
            println!("=== {name}\n--- go\n{of_go}--- rust\n{own}");
        }
        differs.push(name);
    }
    println!(
        "{same} transcripts are the same, and {} differ",
        differs.len()
    );
    if only.is_none() {
        let listed: Vec<&str> = listed.into_keys().collect();
        differs.sort_unstable();
        assert_eq!(
            differs, listed,
            "the transcripts that differ are the ones of differ.txt"
        );
    }
}
