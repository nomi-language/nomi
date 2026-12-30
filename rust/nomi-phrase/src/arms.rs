//! The arms that a language needs of a text, for an editor to write
//! (internal/mf2, arms.go).

use std::ops::Range;

use crate::check::Language;
use crate::message::{is_number, Message, Variant};
use crate::problem::{At, Span};
use crate::selectors::{selectors, By};
use crate::table::Param;

/// The edits, in the order of `text`, that give it an arm for each key that
/// `language` needs and none that the language does not have. Each is a part of
/// the text and what stands there then. A new arm says what the arm that is
/// written in its place now does, and is before the first that takes anything.
/// `params` and `genders` are those of [`selectors`]. There are none for a text
/// that does not read.
pub fn fit_arms(
    text: &str,
    params: &[Param],
    language: &Language,
    genders: &[String],
) -> Vec<(Range<usize>, String)> {
    let Some(all) = selectors(text, params, language, genders) else {
        return Vec::new();
    };
    let Ok(message) = Message::read(text) else {
        return Vec::new();
    };
    let variants = message.variants.iter();
    let whole = variants.filter(|x| x.keys.len() == all.len());
    let is_known = |x: &&At<Variant>| {
        x.keys.iter().zip(&all).all(|(key, of)| {
            let Some(key) = &**key else {
                return true;
            };
            let is_exact = of.by == By::Category && is_number(key);
            of.known.is_empty() || is_exact || of.known.contains(key)
        })
    };
    let (kept, gone): (Vec<_>, Vec<_>) = whole.partition(is_known);
    let mut out: Vec<_> = { gone.iter() }
        .map(|x| (lines_of(text, x.span), String::new()))
        .collect();
    let takes_all = |x: &&&At<Variant>| x.keys.iter().all(|x| x.is_none());
    let Some(last) = kept.iter().find(takes_all) else {
        // Nothing says what a new arm would.
        return out;
    };
    let at = last.span.start;
    let line = text[..at].rfind('\n').map_or(0, |x| x + 1);
    let indent = &text[line..at];
    let indent = if indent.trim().is_empty() { indent } else { "" };
    let mut added = String::new();
    for (i, of) in all.iter().enumerate() {
        for key in &of.needed {
            if kept.iter().any(|x| x.keys[i].as_ref() == Some(key)) {
                continue;
            }
            // The arm that is taken for this key and any others: one with the
            // key would be there already.
            let mut keys = vec!["*"; all.len()];
            keys[i] = key;
            let keys = keys.join(" ");
            added += &format!("{keys} {}\n{indent}", pattern(text, last));
        }
    }
    if !added.is_empty() {
        out.push((at..at, added));
    }
    out.sort_by_key(|x| x.0.start);
    out
}

/// `text` with `edits`, of which no two are of the same part, made.
pub fn edited(text: &str, edits: &[(Range<usize>, String)]) -> String {
    let (mut out, mut at) = (String::new(), 0);
    for (place, with) in edits {
        out += &text[at..place.start];
        out += with;
        at = place.end;
    }
    out + &text[at..]
}

/// What the arm `of` writes, with its braces.
fn pattern<'t>(text: &'t str, of: &At<Variant>) -> &'t str {
    let start = of.keys.last().map_or(of.span.start, |x| x.span.end);
    text[start..of.span.end].trim()
}

/// The lines that `span` is on, when nothing else is on them.
fn lines_of(text: &str, span: Span) -> Range<usize> {
    let start = text[..span.start].rfind('\n').map_or(0, |x| x + 1);
    let end = text[span.end..].find('\n');
    let end = end.map_or(text.len(), |x| span.end + x + 1);
    let around = [&text[start..span.start], &text[span.end..end]];
    match around.iter().all(|x| x.trim().is_empty()) {
        true => start..end,
        false => span.start..span.end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Kind;
    use nomi_locale::Data;

    #[test]
    fn a_text_gets_the_arms_of_a_language() {
        let data = Data::default();
        let english = Language::of(&data, "en");
        let param = |name: &str, names: &[&str]| Param {
            name: name.into(),
            kind: Kind::Enum,
            variants: names.iter().map(|x| x.to_string()).collect(),
            ..Param::default()
        };
        let params = [param("state", &["Open", "Done"])];
        let fit = |text: &str| edited(text, &fit_arms(text, &params, &english, &[]));
        let head = ".input {$state :string}\n.match $state\n";
        let had = format!("{head}  Old {{{{x}}}}\n  Open {{{{y}}}}\n  * {{{{z}}}}");
        let want = format!("{head}  Open {{{{y}}}}\n  Done {{{{z}}}}\n  * {{{{z}}}}");
        assert_eq!(fit(&had), want);
        assert_eq!(fit(&want), want);
        assert_eq!(fit("Hi"), "Hi");
        assert_eq!(fit(".match"), ".match");
    }
}
