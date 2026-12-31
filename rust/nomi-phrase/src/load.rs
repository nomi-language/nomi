//! Loading a catalog while a program runs (internal/stdphraseformat, load.go,
//! and internal/catalogcheck).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use nomi_locale::{listed, locale_fallbacks, Data};

use crate::catalog::{Catalog, Entry};
use crate::check::{Language, NOMINATIVE};
use crate::entry::{self, agreement, Disagreement, Origin, ReadNoun, GENDER};
use crate::message::Message;
use crate::problem::{join, Problem};
use crate::table::{declared, NounForms, NounTable, PhraseTable, Translations};

/// The phrases and nouns a program carries, by qualified name.
#[derive(Default)]
pub struct Tables {
    phrases: BTreeMap<String, PhraseTable>,
    nouns: BTreeMap<String, NounTable>,
    /// The locale of the declarations, which every table has. "" is a program
    /// without tables.
    source: String,
}

impl Tables {
    /// Reads a program's tables: the texts that its functions pass to std's
    /// `compiled` and `compiled_noun`. One that does not read is left out.
    pub fn read<S: AsRef<str>>(phrases: &[S], nouns: &[S]) -> Tables {
        let mut tables = Tables::default();
        for table in phrases.iter().filter_map(|t| PhraseTable::read(t.as_ref())) {
            tables.source.clone_from(&table.source);
            tables.phrases.insert(table.name.clone(), table);
        }
        for table in nouns.iter().filter_map(|t| NounTable::read(t.as_ref())) {
            tables.source.clone_from(&table.source);
            tables.nouns.insert(table.name.clone(), table);
        }
        tables
    }

    /// Why a table of a catalog that is named by no file names nothing.
    fn unqualified(&self, name: &str) -> String {
        let names = self.phrases.keys().chain(self.nouns.keys());
        let named = names.filter(|qualified| declared(qualified) == name);
        let named: Vec<String> = named.map(|qualified| format!("[{qualified}]")).collect();
        let has = match named[..] {
            [] => String::new(),
            _ => format!("; the program has {}", join(&named, "or")),
        };
        format!("`{name}` names no file: a catalog loaded while the program runs names each phrase and noun by its file, `[file.{name}]`{has}")
    }
}

/// The entries refused, each by the name the catalog gives it, "" for what is
/// wrong outside any, and why.
#[derive(Default)]
struct Rejections {
    all: Vec<(String, String)>,
    keys: BTreeSet<String>,
}

impl Rejections {
    /// Refuses an entry. Its first reason is the one kept.
    fn add(&mut self, key: &str, why: String) {
        if key.is_empty() || self.keys.insert(key.to_string()) {
            self.all.push((key.to_string(), why));
        }
    }
}

/// `Catalog.load`: the entries of the catalog `text` that are right for
/// `locale`, encoded as `format_raw` reads them, and then the name of each one
/// refused, followed by the reason.
///
/// An entry is held to what the compiler holds one to, with a `source` that is
/// the declaration's current text. The nouns and the phrases accepted then
/// have to agree with the program's in that locale.
pub fn load_raw(data: &Data, tables: &Tables, text: &str, locale: &str) -> Vec<String> {
    let catalog = Catalog::of_program(text);
    let mut rejected = Rejections::default();
    for problem in &catalog.problems {
        // It is of the entry it is in or after.
        let mut entries = catalog.entries.iter().rev();
        let of = entries.find(|entry| entry.span.start <= problem.span.start);
        let key = of.map_or("", |entry| &entry.name);
        rejected.add(key, problem.message.clone());
    }
    let unlisted = listed(data).is_some_and(|tags| !tags.iter().any(|tag| tag == locale));
    let source = match tables.source.as_str() {
        "" => "en",
        source => source,
    };
    let whole = if locale == source {
        Some(format!(
            "{locale} is the source locale, whose text is in the `phrase` declarations"
        ))
    } else if unlisted {
        Some(format!("{locale} is not a locale `[i18n]` lists; a catalog loaded while the program runs translates only the locales it was built with"))
    } else {
        None
    };
    let language = Language::of(data, locale);
    let mut accepted = Translations {
        locale: locale.to_string(),
        ..Translations::default()
    };
    for entry in &catalog.entries {
        if rejected.keys.contains(&entry.name) {
            continue;
        }
        let name = &entry.name;
        let checked = if let Some(why) = &whole {
            Err(why.clone())
        } else if !name.contains('.') {
            Err(tables.unqualified(name))
        } else if let Some(table) = tables.phrases.get(name) {
            phrase(entry, table, &language).map(|text| {
                accepted.phrases.insert(name.clone(), text);
            })
        } else if let Some(table) = tables.nouns.get(name) {
            noun(entry, table, &language).map(|forms| {
                accepted.nouns.insert(name.clone(), forms);
            })
        } else {
            Err(format!("`{name}` is not a phrase or noun the program uses"))
        };
        if let Err(why) = checked {
            rejected.add(name, why);
        }
    }
    agree(data, tables, &language, &mut accepted, &mut rejected);
    let mut out = vec![accepted.write()];
    out.extend(rejected.all.into_iter().flat_map(|(key, why)| [key, why]));
    out
}

/// Refuses an entry for the first thing wrong with it.
fn right(problems: Vec<Problem>) -> Result<(), String> {
    let first = problems.into_iter().next();
    first.map_or(Ok(()), |problem| Err(problem.message))
}

/// A text as it is kept.
fn kept(text: &str) -> Result<String, String> {
    let message = Message::read(text).map_err(|problem| problem.message)?;
    Ok(message.to_string())
}

/// Checks a phrase's entry, and answers its text.
fn phrase(entry: &Entry, table: &PhraseTable, language: &Language) -> Result<String, String> {
    let of = Origin {
        name: &table.signature.name,
        text: table.texts.get(&table.source).map_or("", String::as_str),
        locale: &table.source,
    };
    right(entry::phrase(entry, &of, &table.signature, language, false))?;
    kept(entry.text.as_ref().map_or("", |x| &x.text))
}

/// Checks a noun's entry, and answers its gender and forms.
fn noun(entry: &Entry, table: &NounTable, language: &Language) -> Result<NounForms, String> {
    let of_source = table.nouns.get(&table.source);
    let current = of_source.and_then(|noun| noun.forms.get(NOMINATIVE));
    let of = Origin {
        name: declared(&table.name),
        text: current.map_or("", String::as_str),
        locale: &table.source,
    };
    right(entry::noun(entry, &of, language, false))?;
    let mut out = NounForms::default();
    for (key, value) in &entry.fields {
        if key == GENDER {
            out.gender.clone_from(&value.text);
        } else {
            out.forms.insert(key.clone(), kept(&value.text)?);
        }
    }
    Ok(out)
}

/// Holds the accepted entries to the rest of the program: a noun has every
/// form that a phrase asks for, and a selector on a noun's gender an arm for
/// each gender a noun has. An entry that breaks this is taken out. The
/// program's own text then stands in its place, which may break another, so
/// the check is made again until it finds nothing.
fn agree(
    data: &Data,
    tables: &Tables,
    language: &Language,
    accepted: &mut Translations,
    rejected: &mut Rejections,
) {
    if tables.nouns.is_empty() {
        return;
    }
    let chain = locale_fallbacks(data, &accepted.locale);
    loop {
        let nouns = tables.nouns.iter().filter_map(|(name, table)| {
            let loaded = accepted.nouns.get(name).map(Cow::Borrowed);
            let is_loaded = loaded.is_some();
            let mut nearest = chain.iter().take_while(|tag| **tag != table.source);
            let forms = loaded.or_else(|| nearest.find_map(|tag| table.forms(data, tag)))?;
            Some(((name, forms), is_loaded))
        });
        let (nouns, given): (Vec<(&String, Cow<NounForms>)>, Vec<bool>) = nouns.unzip();
        let read = nouns.iter().map(|(name, forms)| ReadNoun {
            name,
            gender: &forms.gender,
            forms: forms.forms.keys().map(String::as_str).collect(),
        });
        let nouns: Vec<ReadNoun> = read.collect();
        let mut out = Vec::new();
        for (name, table) in &tables.phrases {
            let loaded = accepted.phrases.get(name);
            let text = loaded.map(|text| Cow::Borrowed(text.as_str()));
            let text = text.or_else(|| table.text(data, &accepted.locale));
            let Some(Ok(message)) = text.map(|text| Message::read(&text)) else {
                continue;
            };
            // The text's own entry when the catalog gives it. What is wrong
            // between two of the program's own texts names no entry.
            let phrase = loaded.map(|_| name.as_str());
            for found in agreement(&message, &table.signature, language, &nouns) {
                match found {
                    Disagreement::Form(noun, problem) => {
                        let noun = Some(nouns[noun].name).filter(|_| given[noun]);
                        let entry = noun.or(phrase);
                        out.extend(entry.map(|x| (x.to_string(), problem.message)));
                    }
                    Disagreement::Arm(gender, problem) => {
                        let of_gender = nouns.iter().zip(&given);
                        let of_gender = of_gender.filter(|x| *x.1 && x.0.gender == gender);
                        let entries: Vec<&str> = match phrase {
                            Some(phrase) => vec![phrase],
                            None => of_gender.map(|x| x.0.name).collect(),
                        };
                        let why = |x: &str| (x.to_string(), problem.message.clone());
                        out.extend(entries.into_iter().map(why));
                    }
                }
            }
        }
        let before = rejected.all.len();
        for (entry, why) in out {
            let phrase = accepted.phrases.remove(&entry).is_some();
            if phrase || accepted.nouns.remove(&entry).is_some() {
                rejected.add(&entry, why);
            }
        }
        if rejected.all.len() == before {
            return;
        }
    }
}
