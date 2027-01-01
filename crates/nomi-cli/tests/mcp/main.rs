//! Holds a conversation with `nomi-rs mcp`, and requires its answers.
//!
//! `cases/mcp.txt` has its steps in their order: a `write` of a file of a small
//! project, and a `send` of a line with the `answer` to it, or with none for a
//! line that gets none. The server reads the project as the steps have written
//! it by then. A text that an answer has again as `structuredContent` is there
//! once, after the message that holds it ([`written`]).

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

use nomi_host::words;
use nomi_project::files::{real, slashed};
use serde_json::{json, Value};

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

/// How long the server has for each answer.
const WAITS: Duration = Duration::from_secs(300);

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
    let root = real(&root).unwrap();
    let out = format!("{answer}{below}");
    // Each system has its own words for a file that is not there.
    let absent = words(&std::io::Error::from_raw_os_error(2));
    out.replace(&slashed(project), "<project>")
        .replace(&slashed(&root), "<repository>")
        .replace(&absent, "no such file or directory")
}

#[test]
fn a_conversation_has_its_answers() {
    let cases = sources::cases("mcp.txt");
    let temp = real(&std::env::temp_dir()).unwrap();
    let dir = temp.join(format!("nomi-mcp-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let steps = cases.iter().map(|x| {
        let text = String::from_utf8(x.source.clone()).unwrap();
        match &*x.population {
            "write" => Step::Write(x.name.clone(), text),
            "send" => {
                let line = text.replace("<project>", &slashed(&project));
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
    if !sources::correct("mcp.txt", wrong) {
        assert_eq!(count, 0, "requests with another answer");
    }
}
