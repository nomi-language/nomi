//! What a program carries of its phrases and nouns, and what it loads: the
//! tables that a `phrase` and a `noun` declaration expand into
//! (internal/mf2, table.go and nouns.go), and the entries of a catalog that
//! `Catalog.load` accepted (internal/localefiles).

use std::borrow::Cow;
use std::collections::BTreeMap;

use nomi_locale::{Data, Records};

use crate::json::{write_map, write_text, Json};

type Texts = BTreeMap<String, String>;

/// What a parameter holds, as far as writing it is concerned. The order is
/// that of the numbers in a table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    /// Any other type, which is written only by its `Localize`.
    #[default]
    Other,
    Int,
    Float,
    Decimal,
    String,
    /// An enum whose variants carry nothing.
    Enum,
    Phrase,
    Noun,
    /// A `List<String>`.
    List,
    Date,
    Time,
    /// A `NaiveDateTime` or a `DateTime`.
    DateTime,
    Money,
}

impl Kind {
    const ALL: [Kind; 13] = [
        Kind::Other,
        Kind::Int,
        Kind::Float,
        Kind::Decimal,
        Kind::String,
        Kind::Enum,
        Kind::Phrase,
        Kind::Noun,
        Kind::List,
        Kind::Date,
        Kind::Time,
        Kind::DateTime,
        Kind::Money,
    ];

    /// Whether the functions that write dates and times take it.
    pub(crate) fn is_calendar(self) -> bool {
        matches!(self, Kind::Date | Kind::Time | Kind::DateTime)
    }
}

/// A parameter of a phrase.
#[derive(Clone, Debug, Default)]
pub struct Param {
    pub name: String,
    pub kind: Kind,
    /// Its type as a reader writes it (`Status`).
    pub type_name: String,
    /// The variants of a [`Kind::Enum`], in the order declared.
    pub variants: Vec<String>,
    /// Whether the type implements `Localize`.
    pub localize: bool,
}

impl Param {
    /// Writes what is not empty.
    fn write(&self, out: &mut String) {
        out.push_str("{\"name\":");
        write_text(out, &self.name);
        if self.kind != Kind::Other {
            out.push_str(&format!(",\"kind\":{}", self.kind as usize));
        }
        if !self.type_name.is_empty() {
            out.push_str(",\"type\":");
            write_text(out, &self.type_name);
        }
        for (i, variant) in self.variants.iter().enumerate() {
            out.push_str(if i > 0 { "," } else { ",\"variants\":[" });
            write_text(out, variant);
        }
        out.push_str(if self.variants.is_empty() { "" } else { "]" });
        out.push_str(if self.localize {
            ",\"localize\":true"
        } else {
            ""
        });
        out.push('}');
    }
}

/// What a text is checked against: the name its declaration gives, without
/// its file's, and its parameters.
pub(crate) struct Signature {
    pub name: String,
    pub params: Vec<Param>,
}

/// The one parameter that a noun's forms read: how many of the thing.
pub(crate) const COUNT: &str = "count";

impl Signature {
    /// The signature a noun's forms are checked against.
    pub fn of_noun(name: &str) -> Signature {
        let count = Param {
            name: COUNT.to_string(),
            kind: Kind::Int,
            type_name: "Int".to_string(),
            localize: true,
            ..Param::default()
        };
        Signature {
            name: name.to_string(),
            params: vec![count],
        }
    }

    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|param| param.name == name)
    }
}

/// The name a declaration gives: `cart_items` of `cart.cart_items`.
pub(crate) fn declared(qualified: &str) -> &str {
    qualified.rsplit('.').next().unwrap_or(qualified)
}

/// A phrase: its texts by locale, the source locale's among them.
pub(crate) struct PhraseTable {
    /// Its file's name and its own (`shop.cart_items`).
    pub name: String,
    /// The parameters in the order of a call's arguments.
    pub signature: Signature,
    pub source: String,
    pub texts: Texts,
}

impl PhraseTable {
    pub fn read(text: &str) -> Option<PhraseTable> {
        let json = Json::read(text)?;
        let name = json.field("name")?.text()?;
        let param = |json: &Json| {
            let kind = usize::try_from(json.field("kind")?.int()?).ok();
            Some(Param {
                name: json.field("name")?.text()?,
                kind: kind.and_then(|at| Kind::ALL.get(at)).copied()?,
                type_name: json.field("type")?.text()?,
                variants: json.field("variants")?.list(Json::text)?,
                localize: json.field("localize")?.flag()?,
            })
        };
        Some(PhraseTable {
            signature: Signature {
                name: declared(&name).to_string(),
                params: json.field("params")?.list(param)?,
            },
            name,
            source: json.field("source")?.text()?,
            texts: json.field("texts")?.map(Json::text)?,
        })
    }

    /// Its text in the locale `tag`, which is here or in the locale's file.
    pub fn text<'a>(&'a self, data: &Data, tag: &str) -> Option<Cow<'a, str>> {
        let own = self.texts.get(tag).map(|x| Cow::Borrowed(x.as_str()));
        own.or_else(|| {
            record(data, tag, PHRASE, &self.name)?
                .text()
                .map(Cow::Owned)
        })
    }

    pub fn write(&self) -> String {
        let mut out = String::from("{\"name\":");
        write_text(&mut out, &self.name);
        out.push_str(",\"params\":[");
        for (i, param) in self.signature.params.iter().enumerate() {
            out.push_str(if i > 0 { "," } else { "" });
            param.write(&mut out);
        }
        out.push_str("],\"source\":");
        write_text(&mut out, &self.source);
        out.push_str(",\"texts\":");
        write_map(&mut out, &self.texts, |out, x| write_text(out, x));
        out.push('}');
        out
    }
}

/// A noun: its forms by locale and case, and its gender in each locale whose
/// nouns have one.
pub(crate) struct NounTable {
    pub name: String,
    pub source: String,
    pub nouns: BTreeMap<String, NounForms>,
}

/// A noun in one locale.
#[derive(Clone, Debug, Default)]
pub(crate) struct NounForms {
    /// "" when it has none.
    pub gender: String,
    /// Its text in each case.
    pub forms: Texts,
}

impl NounForms {
    fn read(json: &Json) -> Option<NounForms> {
        Some(NounForms {
            gender: json.field("gender")?.text()?,
            forms: json.field("forms")?.map(Json::text)?,
        })
    }

    fn write(&self, out: &mut String) {
        out.push('{');
        if !self.gender.is_empty() {
            out.push_str("\"gender\":");
            write_text(out, &self.gender);
            out.push(',');
        }
        out.push_str("\"forms\":");
        write_map(out, &self.forms, |out, x| write_text(out, x));
        out.push('}');
    }
}

/// The kinds of the records that a locale's file has of a phrase and of a noun
/// (nomi-locale's `data` module).
const PHRASE: &str = "phrase";
const NOUN: &str = "noun";

/// What a file that was read has of the declaration `name` in the locale `tag`.
fn record(data: &Data, tag: &str, kind: &str, name: &str) -> Option<Json> {
    Json::read(Records::own(data, tag).find(&format!("{kind}\t{name}"))?)
}

/// Takes the texts in the locales of `remote` out of a phrase's table, and adds
/// each to its locale's records in `files`. Answers the table that is left. The
/// source's text is what every other locale falls back to, so it stays.
pub fn split_phrase(
    table: &str,
    remote: &[String],
    files: &mut BTreeMap<String, String>,
) -> Option<String> {
    let mut table = PhraseTable::read(table)?;
    for tag in remote.iter().filter(|x| **x != table.source) {
        if let Some(text) = table.texts.remove(tag) {
            let out = files.entry(tag.clone()).or_default();
            out.push_str(&format!("{PHRASE}\t{}\t", table.name));
            write_text(out, &text);
            out.push('\n');
        }
    }
    Some(table.write())
}

/// The same for a noun's table.
pub fn split_noun(
    table: &str,
    remote: &[String],
    files: &mut BTreeMap<String, String>,
) -> Option<String> {
    let mut table = NounTable::read(table)?;
    for tag in remote.iter().filter(|x| **x != table.source) {
        if let Some(forms) = table.nouns.remove(tag) {
            let out = files.entry(tag.clone()).or_default();
            out.push_str(&format!("{NOUN}\t{}\t", table.name));
            forms.write(out);
            out.push('\n');
        }
    }
    Some(table.write())
}

impl NounTable {
    /// Its forms in the locale `tag`, which are here or in the locale's file.
    pub fn forms<'a>(&'a self, data: &Data, tag: &str) -> Option<Cow<'a, NounForms>> {
        let own = self.nouns.get(tag).map(Cow::Borrowed);
        own.or_else(|| {
            let read = record(data, tag, NOUN, &self.name)?;
            NounForms::read(&read).map(Cow::Owned)
        })
    }

    pub fn read(text: &str) -> Option<NounTable> {
        let json = Json::read(text)?;
        let mut genders: Texts = json.field("genders")?.map(Json::text)?;
        let forms: BTreeMap<String, Texts> = json.field("forms")?.map(|of| of.map(Json::text))?;
        let nouns = forms.into_iter().map(|(locale, forms)| {
            let gender = genders.remove(&locale).unwrap_or_default();
            (locale, NounForms { gender, forms })
        });
        Some(NounTable {
            name: json.field("name")?.text()?,
            source: json.field("source")?.text()?,
            nouns: nouns.collect(),
        })
    }

    pub fn write(&self) -> String {
        let text = |out: &mut String, text: &String| write_text(out, text);
        let mut out = String::from("{\"name\":");
        write_text(&mut out, &self.name);
        out.push_str(",\"source\":");
        write_text(&mut out, &self.source);
        let genders = self.nouns.iter().map(|x| (x.0, &x.1.gender));
        let genders: Vec<_> = genders.filter(|x| !x.1.is_empty()).collect();
        if !genders.is_empty() {
            out.push_str(",\"genders\":");
            write_map(&mut out, genders, text);
        }
        out.push_str(",\"forms\":");
        write_map(&mut out, &self.nouns, |out, x| {
            write_map(out, &x.forms, text)
        });
        out.push('}');
        out
    }
}

/// The phrases and nouns of a loaded catalog, by qualified name.
#[derive(Debug, Default)]
pub(crate) struct Translations {
    pub locale: String,
    pub phrases: Texts,
    pub nouns: BTreeMap<String, NounForms>,
}

impl Translations {
    pub fn read(text: &str) -> Option<Translations> {
        let json = Json::read(text)?;
        Some(Translations {
            locale: json.field("locale")?.text()?,
            phrases: json.field("phrases")?.map(Json::text)?,
            nouns: json.field("nouns")?.map(NounForms::read)?,
        })
    }

    pub fn write(&self) -> String {
        let text = |out: &mut String, text: &String| write_text(out, text);
        let mut out = String::from("{\"locale\":");
        write_text(&mut out, &self.locale);
        if !self.phrases.is_empty() {
            out.push_str(",\"phrases\":");
            write_map(&mut out, &self.phrases, text);
        }
        if !self.nouns.is_empty() {
            out.push_str(",\"nouns\":");
            write_map(&mut out, &self.nouns, |out, noun| noun.write(out));
        }
        out.push('}');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{format_raw, noun_raw};

    #[test]
    fn a_text_reads_from_the_file_of_its_locale_as_from_its_table() {
        let phrase = r#"{"name":"shop.sold","params":[{"name":"what","kind":7}],"source":"en","texts":{"en":"sold {$what :nomi:noun}","pl":"sprzedano\n{$what :nomi:noun case=accusative}","pt":"vendido"}}"#;
        let noun = r#"{"name":"shop.map","source":"en","genders":{"pl":"feminine"},"forms":{"en":{"nominative":"map"},"pl":{"accusative":"mapę","nominative":"mapa"}}}"#;
        let bundle = "nomi-cldr\t7\ncldr\t48.2\nremote\tpl,en\nlocale\tund\n";
        let image = Data::decode(bundle.as_bytes()).unwrap();
        let mut files = BTreeMap::new();
        let remote = ["pl".to_string(), "en".to_string()];
        let left = split_phrase(phrase, &remote, &mut files).unwrap();
        let left_noun = split_noun(noun, &remote, &mut files).unwrap();
        // The source's texts stay, and so do those of an embedded locale.
        assert!(
            left.ends_with(r#""en":"sold {$what :nomi:noun}","pt":"vendido"}}"#),
            "{left}"
        );
        assert!(
            left_noun.ends_with(r#""forms":{"en":{"nominative":"map"}}}"#),
            "{left_noun}"
        );
        assert_eq!(files.keys().collect::<Vec<_>>(), ["pl"]);

        let writes = |data: &Data, phrase: &str, noun: &str, tag: &str| {
            let empty: [&str; 0] = [];
            let sold = format_raw(data, phrase, tag, &empty, &[6], &["1"], &[""], &[noun]);
            (sold, noun_raw(data, noun, tag))
        };
        let whole = writes(&image, phrase, noun, "pl");
        assert_eq!(whole, ("sprzedano\nmapę".to_string(), "mapa".to_string()));
        let english = ("sold map".to_string(), "map".to_string());
        assert_eq!(writes(&image, &left, &left_noun, "pl"), english);
        let file = format!("nomi-cldr\t7\ncldr\t48.2\nlocale\tpl\n{}", files["pl"]);
        let loaded = image.with_file("pl", file.as_bytes()).unwrap();
        assert_eq!(writes(&loaded, &left, &left_noun, "pl"), whole);
        assert_eq!(writes(&loaded, &left, &left_noun, "en"), english);
    }
}
