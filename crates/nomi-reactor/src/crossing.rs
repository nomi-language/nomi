//! What the module imports beside WASI: `nomi.host_call`, by which its host
//! answers the program's own `host fn`s.
//!
//! The host gets the function's key and the JSON array of its arguments. It
//! writes `{"ok": value}` or `{"error": "message"}` in memory from
//! `nomi_alloc`, and answers where that is as `nomi_call` does. A host that
//! answers no function may supply one that answers 0.

use std::collections::BTreeMap;

use nomi_text::quote::quote;
use serde_json::value::RawValue;

use crate::memory;

#[cfg(target_family = "wasm")]
#[link(wasm_import_module = "nomi")]
unsafe extern "C" {
    safe fn host_call(key_at: u32, key_length: i32, args_at: u32, args_length: i32) -> u64;
}

/// This crate is built for this machine too, where it has no host.
#[cfg(not(target_family = "wasm"))]
fn host_call(_: u32, _: i32, _: u32, _: i32) -> u64 {
    0
}

/// The host's answer to a call of its function `key`, as `Options::answers` of
/// nomi-embed wants it: the text of a value in JSON, or why the call fails.
pub fn call(key: &str, args: &str) -> Result<String, String> {
    let could_not = |why: &str| format!("host function `{key}` could not be called: {why}");
    let lengths = (i32::try_from(key.len()), i32::try_from(args.len()));
    let (Ok(key_length), Ok(args_length)) = lengths else {
        return Err(could_not("its arguments are over 2 GiB"));
    };
    let [key_at, args_at] = [key, args].map(|x| memory::hold(x.as_bytes().to_vec()));
    let packed = host_call(key_at, key_length, args_at, args_length);
    memory::free(key_at);
    memory::free(args_at);
    let (at, length) = ((packed >> 32) as u32, packed as u32);
    let answer = i32::try_from(length)
        .ok()
        .filter(|_| packed != 0)
        .and_then(|length| memory::read(at, length));
    memory::free(at);
    let answer = answer.ok_or_else(|| {
        could_not("the runner's nomi.host_call answered no buffer from nomi_alloc")
    })?;
    read(key, &String::from_utf8_lossy(&answer))
}

/// What `answer` says.
fn read(key: &str, answer: &str) -> Result<String, String> {
    let given: Option<BTreeMap<String, Box<RawValue>>> = serde_json::from_str(answer).ok();
    let given = given.unwrap_or_default();
    let error = given.get("error").map(|x| serde_json::from_str(x.get()));
    match (error, given.get("ok")) {
        (Some(Ok(why)), _) => Err(why),
        (None, Some(value)) if given.len() == 1 => Ok(value.get().to_owned()),
        _ => {
            const MOST: usize = 200;
            let shown = match answer.len() > MOST {
                true => format!("{}...", &answer[..answer.floor_char_boundary(MOST)]),
                false => answer.to_owned(),
            };
            let shown = quote(shown.as_bytes());
            Err(format!("host function `{key}` answered {shown}, which is neither {{\"ok\": <result>}} nor {{\"error\": \"<message>\"}}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_a_value_or_an_error() {
        let read = |answer| read("greet", answer);
        // A number keeps the digits that the host wrote.
        let value = r#"{"n": 12345678901234567890123, "s": "é"}"#;
        let answer = format!("{{\"ok\": {value}}}");
        assert_eq!(read(&answer), Ok(value.into()));
        assert_eq!(read(r#"{"ok":null}"#), Ok("null".into()));
        assert_eq!(read(r#"{"error":"no \"one\""}"#), Err("no \"one\"".into()));
        for wrong in [
            "",
            "null",
            "[]",
            "{}",
            r#"{"ok":1,"more":2}"#,
            r#"{"error":1}"#,
        ] {
            let shown = quote(wrong.as_bytes());
            assert_eq!(read(wrong), Err(format!("host function `greet` answered {shown}, which is neither {{\"ok\": <result>}} nor {{\"error\": \"<message>\"}}")));
        }
        let why = read(&"é".repeat(150)).unwrap_err();
        assert!(
            why.contains(&format!("\"{}...\"", "é".repeat(100))),
            "{why}"
        );
    }
}
