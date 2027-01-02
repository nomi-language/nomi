//! A report as JSON, laid out for a reader.

pub(crate) enum Json {
    Null,
    Bool(bool),
    Count(usize),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(&'static str, Json)>),
}

pub(crate) fn text(x: &str) -> Json {
    Json::Text(x.to_string())
}

pub(crate) fn texts<'t, T: AsRef<str> + 't>(all: impl IntoIterator<Item = &'t T>) -> Json {
    Json::List(all.into_iter().map(|x| text(x.as_ref())).collect())
}

impl Json {
    /// It on lines of its own.
    pub fn document(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, "\n");
        out + "\n"
    }

    /// `line` ends a line and indents the next as this value is.
    fn write(&self, out: &mut String, line: &str) {
        let inner = format!("{line}  ");
        match self {
            Json::Null => *out += "null",
            Json::Bool(x) => *out += &x.to_string(),
            Json::Count(x) => *out += &x.to_string(),
            Json::Text(x) => quoted(x, out),
            Json::List(all) if all.is_empty() => *out += "[]",
            Json::Object(all) if all.is_empty() => *out += "{}",
            Json::List(all) => {
                for (at, x) in all.iter().enumerate() {
                    *out += if at == 0 { "[" } else { "," };
                    *out += &inner;
                    x.write(out, &inner);
                }
                *out += line;
                out.push(']');
            }
            Json::Object(all) => {
                for (at, (name, x)) in all.iter().enumerate() {
                    *out += if at == 0 { "{" } else { "," };
                    *out += &inner;
                    quoted(name, out);
                    *out += ": ";
                    x.write(out, &inner);
                }
                *out += line;
                out.push('}');
            }
        }
    }
}

fn quoted(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => *out += "\\n",
            '\r' => *out += "\\r",
            '\t' => *out += "\\t",
            '\u{8}' => *out += "\\b",
            '\u{c}' => *out += "\\f",
            c if c < ' ' || matches!(c, '\u{2028}' | '\u{2029}') => {
                *out += &format!("\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
