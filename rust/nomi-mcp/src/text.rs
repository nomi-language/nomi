//! An answer as the text that a model reads.

use serde_json::Value;

/// `value` on lines of its own. An object's entries are in the order of
/// `first`, and then in that of their names. As in Go, no `<`, `>` or `&` is
/// written as itself.
pub fn indented(value: &Value, first: &[&str]) -> String {
    let mut out = String::new();
    write(value, first, "\n", &mut out);
    let escapes = [
        ("<", "\\u003c"),
        (">", "\\u003e"),
        ("&", "\\u0026"),
        ("\u{2028}", "\\u2028"),
        ("\u{2029}", "\\u2029"),
    ];
    // Each is in a string wherever it is.
    let escaped = |out: String, (from, to): (&str, &str)| out.replace(from, to);
    escapes.into_iter().fold(out, escaped)
}

/// `line` ends a line and indents the next as `value` is.
fn write(value: &Value, first: &[&str], line: &str, out: &mut String) {
    let inner = format!("{line}  ");
    match value {
        Value::Array(all) if !all.is_empty() => {
            for (at, x) in all.iter().enumerate() {
                *out += if at == 0 { "[" } else { "," };
                *out += &inner;
                write(x, first, &inner, out);
            }
            *out += line;
            out.push(']');
        }
        Value::Object(all) if !all.is_empty() => {
            let place = |name: &str| first.iter().position(|x| *x == name);
            let mut entries: Vec<(&String, &Value)> = all.iter().collect();
            entries.sort_by_key(|x| (place(x.0).unwrap_or(first.len()), x.0));
            for (at, (name, x)) in entries.into_iter().enumerate() {
                *out += if at == 0 { "{" } else { "," };
                *out += &format!("{inner}{}: ", Value::from(name.as_str()));
                write(x, first, &inner, out);
            }
            *out += line;
            out.push('}');
        }
        x => *out += &x.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_answer_on_its_lines() {
        let value = json!({"b": [1, {"a": "x < y", "name": null}], "a": {}, "c": []});
        assert_eq!(
            indented(&value, &["name"]),
            "{\n  \"a\": {},\n  \"b\": [\n    1,\n    {\n      \"name\": null,\n      \
             \"a\": \"x \\u003c y\"\n    }\n  ],\n  \"c\": []\n}"
        );
    }
}
