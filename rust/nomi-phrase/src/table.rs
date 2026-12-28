//! What a program carries of its phrases and nouns, and what it loads: the
//! tables that a `phrase` and a `noun` declaration expand into
//! (internal/mf2, table.go and nouns.go), and the entries of a catalog that
//! `Catalog.load` accepted (internal/localefiles).

use std::collections::BTreeMap;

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

impl NounTable {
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
        let noun = |json: &Json| {
            Some(NounForms {
                gender: json.field("gender")?.text()?,
                forms: json.field("forms")?.map(Json::text)?,
            })
        };
        Some(Translations {
            locale: json.field("locale")?.text()?,
            phrases: json.field("phrases")?.map(Json::text)?,
            nouns: json.field("nouns")?.map(noun)?,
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
            write_map(&mut out, &self.nouns, |out, noun| {
                out.push('{');
                if !noun.gender.is_empty() {
                    out.push_str("\"gender\":");
                    write_text(out, &noun.gender);
                    out.push(',');
                }
                out.push_str("\"forms\":");
                write_map(out, &noun.forms, text);
                out.push('}');
            });
        }
        out.push('}');
        out
    }
}
