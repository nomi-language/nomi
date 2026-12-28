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
