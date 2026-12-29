//! Says to `nomi-rs mcp` what a Go test said to Go's server
//! (`internal/mcp/export_test.go` writes it), and requires the same answers.
//! `differs.txt` lists each request that has another one, with what this
//! server says, under a `#` line that says why. `NOMI_MCP_BOTH=1` prints what
//! both say. The uses that `references` answers are compared in the order of
//! their places, since each server has them in one of its
//! own.
//!
//! `NOMI_MCP_STEPS` names the directory that the Go test wrote. The project in
//! it is written again, step by step, so the paths in the answers are the
//! same.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

use serde_json::Value;

/// How long the server has for each answer.
const WAITS: Duration = Duration::from_secs(300);

/// How much the list has of what this server says.
const LONGEST: usize = 160;

#[test]
fn requests() {
    let Some(dir) = std::env::var_os("NOMI_MCP_STEPS").map(PathBuf::from) else {
        println!("skipped: NOMI_MCP_STEPS names no directory of requests");
        return;
    };
    let steps = std::fs::read_to_string(dir.join("steps.jsonl")).unwrap();
    let steps = steps.lines().map(|x| serde_json::from_str(x).unwrap());
    let steps: Vec<Value> = steps.collect();
    let project = dir.join("project");
    std::fs::remove_dir_all(&project).unwrap();
    std::fs::create_dir(&project).unwrap();

    // The passes that the test tools leave out are this run's own.
    let cache = dir.join("cache-rs");
    _ = std::fs::remove_dir_all(&cache);
    let mut server = Command::new(env!("CARGO_BIN_EXE_nomi-rs"))
        .arg("mcp")
        .current_dir(&project)
        .env("NOMI_ARTIFACT_CACHE", &cache)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = server.stdin.take().unwrap();
    let from = BufReader::new(server.stdout.take().unwrap());
    let (said, answers) = channel();
    std::thread::spawn(move || {
        let lines = from.lines().map_while(Result::ok);
        lines.for_each(|x| said.send(x).unwrap_or_default());
    });

    let (mut asked, mut differ) = (0, Vec::new());
    for step in &steps {
        if let Some(path) = step["write"].as_str() {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, step["text"].as_str().unwrap()).unwrap();
            continue;
        }
        let line = step["send"].as_str().unwrap();
        writeln!(to, "{line}").unwrap();
        // What gets no answer is held by the next one, which is another's.
        if step["answer"].is_null() {
            continue;
        }
        asked += 1;
        let answer = answers.recv_timeout(WAITS);
        let answer = answer.unwrap_or_else(|why| panic!("no answer to {line}: {why}"));
        let answer: Value = serde_json::from_str(&answer).unwrap();
        let is_of_uses = line.contains("\"references\"");
        let compared = |x: &Value| if is_of_uses { in_order(x) } else { x.clone() };
        if compared(&answer) == compared(&step["answer"]) {
            continue;
        }
        let shown = |x: &Value| {
            x.to_string()
                .replace(&*project.to_string_lossy(), "<project>")
        };
        if std::env::var_os("NOMI_MCP_BOTH").is_some() {
            let (go, rust) = (shown(&step["answer"]), shown(&answer));
            eprintln!("{line}\n  Go   {go}\n  Rust {rust}");
        }
        let text = &answer["result"]["content"][0]["text"];
        let text = text.as_str().or(answer["error"]["message"].as_str());
        let text = text.map_or(Value::Null, Value::from);
        let mut line = format!("{line} => {}", shown(&text));
        if let Some((end, _)) = line.char_indices().nth(LONGEST) {
            line.truncate(end);
            line += "…";
        }
        differ.push(line);
    }
    drop(to);
    assert!(server.wait().unwrap().success());
    println!(
        "{asked} requests: {} the same, {} different",
        asked - differ.len(),
        differ.len()
    );

    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mcp/differs.txt");
    let list = std::fs::read_to_string(list).unwrap();
    let listed = list
        .lines()
        .filter(|x| !x.is_empty() && !x.starts_with('#'));
    let listed: Vec<&str> = listed.collect();
    let new = differ.iter().filter(|x| !listed.contains(&&***x));
    let gone = listed.iter().filter(|x| !differ.iter().any(|d| d == *x));
    let (new, gone) = (lines(new), lines(gone));
    assert!(
        new.is_empty() && gone.is_empty(),
        "not listed:\n{new}\nlisted, and does not differ:\n{gone}"
    );
}

/// The answer with its uses in the order of their places, in the text too.
fn in_order(answer: &Value) -> Value {
    let mut answer = answer.clone();
    let sort = |x: &mut Value| {
        if let Some(uses) = x["locations"].as_array_mut() {
            uses.sort_by_key(|x| (x["file"].to_string(), x["line"].as_u64(), x["col"].as_u64()));
        }
    };
    let text = &mut answer["result"]["content"][0]["text"];
    let read = text.as_str().map(serde_json::from_str::<Value>);
    if let Some(Ok(mut said)) = read {
        sort(&mut said);
        *text = said;
        sort(&mut answer["result"]["structuredContent"]);
    }
    answer
}

fn lines(of: impl Iterator<Item = impl std::fmt::Display>) -> String {
    of.fold(String::new(), |mut out, x| {
        writeln!(out, "{x}").unwrap();
        out
    })
}
