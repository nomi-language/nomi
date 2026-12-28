//! The English names of languages, which the checks of a catalog say
//! (internal/catalogcheck, langnames.go).

use nomi_locale::likely_language;

use crate::names::LANGUAGE_NAMES;

/// The English name of a tag's language: `Polish` for `pl-PL`. A tag whose
/// language has none is its own name.
pub(crate) fn language_name(tag: &str) -> String {
    let name = likely_language(tag).and_then(|language| {
        let at = LANGUAGE_NAMES.binary_search_by(|(tag, _)| (*tag).cmp(language.as_str()));
        at.ok().map(|at| LANGUAGE_NAMES[at].1)
    });
    name.unwrap_or(tag).to_string()
}
