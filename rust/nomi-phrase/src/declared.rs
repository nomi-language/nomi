//! What a compiler makes of a `phrase` and of a `noun`: the table a program
//! carries, with the texts of its catalogs (internal/analysis,
//! phrase_expand.go and noun_expand.go).
//!
//! A text that does not read is left out. Saying so is the check's.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{Catalog, Entry};
use crate::message::{Message, Operand, Part};
use crate::table::{NounForms, NounTable, Param, PhraseTable, Signature};

/// A declaration, and the catalogs of its file by locale.
pub struct Declared<'a> {
    /// Its file's name and its own, `shop.cart_items`.
    pub qualified: &'a str,
    /// The locale its text is in.
    pub source: &'a str,
    pub text: &'a str,
    pub catalogs: Vec<(&'a str, &'a Catalog)>,
}

/// How the texts of a phrase use one of its parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Use {
    /// The functions they write it or choose by it with.
    pub functions: BTreeSet<String>,
    /// Whether one writes it with no function.
    pub bare: bool,
}

/// A phrase's texts, before the types of its parameters are said.
pub struct Phrase {
    name: String,
    source: String,
    texts: BTreeMap<String, String>,
    uses: BTreeMap<String, Use>,
}

impl Declared<'_> {
    fn entries(&self) -> impl Iterator<Item = (&str, &Entry)> {
        let name = crate::table::declared(self.qualified);
        let catalogs = self.catalogs.iter();
        catalogs.filter_map(move |(locale, x)| Some((*locale, x.entry(name)?)))
    }

    /// Whether an entry was translated from the text there is now.
    fn is_current(&self, entry: &Entry) -> bool {
        let source = entry.source.as_ref();
        source.is_some_and(|x| Message::same(x, self.text))
    }

    pub fn phrase(&self) -> Phrase {
        let mut out = Phrase {
            name: self.qualified.to_string(),
            source: self.source.to_string(),
            texts: BTreeMap::new(),
            uses: BTreeMap::new(),
        };
        if let Ok(message) = Message::read(self.text) {
            out.used_by(&message);
            out.texts
                .insert(self.source.to_string(), message.to_string());
        }
        for (locale, entry) in self.entries() {
            let message = entry.text.as_ref().map(|x| Message::read(x));
            let Some(Ok(message)) = message else {
                continue;
            };
            out.used_by(&message);
            if self.is_current(entry) {
                out.texts.insert(locale.to_string(), message.to_string());
            }
        }
        out
    }

    /// The table of a noun.
    pub fn noun(&self) -> String {
        let canonical = |text: &str| Some(Message::read(text).ok()?.to_string());
        let mut nouns = BTreeMap::new();
        if let Some(text) = canonical(self.text) {
            let forms = NounForms {
                gender: String::new(),
                forms: [("nominative".to_string(), text)].into(),
            };
            nouns.insert(self.source.to_string(), forms);
        }
        for (locale, entry) in self.entries().filter(|x| self.is_current(x.1)) {
            let mut of = NounForms::default();
            for (key, value) in &entry.fields {
                if key == "gender" {
                    of.gender = value.clone();
                } else if let Some(text) = canonical(value) {
                    of.forms.insert(key.clone(), text);
                }
            }
            nouns.insert(locale.to_string(), of);
        }
        let table = NounTable {
            name: self.qualified.to_string(),
            source: self.source.to_string(),
            nouns,
        };
        table.write()
    }
}

impl Phrase {
    /// How the texts use the parameter `name`. None when none does.
    pub fn uses(&self, name: &str) -> Option<&Use> {
        self.uses.get(name)
    }

    /// The table, for parameters of these types.
    pub fn table(self, params: Vec<Param>) -> String {
        let table = PhraseTable {
            signature: Signature {
                name: String::new(),
                params,
            },
            name: self.name,
            source: self.source,
            texts: self.texts,
        };
        table.write()
    }

    /// Adds how `message` uses each variable that is not a `.local` of its
    /// own. One of those is used as what it is declared from.
    fn used_by(&mut self, message: &Message) {
        let mut from: BTreeMap<&str, &str> = BTreeMap::new();
        let mut annotated = BTreeSet::new();
        let mut uses: BTreeMap<String, Use> = BTreeMap::new();
        let mut of = |from: &BTreeMap<&str, &str>, name: &str, function: Option<&str>, bare| {
            let mut name = name;
            let mut left = from.len();
            while let Some(next) = from.get(name).filter(|_| left > 0) {
                name = next;
                left -= 1;
            }
            let found = uses.entry(name.to_string()).or_default();
            found.functions.extend(function.map(str::to_string));
            found.bare |= bare;
        };
        for x in &message.declarations {
            let function = x.value.function.as_ref().map(|x| &*x.name);
            if let Some(Operand::Variable(name)) = &x.value.operand {
                of(&from, name, function, false);
                if x.local {
                    from.insert(&x.name, name);
                }
            }
            if function.is_some() {
                annotated.insert(&*x.name);
            }
        }
        let variants = message.variants.iter().map(|x| &x.pattern);
        for part in std::iter::once(&message.pattern).chain(variants).flatten() {
            let Part::Expression(x) = part else {
                continue;
            };
            if let Some(Operand::Variable(name)) = &x.operand {
                let function = x.function.as_ref().map(|x| &*x.name);
                let bare = function.is_none() && !annotated.contains(&**name);
                of(&from, name, function, bare);
            }
        }
        for name in &message.selectors {
            of(&from, name, None, false);
        }
        uses.retain(|x, _| !from.contains_key(&**x));
        for (name, more) in uses {
            let all = self.uses.entry(name).or_default();
            all.functions.extend(more.functions);
            all.bare |= more.bare;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Kind;

    #[test]
    fn a_table_holds_the_current_translations() {
        let catalog = Catalog::read(
            "[hi]\nsource = 'Hi { $who }'\ntext = 'Hallo {$who :string}'\n\
             [stale]\nsource = 'x'\ntext = 'y'\n",
        );
        let of = |name, text| Declared {
            qualified: name,
            source: "en",
            text,
            catalogs: vec![("de", &catalog)],
        };
        let phrase = of("a.hi", "Hi {$who}").phrase();
        let used = phrase.uses("who").expect("a use");
        assert!(used.bare && used.functions.contains("string"));
        let who = Param {
            name: "who".into(),
            kind: Kind::String,
            type_name: "String".into(),
            variants: Vec::new(),
            localize: true,
        };
        assert_eq!(
            phrase.table(vec![who]),
            r#"{"name":"a.hi","params":[{"name":"who","kind":4,"type":"String","localize":true}],"source":"en","texts":{"de":"Hallo {$who :string}","en":"Hi {$who}"}}"#
        );
        assert_eq!(
            of("a.stale", "z").phrase().table(Vec::new()),
            r#"{"name":"a.stale","params":[],"source":"en","texts":{"en":"z"}}"#
        );
    }

    #[test]
    fn a_noun_has_a_gender_and_forms() {
        let catalog =
            Catalog::read("[book]\nsource = 'book'\ngender = 'neuter'\nnominative = 'Buch'\n");
        let noun = Declared {
            qualified: "a.book",
            source: "en",
            text: "book",
            catalogs: vec![("de", &catalog)],
        };
        assert_eq!(
            noun.noun(),
            r#"{"name":"a.book","source":"en","genders":{"de":"neuter"},"forms":{"de":{"nominative":"Buch"},"en":{"nominative":"book"}}}"#
        );
    }

    #[test]
    fn a_use_goes_through_a_local() {
        let text = ".local $m = {$n :integer} .match $m one {{{$m}}} * {{{$k}}}";
        let phrase = Declared {
            qualified: "a.b",
            source: "en",
            text,
            catalogs: Vec::new(),
        };
        let phrase = phrase.phrase();
        let n = phrase.uses("n").expect("a use of $n");
        assert!(!n.bare && n.functions.contains("integer"));
        assert!(phrase.uses("m").is_none());
        assert!(phrase.uses("k").is_some_and(|x| x.bare));
    }
}
