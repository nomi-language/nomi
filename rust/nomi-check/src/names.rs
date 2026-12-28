//! Interned names.

use std::collections::HashMap;
use std::sync::Arc;

/// A name: a declaration's, a field's, a parameter's. A type declared inside
/// another's name is one name with its dots, `Json.Error`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(u32);

#[derive(Default)]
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
