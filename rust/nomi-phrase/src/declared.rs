//! What a compiler makes of a `phrase` and of a `noun`: the table a program
//! carries, with the texts of its catalogs (internal/analysis,
//! phrase_expand.go and noun_expand.go).
//!
//! A text that does not read is left out. Saying so is the check's.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{Catalog, Entry};
use nomi_locale::{locale_fallbacks, Data};

use crate::check::{check, Language};
use crate::entry::{self, agreement, Origin, ReadNoun, GENDER};
use crate::message::{Message, Operand, Part};
use crate::problem::Problem;
use crate::table::{NounForms, NounTable, Param, PhraseTable, Signature};

/// A declaration, and the catalogs of its file by locale.
pub struct Declared<'a> {
    /// Its file's name and its own, `shop.cart_items`.
    pub qualified: &'a str,
    /// The locale its text is in.
    pub source: &'a str,
    pub text: &'a str,
    pub catalogs: Vec<(&'a str, &'a Catalog)>,
    /// The locales of them that may be left without a translation.
    pub partial: Vec<&'a str>,
}

/// A noun and a phrase that do not fit, which is said in a catalog of one of
/// the two.
pub struct Disagreement {
    /// The noun, by its place, when it lacks a form. The phrase lacks an arm
    /// otherwise.
    pub noun: Option<usize>,
    /// The locale of the catalog.
    pub locale: String,
    pub problem: Problem,
}

/// How the texts of a phrase use one of its parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Use {
    /// The functions they write it or choose by it with.
    pub functions: BTreeSet<String>,
    /// Whether one writes it with no function.
    pub bare: bool,
}

/// What a locale's catalog has for a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Translation<'a> {
    /// A phrase's text, or a noun's gender and its form in each case, each by
    /// its key.
    Current(Vec<(&'a str, &'a str)>),
    /// Its entry was translated from another text than there is now.
    Stale,
    /// Its entry does not say which text it was translated from.
    Unrecorded,
    /// Its entry is of a phrase, and has no text.
    NoText,
    /// There is no entry.
    Missing,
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
        source.is_some_and(|x| Message::same(&x.text, self.text))
    }

    /// Whether `locale` has a translation of the text there is now.
    pub fn is_translated(&self, locale: &str, noun: bool) -> bool {
        matches!(self.translation(locale, noun), Translation::Current(_))
    }

    /// What `locale` has for it.
    pub fn translation(&self, locale: &str, noun: bool) -> Translation<'_> {
        let Some((_, entry)) = self.entries().find(|x| x.0 == locale) else {
            return Translation::Missing;
        };
        if !noun && entry.text.is_none() {
            return Translation::NoText;
        }
        if entry.source.is_none() {
            return Translation::Unrecorded;
        }
        if !self.is_current(entry) {
            return Translation::Stale;
        }
        let text = entry.text.iter().filter(|_| !noun);
        let text = text.map(|x| ("text", &*x.text));
        let forms = entry.fields.iter().filter(|_| noun);
        let forms = forms.map(|(key, x)| (&**key, &*x.text));
        Translation::Current(text.chain(forms).collect())
    }

    fn name(&self) -> &str {
        crate::table::declared(self.qualified)
    }

    fn signature(&self, params: Option<&[Param]>) -> Signature {
        match params {
            Some(params) => Signature {
                name: self.name().to_string(),
                params: params.to_vec(),
            },
            None => Signature::of_noun(self.name()),
        }
    }

    /// What is wrong with its own text. A noun has no `params`.
    pub fn check_text(&self, data: &Data, params: Option<&[Param]>) -> Vec<Problem> {
        let found = match Message::read(self.text) {
            Ok(message) => {
                let language = Language::of(data, self.source);
                check(
                    &message,
                    &self.signature(params),
                    &language,
                    params.is_some(),
                )
            }
            Err(problem) => vec![problem],
        };
        let found = found.into_iter();
        found.map(|x| x.in_locale(self.source)).collect()
    }

    /// What is wrong with its entry in the catalog of `locale`, when there is
    /// one.
    pub fn check_entry(&self, data: &Data, params: Option<&[Param]>, locale: &str) -> Vec<Problem> {
        let mut entries = self.entries();
        let Some((_, entry)) = entries.find(|x| x.0 == locale) else {
            return Vec::new();
        };
        let of = Origin {
            name: self.name(),
            text: self.text,
            locale: self.source,
        };
        let partial = self.partial.contains(&locale);
        let language = Language::of(data, locale);
        let found = match params {
            Some(_) => entry::phrase(entry, &of, &self.signature(params), &language, partial),
            None => entry::noun(entry, &of, &language, partial),
        };
        let found = found.into_iter();
        found.map(|x| x.in_locale(locale)).collect()
    }

    /// The entry a noun is read from in a locale: its own there, or that of
    /// the nearest locale above it which has to have one. It has to be
    /// current.
    fn read_in(&self, chain: &[String]) -> Option<(&str, &Entry)> {
        let above = chain.iter().take_while(|x| *x != self.source).enumerate();
        let mut above = above.filter(|(i, x)| *i == 0 || !self.partial.contains(&x.as_str()));
        above.find_map(|(_, tag)| self.entries().find(|x| x.0 == tag && self.is_current(x.1)))
    }

    /// Holds the translations of a phrase to every noun of its program.
    pub fn disagreements(
        &self,
        data: &Data,
        params: &[Param],
        nouns: &[Declared],
    ) -> Vec<Disagreement> {
        let signature = self.signature(Some(params));
        let mut out = Vec::new();
        for (locale, entry) in self.entries().filter(|x| self.is_current(x.1)) {
            let Some(text) = &entry.text else {
                continue;
            };
            let Ok(message) = Message::read(&text.text) else {
                continue;
            };
            let chain = locale_fallbacks(data, locale);
            let nouns = nouns.iter().enumerate();
            let read = nouns.filter_map(|(i, x)| Some((i, x, x.read_in(&chain)?)));
            let read: Vec<_> = read.collect();
            let forms = read.iter().map(|(_, noun, (_, entry))| ReadNoun {
                name: noun.qualified,
                gender: entry.field(GENDER).map_or("", |x| &x.text),
                forms: entry.fields.iter().map(|x| x.0.as_str()).collect(),
            });
            let forms: Vec<ReadNoun> = forms.collect();
            let language = Language::of(data, locale);
            for found in agreement(&message, &signature, &language, &forms) {
                let (noun, catalog, mut problem) = match found {
                    entry::Disagreement::Form(i, mut problem) => {
                        let (at, _, (tag, entry)) = &read[i];
                        problem.span = entry.span;
                        (Some(*at), *tag, problem)
                    }
                    entry::Disagreement::Arm(_, mut problem) => {
                        problem.span = text.placed(problem.span);
                        (None, locale, problem)
                    }
                };
                problem = problem.in_locale(locale);
                out.push(Disagreement {
                    noun,
                    locale: catalog.to_string(),
                    problem,
                });
            }
        }
        out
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
            let message = entry.text.as_ref().map(|x| Message::read(&x.text));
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
                if key == GENDER {
                    of.gender.clone_from(&value.text);
                } else if let Some(text) = canonical(&value.text) {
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
            if let Some(Operand::Variable(name)) = x.value.operand.as_deref() {
                of(&from, name, function, false);
                if x.local {
                    from.insert(&x.name, name);
                }
            }
            if function.is_some() {
                annotated.insert(x.name.as_str());
            }
        }
        let variants = message.variants.iter().map(|x| &x.pattern);
        for part in std::iter::once(&message.pattern).chain(variants).flatten() {
            let Part::Expression(x) = part else {
                continue;
            };
            if let Some(Operand::Variable(name)) = x.operand.as_deref() {
                let function = x.function.as_ref().map(|x| &*x.name);
                let bare = function.is_none() && !annotated.contains(name.as_str());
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
            partial: Vec::new(),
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
            partial: Vec::new(),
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
            partial: Vec::new(),
        };
        let phrase = phrase.phrase();
        let n = phrase.uses("n").expect("a use of $n");
        assert!(!n.bare && n.functions.contains("integer"));
        assert!(phrase.uses("m").is_none());
        assert!(phrase.uses("k").is_some_and(|x| x.bare));
    }
}
