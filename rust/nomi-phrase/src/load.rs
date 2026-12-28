//! Loading a catalog while a program runs (internal/stdphraseformat, load.go,
//! and internal/catalogcheck).

use std::collections::{BTreeMap, BTreeSet};

use nomi_locale::{listed, locale_fallbacks, Data};

use crate::catalog::{Catalog, Entry};
use crate::check::{check, join, Checked, Checker, Language, NOMINATIVE};
use crate::language::language_name;
use crate::message::Message;
use crate::table::{declared, NounForms, NounTable, PhraseTable, Signature, Translations};

/// The key of a noun's entry that gives its gender. The others but `source`
/// name a case.
const GENDER: &str = "gender";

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
    let catalog = Catalog::read(text);
    let mut rejected = Rejections::default();
    for problem in &catalog.problems {
        // It is of the entry it is in or after.
        let mut entries = catalog.entries.iter().rev();
        let of = entries.find(|entry| entry.start <= problem.at);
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

/// Checks a phrase's entry, and answers its text.
fn phrase(entry: &Entry, table: &PhraseTable, language: &Language) -> Checked<String> {
    if let Some((key, _)) = entry.fields.first() {
        return Err(format!(
            "`{key}` is not a key of a phrase's entry; an entry holds `source` and `text`"
        ));
    }
    let name = &table.signature.name;
    let Some(text) = &entry.text else {
        return Err(format!("`{name}` has no `text`"));
    };
    let current = table.texts.get(&table.source).map_or("", String::as_str);
    source(entry, name, current, &table.source)?;
    message(text, &table.signature, language)
}

/// Checks a noun's entry, and answers its gender and forms.
fn noun(entry: &Entry, table: &NounTable, language: &Language) -> Checked<NounForms> {
    let name = declared(&table.name);
    if entry.text.is_some() {
        return Err(format!(
            "`{name}` is a noun, whose entry gives a form per case and no `text`"
        ));
    }
    let of_source = table.nouns.get(&table.source);
    let current = of_source.and_then(|noun| noun.forms.get(NOMINATIVE));
    source(entry, name, current.map_or("", |text| text), &table.source)?;
    let mut fields = entry.fields.iter();
    let gender = fields.find(|(key, _)| key == GENDER);
    let gender = gender.map(|(_, gender)| gender.as_str());
    let of = &language.name;
    match gender {
        None if !language.genders().is_empty() => {
            return Err(format!("`{name}` has no `gender`"));
        }
        Some(_) if language.genders().is_empty() => {
            return Err(format!(
                "{of} nouns have no grammatical gender, so `{name}` takes no `gender`"
            ));
        }
        Some(gender) if !language.has_gender(gender) => {
            return Err(format!("`{gender}` is not a gender in {of}"));
        }
        _ => {}
    }
    let signature = Signature::of_noun(name);
    let mut forms = BTreeMap::new();
    for (case, text) in entry.fields.iter().filter(|(key, _)| key != GENDER) {
        if !language.has_case(case) {
            return Err(format!(
                "`{case}` is not a case in {of}, nor a key of a noun's entry"
            ));
        }
        forms.insert(case.clone(), message(text, &signature, language)?);
    }
    if !forms.contains_key(NOMINATIVE) {
        return Err(format!("`{name}` has no `nominative` form"));
    }
    Ok(NounForms {
        gender: gender.unwrap_or_default().to_string(),
        forms,
    })
}

/// Checks a text, and answers it as it is kept.
fn message(text: &str, signature: &Signature, language: &Language) -> Checked<String> {
    let message = Message::read(text)?;
    check(&message, signature, language)?;
    Ok(message.to_string())
}

/// Checks that an entry records the declaration's current text, which is in
/// `locale`, as its source.
fn source(entry: &Entry, name: &str, current: &str, locale: &str) -> Checked {
    let language = language_name(locale);
    let Some(source) = &entry.source else {
        return Err(format!(
            "`{name}` does not record the {language} text it was translated from"
        ));
    };
    if Message::same(source, current) {
        return Ok(());
    }
    // A text of one line follows the word that names it, and a longer one is
    // under it.
    let shown = |text: &str| match text.trim() {
        text if text.contains('\n') => {
            const INDENT: &str = "\n        ";
            format!("{INDENT}{}", text.replace('\n', INDENT))
        }
        text => format!(" {text}"),
    };
    let (was, now) = (shown(source), shown(current));
    Err(format!(
        "`{name}` was translated from an older {language} text\n  was:{was}\n  now:{now}"
    ))
}

/// A noun of the program as a text in the catalog's locale reads it.
struct ReadNoun<'a> {
    name: &'a str,
    forms: NounForms,
    /// Whether the catalog gives it.
    loaded: bool,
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
            let loaded = accepted.nouns.get(name);
            let mut nearest = chain.iter().take_while(|tag| **tag != table.source);
            let forms = loaded.or_else(|| nearest.find_map(|tag| table.nouns.get(tag)))?;
            Some(ReadNoun {
                name,
                forms: forms.clone(),
                loaded: loaded.is_some(),
            })
        });
        let nouns: Vec<ReadNoun> = nouns.collect();
        let mut disagreeing = Vec::new();
        for (name, table) in &tables.phrases {
            let loaded = accepted.phrases.get(name);
            let text = loaded.or_else(|| table.texts.get(&accepted.locale));
            let Some(Ok(message)) = text.map(|text| Message::read(text)) else {
                continue;
            };
            let phrase = loaded.map(|_| name.as_str());
            disagreeing.extend(disagreements(
                &message,
                phrase,
                &table.signature,
                language,
                &nouns,
            ));
        }
        let before = rejected.all.len();
        for (entry, why) in disagreeing {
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

/// Where a phrase's text and the nouns disagree: the loaded entry to take out,
/// and why. `phrase` is the text's own entry when the catalog gives it. What
/// is wrong between two of the program's own texts names no entry.
fn disagreements(
    message: &Message,
    phrase: Option<&str>,
    signature: &Signature,
    language: &Language,
    nouns: &[ReadNoun],
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let text = &signature.name;
    let functions = message.expressions().filter_map(|e| e.function.as_ref());
    let uses = functions.filter(|function| function.name == "nomi:noun");
    let cases = uses.map(|function| function.literal("case").unwrap_or(NOMINATIVE));
    let cases: Vec<&str> = cases.filter(|case| language.has_case(case)).collect();
    for noun in nouns {
        let Some(entry) = Some(noun.name).filter(|_| noun.loaded).or(phrase) else {
            continue;
        };
        for case in &cases {
            if !noun.forms.forms.contains_key(*case) {
                let name = declared(noun.name);
                let why = format!("`{name}` has no `{case}` form, which `{text}` asks for");
                out.push((entry.to_string(), why));
            }
        }
    }
    let Ok(mut checker) = Checker::of(message, signature, language) else {
        return out;
    };
    for (i, selector) in message.selectors.iter().enumerate() {
        if !checker
            .variable(selector)
            .is_ok_and(|binding| binding.selects_gender())
        {
            continue;
        }
        for gender in language.genders() {
            let has =
                |key: Option<&Option<String>>| key.is_some_and(|k| k.as_ref() == Some(gender));
            if message.variants.iter().any(|v| has(v.keys.get(i))) {
                continue;
            }
            let of_gender = || nouns.iter().filter(|noun| noun.forms.gender == *gender);
            let Some(first) = of_gender().next() else {
                continue;
            };
            let why = format!(
                "`{text}` has no `{gender}` arm; the noun `{}` is {gender} in {}",
                first.name, language.name
            );
            let loaded = of_gender().filter(|noun| noun.loaded);
            let entries: Vec<&str> = match phrase {
                Some(phrase) => vec![phrase],
                None => loaded.map(|noun| noun.name).collect(),
            };
            out.extend(entries.into_iter().map(|e| (e.to_string(), why.clone())));
        }
    }
    out
}
