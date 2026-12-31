//! Interned names.

use std::sync::Arc;

use crate::table::HashMap;

/// A name: a declaration's, a field's, a parameter's. A type declared inside
/// another's name is one name with its dots, `Json.Error`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(u32);

/// Whether `name` is as a value or a function is named. One `?` may end it.
pub fn is_snake_case(name: &str) -> bool {
    if name == "_" {
        return true;
    }
    let name = name.strip_suffix('?').unwrap_or(name);
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    name.bytes().all(allowed) && name.bytes().any(|b| b.is_ascii_lowercase())
}

/// Whether a name says that nothing reads it: `_` or `_total`.
pub fn is_discard(name: &str) -> bool {
    name.starts_with('_') && !name.starts_with("__")
}

/// Whether `name` is as a type is named.
pub fn is_pascal_case(name: &str) -> bool {
    name.starts_with(|x: char| x.is_ascii_uppercase())
        && name.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(Clone, Default)]
pub struct Names {
    texts: Vec<Arc<str>>,
    index: HashMap<Arc<str>, Name>,
}

impl Names {
    pub fn intern(&mut self, text: &str) -> Name {
        if let Some(&name) = self.index.get(text) {
            return name;
        }
        let name = Name(self.texts.len() as u32);
        let text: Arc<str> = text.into();
        self.texts.push(Arc::clone(&text));
        self.index.insert(text, name);
        name
    }

    /// The name with this text, when any file holds it.
    pub fn find(&self, text: &str) -> Option<Name> {
        self.index.get(text).copied()
    }

    pub fn text(&self, name: Name) -> &str {
        &self.texts[name.0 as usize]
    }

    /// `Owner` and `Member` of `Owner.Member`, split at the last dot.
    pub fn split(&self, name: Name) -> Option<(&str, &str)> {
        self.text(name).rsplit_once('.')
    }
}
