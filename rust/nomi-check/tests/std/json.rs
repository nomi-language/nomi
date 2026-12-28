//! Values written as Go's exporter writes them.

/// A string in quotes.
pub fn text(x: &str) -> String {
    let mut out = String::from("\"");
    for c in x.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn list(items: impl IntoIterator<Item = String>) -> String {
    let items: Vec<String> = items.into_iter().collect();
    format!("[{}]", items.join(","))
}

/// An object whose fields are written in the order they are added.
#[derive(Default)]
pub struct Object {
    fields: Vec<String>,
}

impl Object {
    pub fn put(&mut self, name: &str, value: impl AsRef<str>) -> &mut Self {
        self.fields
            .push(format!("{}:{}", text(name), value.as_ref()));
        self
    }

    pub fn put_text(&mut self, name: &str, value: &str) -> &mut Self {
        self.put(name, text(value))
    }

    /// Go's exporter leaves out a field that is false.
    pub fn put_true(&mut self, name: &str, value: bool) -> &mut Self {
        if value {
            self.put(name, "true");
        }
        self
    }

    /// Go's exporter leaves out a list that is nil.
    pub fn put_list(&mut self, name: &str, items: Vec<String>) -> &mut Self {
        if !items.is_empty() {
            self.put(name, list(items));
        }
        self
    }

    pub fn done(&self) -> String {
        format!("{{{}}}", self.fields.join(","))
    }
}

/// A value read from a row Go wrote.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// A number, `true`, `false` or `null`, as it is written.
    Plain(String),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn read(text: &str) -> Json {
        let mut at = text.chars().peekable();
        value(&mut at)
    }

    pub fn get(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|x| x.0 == name).map(|x| &x.1),
            _ => None,
        }
    }

    /// The text, or the plain value's own, that `name` holds. Go leaves out a
    /// field that is empty or 0.
    pub fn text(&self, name: &str) -> &str {
        self.get(name).map_or("", Json::own_text)
    }

    pub fn own_text(&self) -> &str {
        match self {
            Json::Plain(x) | Json::Text(x) => x,
            _ => "",
        }
    }

    pub fn items(&self, name: &str) -> &[Json] {
        match self.get(name) {
            Some(Json::List(items)) => items,
            _ => &[],
        }
    }
}

type Chars<'t> = std::iter::Peekable<std::str::Chars<'t>>;

fn skip(at: &mut Chars<'_>) {
    while at
        .next_if(|x| x.is_whitespace() || matches!(x, ',' | ':'))
        .is_some()
    {}
}

fn value(at: &mut Chars<'_>) -> Json {
    skip(at);
    match at.peek() {
        Some('"') => Json::Text(string(at)),
        Some('[') => {
            at.next();
            let mut items = Vec::new();
            while !ends(at, ']') {
                items.push(value(at));
            }
            Json::List(items)
        }
        Some('{') => {
            at.next();
            let mut fields = Vec::new();
            while !ends(at, '}') {
                let name = string(at);
                fields.push((name, value(at)));
            }
            Json::Object(fields)
        }
        _ => {
            let mut out = String::new();
            while let Some(x) = at.next_if(|x| x.is_alphanumeric() || "+-.".contains(*x)) {
                out.push(x);
            }
            assert!(!out.is_empty(), "no JSON at {:?}", at.peek());
            Json::Plain(out)
        }
    }
}

fn ends(at: &mut Chars<'_>, end: char) -> bool {
    skip(at);
    at.next_if_eq(&end).is_some()
}

fn string(at: &mut Chars<'_>) -> String {
    let mut out = String::new();
    at.next();
    while let Some(x) = at.next() {
        match x {
            '"' => break,
            '\\' => match at.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('u') => {
                    let code: String = at.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&code, 16).ok();
                    out.push(code.and_then(char::from_u32).unwrap_or('\u{fffd}'));
                }
                Some(x) => out.push(x),
                None => break,
            },
            x => out.push(x),
        }
    }
    out
}
