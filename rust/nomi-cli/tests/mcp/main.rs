//! Holds a conversation with `nomi-rs mcp`, and requires its answers.
//!
//! `cases/mcp.txt` has its steps in their order: a `write` of a file of a small
//! project, and a `send` of a line with the `answer` to it, or with none for a
//! line that gets none. The server reads the project as the steps have written
//! it by then. A text that an answer has again as `structuredContent` is there
//! once, after the message that holds it ([`written`]).
//!
//! `NOMI_MCP_STEPS` names a directory that a Go test wrote
//! (`internal/mcp/export_test.go`), whose conversation is held in the place of
//! that. `differs.txt` lists each request that Go's server answers otherwise, with
//! what this one says, under a `#` line that says why. `NOMI_MCP_BOTH=1` prints
//! what both say. The uses that `references` answers are compared in the order
//! of their places, since each server has them in one of its own.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

use serde_json::{json, Value};

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

/// How long the server has for each answer.
const WAITS: Duration = Duration::from_secs(300);

/// How much the list has of what this server says.
const LONGEST: usize = 160;

enum Step {
    Write(String, String),
    /// A line, and whether it gets an answer.
    Send(String, bool),
}

/// What the server answers to each line that `steps` send, in the `project`,
/// which is empty. The passes that its test tools leave out are kept in `cache`.
fn held(steps: &[Step], project: &Path, cache: &Path) -> Vec<Value> {
    let mut server = Command::new(env!("CARGO_BIN_EXE_nomi-rs"))
        .arg("mcp")
        .current_dir(project)
        .env("NOMI_ARTIFACT_CACHE", cache)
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
    let mut out = Vec::new();
    for step in steps {
        let (line, is_answered) = match step {
            Step::Write(path, text) => {
                let path = project.join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
                continue;
            }
            Step::Send(line, is_answered) => (line, is_answered),
        };
        writeln!(to, "{line}").unwrap();
        // What gets no answer is held by the next one, which is another's.
        if !is_answered {
            continue;
        }
        let answer = answers.recv_timeout(WAITS);
        let answer = answer.unwrap_or_else(|why| panic!("no answer to {line}: {why}"));
        let mut answer: Value = serde_json::from_str(&answer).unwrap();
        // It is the commit that the command was built from, where that is known.
        if let Some(version) = answer.pointer_mut("/result/serverInfo/version") {
            *version = json!("unknown");
        }
        out.push(answer);
    }
    drop(to);
    assert!(server.wait().unwrap().success());
    out
}

/// An answer as `cases/mcp.txt` has it: the message, with `<below>` in the place
/// of the text of what a tool says and of its `structuredContent` when that is the
/// same, and then the text. `<repository>` is the directory that has std.
fn written(answer: &Value, project: &Path) -> String {
    let mut answer = answer.clone();
    let result = &mut answer["result"];
    let mut below = String::new();
    if let Some(text) = result["content"][0]["text"].as_str().map(str::to_string) {
        result["content"][0]["text"] = json!("<below>");
        if serde_json::from_str::<Value>(&text).ok().as_ref() == Some(&result["structuredContent"])
        {
            result["structuredContent"] = json!("<below>");
        }
        below = format!("\n{text}");
    } else if result.is_null() {
        answer.as_object_mut().unwrap().remove("result");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap();
    let out = format!("{answer}{below}");
    out.replace(&*project.to_string_lossy(), "<project>")
        .replace(&*root.to_string_lossy(), "<repository>")
}

#[test]
fn a_conversation_has_its_answers() {
    let cases = sources::cases("mcp.txt");
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let dir = temp.join(format!("nomi-mcp-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let steps = cases.iter().map(|x| {
        let text = String::from_utf8(x.source.clone()).unwrap();
        match &*x.population {
            "write" => Step::Write(x.name.clone(), text),
            "send" => {
                let line = text.replace("<project>", &project.to_string_lossy());
                Step::Send(line, x.answers.contains_key("answer"))
            }
            other => panic!("no step is a {other}"),
        }
    });
    let steps: Vec<Step> = steps.collect();
    let answers = held(&steps, &project, &dir.join("cache"));
    let (mut asked, mut wrong) = (0, sources::Corrections::new());
    let is_answered = |x: &&sources::Input| x.answers.contains_key("answer");
    for (case, answer) in cases.iter().filter(is_answered).zip(answers) {
        asked += 1;
        let (want, got) = (&case.answers["answer"], written(&answer, &project));
        if !want.is(got.as_bytes()) {
            want.show(case, "answer", got.as_bytes());
            println!("---- it answers\n{got}\n----");
            let answer = ("answer".to_string(), Some(got.into_bytes()));
            wrong.insert(case.number, [answer].into());
        }
    }
    _ = std::fs::remove_dir_all(&dir);
    let count = wrong.len();
    println!("{asked} requests, {count} with another answer");
    if !sources::correct("NOMI_MCP_STEPS", "mcp.txt", wrong) {
        assert_eq!(count, 0, "requests with another answer");
    }
}

#[test]
fn a_conversation_is_answered_as_in_go() {
    let Some(dir) = std::env::var_os("NOMI_MCP_STEPS").map(PathBuf::from) else {
        return;
    };
    let steps = std::fs::read_to_string(dir.join("steps.jsonl")).unwrap();
    let steps = steps.lines().map(|x| serde_json::from_str(x).unwrap());
    let all: Vec<Value> = steps.collect();
    // The answers have the paths of the project that Go's server read.
    let project = dir.join("project");
    std::fs::remove_dir_all(&project).unwrap();
    std::fs::create_dir(&project).unwrap();
    let cache = dir.join("cache-rs");
    _ = std::fs::remove_dir_all(&cache);
    let text = |x: &Value| x.as_str().unwrap().to_string();
    let steps = all.iter().map(|x| match x["write"].as_str() {
        Some(path) => Step::Write(path.into(), text(&x["text"])),
        None => Step::Send(text(&x["send"]), !x["answer"].is_null()),
    });
    let steps: Vec<Step> = steps.collect();
    let answers = held(&steps, &project, &cache);

    let (mut asked, mut differ) = (0, Vec::new());
    let sent = all.iter().filter(|x| !x["answer"].is_null());
    for (step, answer) in sent.zip(answers) {
        asked += 1;
        let line = step["send"].as_str().unwrap();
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
