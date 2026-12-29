//! What the selectors of a text choose by, for a text that is being written
//! (internal/mf2, arms.go).

use crate::check::{Binding, Categories, Checker, Language, WEEKDAYS};
use crate::entry::cases;
use crate::message::Message;
use crate::table::{Kind, Param, Signature};

/// The keys that a variant can have for one selector of a text, beside `*`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selector {
    /// The variable's name.
    pub name: String,
    /// Those that there has to be a variant for.
    pub needed: Vec<String>,
    /// All but numbers.
    pub known: Vec<String>,
    pub by: By,
}

/// What a selector chooses by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    /// The variants of an enum, or the days of the week. A selector that has
    /// no keys to offer is this too.
    #[default]
    Name,
    /// A number's plural category.
    Category,
    /// A noun's gender.
    Gender,
}

/// The selectors of `text`, of a phrase that takes `params`. A gender needs a
/// variant when it is one of `genders`, those that nouns have. None when the
/// text does not read, or has no `.match`.
pub fn selectors(
    text: &str,
    params: &[Param],
    language: &Language,
    genders: &[String],
) -> Option<Vec<Selector>> {
    let message = Message::read(text).ok()?;
    if message.selectors.is_empty() {
        return None;
    }
    let signature = Signature {
        name: String::new(),
        params: params.to_vec(),
    };
    let mut checker = Checker::of(&message, &signature, language);
    let wanted = message.selectors.len();
    let mut out = Vec::new();
    for (i, name) in message.selectors.iter().enumerate() {
        let binding = checker.variable(name, name.span);
        let mut of = keys(&binding, language, genders);
        of.name.clone_from(&name.is);
        let is_day = binding.function.is_some_and(|x| x.name == "nomi:weekday");
        let variants = message.variants.iter().filter(|x| x.keys.len() == wanted);
        if is_day && variants.filter(|x| x.keys[i].is_some()).count() == 0 {
            // A text that names no day need not name them all.
            of.needed.clear();
        }
        out.push(of);
    }
    Some(out)
}

fn keys(of: &Binding, language: &Language, genders: &[String]) -> Selector {
    let mut out = Selector::default();
    let Some(function) = of.function else {
        return out;
    };
    let all = |x: &[&str]| x.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let kind = of.param.kind;
    match function.name.as_str() {
        "integer" | "number" | "percent" => {}
        "nomi:list" if kind == Kind::List => {}
        "string" if kind == Kind::Enum => {
            out.known.clone_from(&of.param.variants);
            out.needed.clone_from(&out.known);
            return out;
        }
        "nomi:gender" if kind == Kind::Noun => {
            out.by = By::Gender;
            out.known = language.genders().to_vec();
            out.needed.clone_from(&out.known);
            out.needed.retain(|x| genders.contains(x));
            return out;
        }
        "nomi:weekday" if kind == Kind::Date => {
            out.known = all(&WEEKDAYS);
            out.needed.clone_from(&out.known);
            return out;
        }
        _ => return out,
    }
    if let Some(by) = Categories::of(function, of.param, language) {
        out.by = By::Category;
        out.known = all(&by.rules.categories());
        out.needed = all(&by.needed());
    }
    out
}

/// The cases that `text` asks for nouns in. None are of one that does not
/// read.
pub fn asked_cases(text: &str) -> Vec<String> {
    let message = Message::read(text);
    let of = |x: &Message| cases(x).map(str::to_string).collect();
    message.as_ref().map(of).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nomi_locale::Data;

    #[test]
    fn a_selector_has_the_keys_of_what_it_chooses_by() {
        let data = Data::default();
        let language = Language::of(&data, "en");
        let param = |name: &str, kind| Param {
            name: name.into(),
            kind,
            ..Param::default()
        };
        let state = Param {
            variants: vec!["Open".into(), "Done".into()],
            ..param("state", Kind::Enum)
        };
        let params = [state, param("on", Kind::Date)];
        let read = |text: &str| selectors(text, &params, &language, &[]);
        assert_eq!(read("Hi"), None);
        assert_eq!(read(".match"), None);
        let text = ".input {$state :string} .input {$on :nomi:weekday} .match $state $on";
        let found = read(&format!("{text} * * {{{{x}}}}")).expect("its selectors");
        assert_eq!(found[0].name, "state");
        assert_eq!(found[0].needed, ["Open", "Done"]);
        assert_eq!((found[1].needed.len(), found[1].known.len()), (0, 7));
        let found = read(&format!("{text} * monday {{{{x}}}} * * {{{{x}}}}"));
        assert_eq!(found.map(|x| x[1].needed.len()), Some(7));
    }

    #[test]
    fn a_text_asks_for_cases() {
        let text = "{$a :nomi:noun case=genitive} {$b :nomi:noun}";
        assert_eq!(asked_cases(text), ["genitive", "nominative"]);
        assert!(asked_cases("{").is_empty());
    }
}
