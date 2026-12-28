//! std's locale functions (internal/stdlocale).

use crate::data::{tag_list, Data, Records};
use crate::matcher::Matcher;
use crate::scan::TagError;
use crate::tag::{lang_text, region_text, script_text, Tag};

/// What reading a tag answers: the canonical tag in `value` when `kind` is 0,
/// and else the place of an `Error` of std/locale among its variants, from 1,
/// with the variant's field in `detail`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocaleAttempt {
    pub value: String,
    pub kind: i64,
    pub detail: String,
}

const EMPTY: i64 = 1;
const UNDERSCORE: i64 = 2;
const MALFORMED: i64 = 3;
const UNKNOWN_SUBTAG: i64 = 4;

impl LocaleAttempt {
    fn ok(value: String) -> LocaleAttempt {
        LocaleAttempt {
            value,
            ..LocaleAttempt::default()
        }
    }

    fn failed(kind: i64, detail: String) -> LocaleAttempt {
        LocaleAttempt {
            value: String::new(),
            kind,
            detail,
        }
    }
}

/// `Locale.parse`.
pub fn locale_parse_raw(tag: &str) -> LocaleAttempt {
    if tag.is_empty() {
        return LocaleAttempt::failed(EMPTY, String::new());
    }
    if tag.contains('_') {
        let dashed = tag.replace('_', "-");
        let suggestion = Tag::parse(&dashed).map_or(dashed, |tag| tag.to_string());
        return LocaleAttempt::failed(UNDERSCORE, suggestion);
    }
    match Tag::parse(tag) {
        Ok(tag) => LocaleAttempt::ok(tag.to_string()),
        Err(TagError::Unknown(subtag)) => LocaleAttempt::failed(UNKNOWN_SUBTAG, subtag),
        Err(_) => LocaleAttempt::failed(MALFORMED, tag.to_string()),
    }
}

/// `Locale.from_posix`: a value such as `sr_RS.UTF-8@latin`.
pub fn locale_from_posix_raw(value: &str) -> LocaleAttempt {
    if value.is_empty() {
        return LocaleAttempt::failed(EMPTY, String::new());
    }
    let (rest, modifier) = value.split_once('@').unwrap_or((value, ""));
    let rest = rest.split('.').next().unwrap_or("");
    if rest == "C" || rest == "POSIX" {
        return LocaleAttempt::ok("und".to_string());
    }
    // Go's lower case of a dotted capital I is the letter alone.
    let modifier = modifier.replace('\u{130}', "i").to_ascii_lowercase();
    let (script, variant) = match modifier.as_str() {
        "latin" => (Some("Latn"), None),
        "cyrillic" => (Some("Cyrl"), None),
        "devanagari" => (Some("Deva"), None),
        "valencia" => (None, Some("valencia")),
        _ => (None, None),
    };
    let (lang, territory) = match rest.split_once('_') {
        Some((lang, territory)) => (lang, Some(territory)),
        None => (rest, None),
    };
    let parts = [Some(lang), script, territory, variant];
    let parts: Vec<&str> = parts.into_iter().flatten().collect();
    let attempt = locale_parse_raw(&parts.join("-"));
    if attempt.kind != 0 {
        return LocaleAttempt::failed(MALFORMED, value.to_string());
    }
    attempt
}

/// A tag that parsing answered before. Any other text is the empty tag.
fn known(tag: &str) -> Tag {
    Tag::parse(tag).unwrap_or_default()
}

/// `Locale.language`.
pub fn locale_language(tag: &str) -> String {
    lang_text(known(tag).lang)
}

/// `Locale.script`.
pub fn locale_script(tag: &str) -> Option<String> {
    Parts::of(&known(tag)).script
}

/// `Locale.region`.
pub fn locale_region(tag: &str) -> Option<String> {
    Parts::of(&known(tag)).region
}

/// The part of a tag locale data is keyed by: all but its extensions.
#[derive(Clone)]
struct Parts {
    lang: String,
    script: Option<String>,
    region: Option<String>,
    variants: Vec<String>,
}

impl Parts {
    fn of(tag: &Tag) -> Parts {
        Parts {
            lang: lang_text(tag.lang),
            script: Some(script_text(tag.script)).filter(|s| s != "Zzzz"),
            region: Some(region_text(tag.region)).filter(|r| r != "ZZ"),
            variants: tag.variants().map(str::to_string).collect(),
        }
    }

    fn text(&self) -> String {
        let mut parts = vec![self.lang.as_str()];
        parts.extend(self.script.as_deref());
        parts.extend(self.region.as_deref());
        parts.extend(self.variants.iter().map(String::as_str));
        parts.join("-")
    }

    /// The parent by CLDR's inheritance, and none at root.
    fn parent(&self, data: &Data, by: Inheritance) -> Option<Parts> {
        let text = self.text();
        let root = |tag: &&String| *tag == "und" || *tag == "root";
        let named = match by {
            Inheritance::Main => data.parents.get(&text),
            Inheritance::Plural => data.plural_parents.get(&text),
            // The main parent, but for one that is root.
            Inheritance::Collation => {
                let main = data.parents.get(&text).filter(|tag| !root(tag));
                data.collation_parents.get(&text).or(main)
            }
        };
        if let Some(parent) = named {
            return Some(parent)
                .filter(|tag| !root(tag))
                .map(|tag| Parts::of(&known(tag)));
        }
        let mut parent = self.clone();
        if parent.variants.pop().is_some() {
        } else if let Some(region) = parent.region.take() {
            if self.script.is_none() && by != Inheritance::Plural {
                // A region that implies another script than the language's
                // own inherits from the language in that script.
                let script = likely_script(&format!("{}-{region}", self.lang));
                if script.is_some() && script != likely_script(&self.lang) {
                    parent.script = script;
                    return Some(parent);
                }
            }
        } else {
            let script = parent.script.take()?;
            if by == Inheritance::Main
                && !data.nonlikely_script_parent.is_empty()
                && Some(script) != likely_script(&self.lang)
            {
                return None;
            }
        }
        Some(parent).filter(|parent| parent.text() != "und")
    }
}

/// Which of CLDR's kinds of data a chain of parents is for. Each has rules of
/// its own.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Inheritance {
    Main,
    Plural,
    Collation,
}

/// The language a tag names, or the likely one of a tag that names none
/// (`en` for `und`). `None` is for a text that is no tag.
pub fn likely_language(tag: &str) -> Option<String> {
    let (full, _) = Tag::parse(tag).ok()?.maximize();
    Some(lang_text(full.lang))
}

/// The script a tag names, or its likely one. `None` is for a text that is no
/// tag too.
pub fn likely_script(tag: &str) -> Option<String> {
    let script = script_text(Tag::parse(tag).ok()?.likely_script());
    Some(script).filter(|s| s != "Zzzz")
}

/// `Locale.fallbacks`: the tag, the tag without its extensions, and its
/// parents, nearest first.
pub fn locale_fallbacks(data: &Data, tag: &str) -> Vec<String> {
    chain(data, tag, Inheritance::Main)
}

/// The locales the data of one kind is looked up in for a tag, nearest first,
/// without root.
pub(crate) fn chain(data: &Data, tag: &str, by: Inheritance) -> Vec<String> {
    let tag = known(tag);
    let mut out = Vec::new();
    if tag != Tag::default() {
        out.push(tag.to_string());
    }
    let mut parts = Parts::of(&tag);
    let text = parts.text();
    if text != tag.to_string() && text != "und" {
        out.push(text);
    }
    while let Some(parent) = parts.parent(data, by) {
        out.push(parent.text());
        parts = parent;
    }
    out
}

/// The value of a key of a tag's `-u-` extension (`latn` for the `nu` of
/// `ar-u-nu-latn`), or "".
pub(crate) fn extension(tag: &str, key: &str) -> String {
    let tag = known(tag);
    tag.type_for_key(key).unwrap_or("").to_string()
}

/// `Locale.available`: the locales the program lists, or every one it has
/// data for.
pub fn locale_available(data: &Data) -> Vec<String> {
    data.available.clone().unwrap_or_else(|| {
        let locales = data.locales().filter(|tag| *tag != "und");
        locales.cloned().collect()
    })
}

/// The locales the program lists, and `None` when its data does not say.
pub fn listed(data: &Data) -> Option<&[String]> {
    data.available.as_deref()
}

/// What the nouns of a locale's language have, by CLDR's names. A language
/// without genders or without cases has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grammar {
    pub genders: Vec<String>,
    pub cases: Vec<String>,
}

/// The genders and the cases of a locale's nouns.
pub fn grammar(data: &Data, locale: &str) -> Grammar {
    let records = Records::of(data, locale);
    Grammar {
        genders: tag_list(records.get("genders")),
        cases: tag_list(records.get("cases")),
    }
}

/// `Locale.loaded` in a program that has loaded no locale file.
pub fn locale_loaded_raw(data: &Data) -> Vec<String> {
    let mut tags = locale_available(data);
    tags.retain(|tag| !data.remote.contains(tag));
    tags
}

/// `Locale.load` in a runner that loads no locale files: "" when the program
/// has the data of every locale on the tag's chain, and else why not.
pub fn locale_load_raw(data: &Data, tag: &str) -> String {
    let chain = locale_fallbacks(data, tag);
    match chain.iter().find(|tag| data.remote.contains(tag)) {
        Some(tag) => format!("unreachable\t{tag}\tthis runner loads no locale files"),
        None => String::new(),
    }
}

/// `Locale.negotiate`: the available tag that best serves a reader who asked
/// for the requested ones, or the fallback.
pub fn locale_negotiate<S: AsRef<str>>(requested: &[S], available: &[S], fallback: &str) -> String {
    let tags = |list: &[S]| -> Vec<Tag> { list.iter().map(|tag| known(tag.as_ref())).collect() };
    Matcher::new(&tags(available))
        .best(&tags(requested))
        .map_or(fallback, |i| available[i].as_ref())
        .to_string()
}
