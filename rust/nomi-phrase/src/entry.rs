//! Whether an entry of a catalog is right for the declaration it translates,
//! and whether the phrases and the nouns of a program agree
//! (internal/catalogcheck). The compiler asks it of the catalogs it reads, and
//! `Catalog.load` of one a program is handed.

use crate::catalog::{literal, Entry, Value};
use crate::check::{check, Checker, Language, NOMINATIVE};
use crate::language::language_name;
use crate::message::Message;
use crate::problem::{join, Problem, Span};
use crate::table::Signature;

/// The key of a noun's entry that gives its gender. The others but `source`
/// name a case.
pub(crate) const GENDER: &str = "gender";

/// The declaration an entry translates.
pub(crate) struct Origin<'a> {
    /// The name it gives, without its file's.
    pub name: &'a str,
    pub text: &'a str,
    /// The locale the text is in.
    pub locale: &'a str,
}

/// What is wrong with a phrase's entry. In a `partial` locale one whose source
/// is old counts as none.
pub(crate) fn phrase(
    entry: &Entry,
    of: &Origin,
    signature: &Signature,
    language: &Language,
    partial: bool,
) -> Vec<Problem> {
    let fields = entry.fields.iter().map(|(key, value)| {
        let what =
            format!("`{key}` is not a key of a phrase's entry; an entry holds `source` and `text`");
        Problem::new(value.key, what)
    });
    let mut out: Vec<Problem> = fields.collect();
    let Some(text) = &entry.text else {
        let what = format!("`{}` has no `text`", of.name);
        let hint = "write its translation as `text = '''...'''`";
        out.push(Problem::new(entry.span, what).hint(hint));
        return out;
    };
    out.extend(source(entry, of, &language.tag).filter(|_| !partial));
    out.extend(text_of(text, signature, language));
    out
}

/// What is wrong with a noun's entry.
pub(crate) fn noun(entry: &Entry, of: &Origin, language: &Language, partial: bool) -> Vec<Problem> {
    let mut out = Vec::new();
    let (name, speaks) = (of.name, &language.name);
    if let Some(text) = &entry.text {
        let what = format!("`{name}` is a noun, whose entry gives a form per case and no `text`");
        let form = literal(text.text.trim());
        out.push(Problem::new(text.key, what).hint(format!(
            "write its forms as `nominative = {form}` and the other cases phrases ask for"
        )));
    }
    out.extend(source(entry, of, &language.tag).filter(|_| !partial));
    let genders = language.genders();
    match entry.field(GENDER) {
        None if !genders.is_empty() => {
            let what = format!("`{name}` has no `gender`");
            let genders = join(genders, "or");
            out.push(Problem::new(entry.span, what).hint(format!(
                "{speaks} nouns are {genders}: add `gender = \"...\"` with the one `{name}` is"
            )));
        }
        Some(gender) if genders.is_empty() => {
            let what =
                format!("{speaks} nouns have no grammatical gender, so `{name}` takes no `gender`");
            let span = Span::new(gender.key.start, gender.span.end);
            out.push(Problem::new(span, what).hint("remove the `gender`"));
        }
        Some(gender) if !language.has_gender(&gender.text) => {
            let what = format!("`{}` is not a gender in {speaks}", gender.text);
            out.push(Problem::new(gender.span, what).hint(language.has(genders)));
        }
        _ => {}
    }
    let signature = Signature::of_noun(name);
    for (case, form) in entry.fields.iter().filter(|(key, _)| key != GENDER) {
        if language.has_case(case) {
            out.extend(text_of(form, &signature, language));
            continue;
        }
        let what = format!("`{case}` is not a case in {speaks}, nor a key of a noun's entry");
        let has = match language.declines() {
            true => language.has(&language.cases()),
            false => format!("{speaks} nouns have one form, the `nominative`"),
        };
        let holds = "a noun's entry holds its `source`, its `gender` where the language has one, \
                     and a form per case";
        out.push(Problem::new(form.key, what).hint(has).hint(holds));
    }
    if entry.field(NOMINATIVE).is_none() {
        let what = format!("`{name}` has no `nominative` form");
        let hint = "add `nominative = '''...'''`, the form a phrase writes when it names no case";
        out.push(Problem::new(entry.span, what).hint(hint));
    }
    out
}

/// What is wrong with a text of an entry, placed in the catalog.
fn text_of(value: &Value, signature: &Signature, language: &Language) -> Vec<Problem> {
    let mut found = match Message::read(&value.text) {
        Ok(message) => check(&message, signature, language, false),
        Err(problem) => vec![problem],
    };
    for x in &mut found {
        x.span = value.placed(x.span);
    }
    found
}

/// Whether an entry, a translation to `to`, records the text its declaration
/// has now as its source.
fn source(entry: &Entry, of: &Origin, to: &str) -> Option<Problem> {
    let (name, language) = (of.name, language_name(of.locale));
    let Some(source) = &entry.source else {
        let what = format!("`{name}` does not record the {language} text it was translated from");
        let hint = format!(
            "add `source = {}`, the text the translation was made from",
            literal(of.text)
        );
        return Some(Problem::new(entry.span, what).hint(hint));
    };
    if Message::same(&source.text, of.text) {
        return None;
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
    let (was, now) = (shown(&source.text), shown(of.text));
    let what =
        format!("`{name}` was translated from an older {language} text\n  was:{was}\n  now:{now}");
    let span = Span::new(source.key.start, source.span.end);
    let hint = format!(
        "update the translation, then accept it with the quick fix or `nomi phrases accept {to} \
         {name}`"
    );
    Some(Problem::new(span, what).hint(hint))
}

/// A noun as the texts of one locale read it.
pub(crate) struct ReadNoun<'a> {
    /// Its file's name and its own.
    pub name: &'a str,
    pub gender: &'a str,
    /// The cases it has a form for.
    pub forms: Vec<&'a str>,
}

/// A phrase that may be given a noun it does not fit.
pub(crate) enum Disagreement<'a> {
    /// The noun, by its place, has no form that the text asks for. The problem
    /// is the noun's, and has no place.
    Form(usize, Problem),
    /// The text has no arm for a gender that some noun has.
    Arm(&'a str, Problem),
}

/// The cases that a text asks for nouns in.
pub(crate) fn cases(message: &Message) -> impl Iterator<Item = &str> {
    let functions = message.expressions().filter_map(|e| e.function.as_ref());
    let uses = functions.filter(|function| function.name == "nomi:noun");
    uses.map(|function| function.literal("case").unwrap_or(NOMINATIVE))
}

/// Holds a phrase's text to every noun of a program: each has every form the
/// text asks for, and a selector on a noun's gender has an arm for each gender
/// that one has.
pub(crate) fn agreement<'a>(
    message: &Message,
    signature: &Signature,
    language: &'a Language,
    nouns: &[ReadNoun],
) -> Vec<Disagreement<'a>> {
    let text = &signature.name;
    let cases = cases(message);
    let cases: Vec<&str> = cases.filter(|case| language.has_case(case)).collect();
    let mut genders: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for (i, noun) in nouns.iter().enumerate() {
        if language.has_gender(noun.gender) && !genders.contains(&noun.gender) {
            genders.push(noun.gender);
        }
        for case in cases.iter().filter(|case| !noun.forms.contains(case)) {
            let name = crate::table::declared(noun.name);
            let what = format!("`{name}` has no `{case}` form, which `{text}` asks for");
            let hint = format!(
                "add `{case} = '''...'''` to `[{name}]`: every noun has each form a phrase in its \
                 locale asks for, since a phrase may be given any noun"
            );
            let problem = Problem::new(Span::default(), what).hint(hint);
            out.push(Disagreement::Form(i, problem));
        }
    }
    let mut checker = Checker::of(message, signature, language);
    for (i, selector) in message.selectors.iter().enumerate() {
        if !checker.variable(selector, selector.span).selects_gender() {
            continue;
        }
        let variants = message.variants.iter();
        let whole = variants.filter(|x| x.keys.len() == message.selectors.len());
        let has: Vec<&str> = whole.filter_map(|x| x.keys[i].as_deref()).collect();
        for gender in language
            .genders()
            .iter()
            .filter(|x| !has.contains(&x.as_str()))
        {
            let Some(first) = nouns.iter().find(|noun| noun.gender == *gender) else {
                continue;
            };
            let (noun, speaks) = (first.name, &language.name);
            let what = format!(
                "`{text}` has no `{gender}` arm; the noun `{noun}` is {gender} in {speaks}"
            );
            let hint = format!(
                "a selector on a noun's gender has an arm for every gender the program's nouns \
                 have in {speaks}: {}",
                join(&genders, "and")
            );
            let problem = Problem::new(selector.span, what).hint(hint);
            out.push(Disagreement::Arm(gender, problem));
        }
    }
    out
}
