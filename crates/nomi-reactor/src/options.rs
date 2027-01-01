//! The options that a host gives a load or a call, one JSON object.

use std::time::Duration;

use nomi_text::quote::quote;
use serde_json::Value;

pub const STD: &str = "std";
pub const HOST: &str = "host";
pub const HOST_CALLS: &str = "host_calls";
pub const TIMEOUT: &str = "timeout_ms";

/// Each option, with one of what it can be.
const EXAMPLES: [(&str, &str); 4] = [
    (STD, r#"["std::io"]"#),
    (HOST, r#"["lookup"]"#),
    (HOST_CALLS, r#"["lookup"]"#),
    (TIMEOUT, "500"),
];

/// What was given. None is what was not.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub std: Option<Vec<String>>,
    pub host: Option<Vec<String>>,
    pub host_calls: Option<Vec<String>>,
    pub timeout: Option<Duration>,
}

impl Options {
    /// Reads what `export` was given in `data`, which may have the options
    /// `takes`. No data is no options.
    pub fn read(export: &str, data: &[u8], takes: &[&str]) -> Result<Options, String> {
        let mut out = Options::default();
        if data.trim_ascii().is_empty() {
            return Ok(out);
        }
        let Ok(Value::Object(given)) = serde_json::from_slice(data) else {
            let example = takes.iter().filter_map(|x| {
                let (name, one) = EXAMPLES.iter().find(|y| y.0 == *x)?;
                Some(format!("\"{name}\": {one}"))
            });
            let example = example.collect::<Vec<_>>().join(", ");
            return Err(format!(
                "{export}: the options must be one JSON object, such as {{{example}}}"
            ));
        };
        let mut given: Vec<_> = given.into_iter().collect();
        given.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, value) in given {
            let said = quote(name.as_bytes());
            let wrong = |why: String| Err(format!("{export}: {said} {why}"));
            match &*name {
                _ if !takes.contains(&&*name) => {
                    let all = listed(takes);
                    return Err(format!(
                        "{export} has no option {said}; its options are {all}"
                    ));
                }
                STD => {
                    let Some(names) = texts(&value) else {
                        return wrong(r#"must be an array of std names, such as ["std::io"]; [] allows nothing"#.into());
                    };
                    if let Some((name, key)) = keys_in(&names) {
                        let key = quote(key.as_bytes());
                        return wrong(format!("holds std names, and {name} is a host function; list its key, {key}, in \"host\""));
                    }
                    out.std = Some(names);
                }
                HOST | HOST_CALLS => {
                    let Some(names) = texts(&value) else {
                        let does = if name == HOST { "allows" } else { "answers" };
                        return wrong(format!(
                            r#"must be an array of host function keys, such as ["lookup"]; [] {does} none"#
                        ));
                    };
                    if let Some((name, key)) = keys_in(&names) {
                        let (name, key) = (quote(name.as_bytes()), quote(key.as_bytes()));
                        return wrong(format!(
                            "lists keys as a host table registers them: write {key}, not {name}"
                        ));
                    }
                    let to = if name == HOST {
                        &mut out.host
                    } else {
                        &mut out.host_calls
                    };
                    *to = Some(names);
                }
                _ => {
                    let most = i64::MAX as u64 / 1_000_000;
                    let ms = value.as_u64().filter(|x| (1..=most).contains(x));
                    let Some(ms) = ms else {
                        return wrong(format!("must be a whole number of milliseconds above 0, such as 500, not {value}"));
                    };
                    out.timeout = Some(Duration::from_millis(ms));
                }
            }
        }
        Ok(out)
    }

    pub fn is_empty(&self) -> bool {
        *self == Options::default()
    }
}

fn texts(value: &Value) -> Option<Vec<String>> {
    let all = value.as_array()?.iter();
    all.map(|x| Some(x.as_str()?.to_string())).collect()
}

/// The first of `names` that is written as the name of an effect, with its key.
fn keys_in(names: &[String]) -> Option<(&str, &str)> {
    names
        .iter()
        .find_map(|x| Some((&**x, x.strip_prefix("host:")?)))
}

/// `"a", "b" and "c"`.
fn listed(names: &[&str]) -> String {
    let names: Vec<_> = names.iter().map(|x| format!("\"{x}\"")).collect();
    match &names[..] {
        [more @ .., last] if !more.is_empty() => format!("{} and {last}", more.join(", ")),
        names => names.concat(),
    }
}
