//! The tools that run `nomi check` and `nomi test`, each as a process of its
//! own, and read the records that they write as lines of JSON.

use std::process::{Command, Stdio};

use nomi_project::files::slashed;
use serde_json::{json, Map, Value};

use crate::arguments::Arguments;
use crate::server::Server;

/// What a command wrote: the records of each kind under the kind made plural,
/// and `summary`. With them, its exit status.
struct Ran {
    records: Map<String, Value>,
    status: i32,
}

fn run(server: &Server, args: &[&str]) -> Result<Ran, String> {
    let mut command = Command::new(&server.options.nomi);
    command.args(args).current_dir(&server.options.root);
    // The server's own input is the client's.
    let output = command.stdin(Stdio::null()).output();
    let output = output.map_err(|why| format!("running nomi: {}", nomi_host::words(&why)))?;
    Ok(Ran {
        records: records(&output.stdout)?,
        // A process that a signal ended has no status.
        status: output.status.code().unwrap_or(-1),
    })
}

fn records(out: &[u8]) -> Result<Map<String, Value>, String> {
    let mut all = Map::new();
    let lines = out
        .split(|x| *x == b'\n')
        .filter(|x| !x.trim_ascii().is_empty());
    for line in lines {
        let mut record: Map<String, Value> = serde_json::from_slice(line).map_err(|why| {
            let line = String::from_utf8_lossy(line);
            format!("reading nomi's output: {why}: {line}")
        })?;
        let kind = record.remove("type");
        let kind = kind.as_ref().and_then(Value::as_str).unwrap_or_default();
        if kind == "summary" {
            all.insert("summary".to_string(), record.into());
            continue;
        }
        let list = all.entry(format!("{kind}s")).or_insert_with(|| json!([]));
        if let Value::Array(list) = list {
            list.push(record.into());
        }
    }
    Ok(all)
}

pub fn check(server: &Server, given: &Arguments) -> Result<Value, String> {
    let path = given.text("path")?.unwrap_or_default();
    if path.is_empty() {
        return Err("check needs a path".to_string());
    }
    let mut ran = run(server, &["check", "--format", "json", &path])?;
    ran.records.entry("diagnostics").or_insert(json!([]));
    ran.records.insert("ok".to_string(), json!(ran.status == 0));
    Ok(ran.records.into())
}

pub fn run_tests(server: &Server, given: &Arguments) -> Result<Value, String> {
    let path = given.text("path")?.unwrap_or_default();
    if path.is_empty() {
        return Err("run_tests needs a path".to_string());
    }
    let line = given.number("line")?;
    let at = line.to_string();
    let only: &[&str] = if line > 0 { &["--line", &at] } else { &[] };
    test(server, given, &path, only, given.flag("unchanged")?)
}

pub fn tests_reaching(server: &Server, given: &Arguments) -> Result<Value, String> {
    let file = given.text("file")?.unwrap_or_default();
    let line = given.number("line")?;
    let path = given.text("path")?.filter(|x| !x.is_empty());
    if file.is_empty() || line <= 0 {
        return Err("tests_reaching needs a file and a line".to_string());
    }
    let place = format!("{}:{line}", slashed(&server.path(&file)));
    let path = path.unwrap_or(".".to_string());
    test(server, given, &path, &["--reaching", &place], true)
}

/// Runs the tests at `path` that the flags `only` choose. The ones that a
/// pass stands for are a count, and are listed too when `lists_unchanged`.
fn test(
    server: &Server,
    given: &Arguments,
    path: &str,
    only: &[&str],
    lists_unchanged: bool,
) -> Result<Value, String> {
    let which: &[&str] = match (given.flag("all")?, given.flag("changed")?) {
        (true, true) => return Err("all and changed cannot be used together".to_string()),
        (true, false) => &["--all"],
        (false, true) => &["--changed"],
        (false, false) => &[],
    };
    let args = [&["test", path, "--format", "json"], only, which].concat();
    let Ran {
        mut records,
        status,
    } = run(server, &args)?;
    if records.is_empty() && status != 0 {
        // It said why on stderr, and `nomi check` says it as diagnostics.
        return Err(format!(
            "nomi test failed before running a test (exit {status}); run the check tool on \
             {path} for the reason"
        ));
    }
    let mut tests = match records.remove("tests") {
        Some(Value::Array(tests)) => tests,
        _ => Vec::new(),
    };
    for test in tests.iter_mut().filter_map(Value::as_object_mut) {
        if test.contains_key("decided") {
            // The runner worked out its effects to decide it.
            let effects = test.remove("effects");
            test.insert("pure".to_string(), json!(effects != Some(json!(true))));
        }
    }
    let is_unchanged = |x: &Value| x["decided"] == "unchanged";
    let unchanged = tests.iter().filter(|x| is_unchanged(x)).count();
    if !lists_unchanged {
        tests.retain(|x| !is_unchanged(x));
    }
    records.insert("tests".to_string(), tests.into());
    records.insert("unchanged_tests".to_string(), json!(unchanged));
    if let Some(Value::Object(summary)) = records.get_mut("summary") {
        let count = |name: &str| summary.get(name).and_then(Value::as_i64).unwrap_or(0);
        let ran = count("passed") + count("failed") + count("blocked") - count("unchanged");
        summary.insert("ran".to_string(), json!(ran));
    }
    records.insert("ok".to_string(), json!(status == 0));
    Ok(records.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_by_their_kind() {
        let out = b"{\"type\":\"test\",\"name\":\"a\"}\n\n{\"type\":\"test\",\"name\":\"b\"}\n\
            {\"type\":\"summary\",\"passed\":2}\n";
        let want = json!({"tests": [{"name": "a"}, {"name": "b"}], "summary": {"passed": 2}});
        assert_eq!(records(out).map(Value::from), Ok(want));
        let why = records(b"no\n").unwrap_err();
        assert!(why.starts_with("reading nomi's output: ") && why.ends_with(": no"));
    }
}
