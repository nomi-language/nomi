//! Whether a message is right for the phrase it translates and the locale it
//! is in (internal/mf2, validate.go).
//!
//! A check stops at the first problem, the one `Catalog.load` gives as the
//! reason it refuses an entry. The compiler starts that text with the locale,
//! which a rejection has beside it.

use std::collections::{BTreeMap, BTreeSet};

use nomi_locale::{Data, Grammar, PluralRules};

use crate::language::language_name;
use crate::message::{is_number, literal_text, Expression, Function, Message, Operand, Part};
use crate::table::{Kind, Param, Signature};

/// The case a noun is written in when a text names none.
pub(crate) const NOMINATIVE: &str = "nominative";

pub(crate) const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

const STYLES: &[&str] = &["full", "long", "medium", "short"];

/// The options of `:datetime` and the values each takes: the two styles, or
/// the fields a skeleton names.
const DATE_TIME_OPTIONS: &[(&str, &[&str])] = &[
    ("dateStyle", STYLES),
    ("timeStyle", STYLES),
    ("weekday", &["long", "short", "narrow"]),
    ("era", &["long", "short", "narrow"]),
    ("year", &["numeric", "2-digit"]),
    ("month", &["numeric", "2-digit", "long", "short", "narrow"]),
    ("day", &["numeric", "2-digit"]),
    ("hour", &["numeric", "2-digit"]),
    ("minute", &["numeric", "2-digit"]),
    ("second", &["numeric", "2-digit"]),
    ("fractionalSecondDigits", &["1", "2", "3"]),
    ("hourCycle", &["h11", "h12", "h23", "h24"]),
];

/// Those that name a time of day.
const TIME_OPTIONS: &[&str] = &[
    "hour",
    "minute",
    "second",
    "fractionalSecondDigits",
    "hourCycle",
    "timeStyle",
];

/// What the checks read of the locale a text is in.
pub(crate) struct Language<'a> {
    /// Its language's English name.
    pub name: String,
    cardinal: PluralRules<'a>,
    ordinal: PluralRules<'a>,
    grammar: Grammar,
}

impl<'a> Language<'a> {
    pub fn of(data: &'a Data, locale: &str) -> Language<'a> {
        Language {
            name: language_name(locale),
            cardinal: PluralRules::of(data, locale, false),
            ordinal: PluralRules::of(data, locale, true),
            grammar: nomi_locale::grammar(data, locale),
        }
    }

    pub fn genders(&self) -> &[String] {
        &self.grammar.genders
    }

    pub fn has_gender(&self, gender: &str) -> bool {
        self.genders().iter().any(|known| known == gender)
    }

    /// Whether a text may ask for a noun in a case. A language without cases
    /// has the nominative.
    pub fn has_case(&self, case: &str) -> bool {
        match &self.grammar.cases[..] {
            [] => case == NOMINATIVE,
            cases => cases.iter().any(|known| known == case),
        }
    }
}

pub(crate) type Checked<T = ()> = Result<T, String>;

/// What a variable of a text holds: a parameter, or a literal that a `.local`
/// names, and the function that its declaration gives it.
#[derive(Clone)]
pub(crate) struct Binding<'a> {
    param: &'a Param,
    function: Option<&'a Function>,
    literal: bool,
}

impl Binding<'_> {
    /// Whether a `.match` on it selects by a noun's gender.
    pub fn selects_gender(&self) -> bool {
        self.param.kind == Kind::Noun && self.function.is_some_and(|f| f.name == "nomi:gender")
    }
}

/// A text being checked.
pub(crate) struct Checker<'a> {
    signature: &'a Signature,
    language: &'a Language<'a>,
    /// The variables declared.
    declared: BTreeMap<&'a str, Binding<'a>>,
    /// The parameters read so far.
    read: BTreeSet<&'a str>,
}

/// Checks a text: every variable is a parameter or declared; each function is
/// one Nomi writes with, and takes the value's type and its options; a
/// placeholder without one has a type that implements `Localize`; and a
/// `.match` has the arms that its selectors need in the locale.
pub(crate) fn check(message: &Message, signature: &Signature, language: &Language) -> Checked {
    let mut checker = Checker::of(message, signature, language)?;
    if message.selectors.is_empty() {
        checker.pattern(&message.pattern)
    } else {
        checker.matcher(message)
    }
}

impl<'a> Checker<'a> {
    /// Checks the declarations of a text.
    pub fn of(
        message: &'a Message,
        signature: &'a Signature,
        language: &'a Language<'a>,
    ) -> Checked<Checker<'a>> {
        let mut checker = Checker {
            signature,
            language,
            declared: BTreeMap::new(),
            read: BTreeSet::new(),
        };
        for declaration in &message.declarations {
            let name = declaration.name.as_str();
            if checker.declared.contains_key(name) {
                return Err(format!("`${name}` is declared twice"));
            }
            let binding = if declaration.local {
                if signature.param(name).is_some() {
                    return Err(format!(
                        "`.local ${name}` names a parameter of `{}`; give the local another name",
                        signature.name
                    ));
                }
                checker.value(&declaration.value)?
            } else {
                if checker.read.contains(name) {
                    return Err(format!("`${name}` is read before its `.input` declaration"));
                }
                checker.annotated(&declaration.value)?
            };
            checker.declared.insert(name, binding);
        }
        Ok(checker)
    }

    /// Resolves the variable `name`.
    pub fn variable(&mut self, name: &str) -> Checked<Binding<'a>> {
        if let Some(binding) = self.declared.get(name) {
            self.read.insert(&binding.param.name);
            return Ok(binding.clone());
        }
        let Some(param) = self.signature.param(name) else {
            let of = &self.signature.name;
            return Err(format!("`${name}` is not a parameter of `{of}`"));
        };
        self.read.insert(&param.name);
        Ok(Binding {
            param,
            function: None,
            literal: false,
        })
    }

    /// What a `.local` declared from an expression holds.
    fn value(&mut self, expression: &'a Expression) -> Checked<Binding<'a>> {
        if expression.operand.is_none() {
            return Err(
                "a `.local` is declared from a value: `.local $name = {$param :function}`".into(),
            );
        }
        self.annotated(expression)
    }

    /// What an expression with an operand holds, with its function checked.
    fn annotated(&mut self, expression: &'a Expression) -> Checked<Binding<'a>> {
        let mut binding = match &expression.operand {
            Some(Operand::Variable(name)) => self.variable(name)?,
            Some(Operand::Literal(value)) => Binding {
                param: literal_param(value),
                function: None,
                literal: true,
            },
            None => {
                return Err(
                    "a placeholder formats a value: write `{$name}` or `{|text|}`".to_string(),
                )
            }
        };
        if let Some(function) = &expression.function {
            self.function(function, &binding, expression.operand.as_ref())?;
            binding.function = Some(function);
        }
        Ok(binding)
    }

    /// Checks a function, applied to what `binding` holds, and its options.
    fn function(
        &mut self,
        function: &Function,
        binding: &Binding,
        operand: Option<&Operand>,
    ) -> Checked {
        let name = function.name.as_str();
        match name {
            "offset" | "unit" => return Err(format!("`:{name}` is not supported yet")),
            "string" | "number" | "integer" | "percent" | "currency" | "date" | "time"
            | "datetime" | "nomi:noun" | "nomi:gender" | "nomi:list" | "nomi:weekday" => {}
            _ => return Err(format!("unknown function `:{name}`")),
        }
        let mut seen = BTreeSet::new();
        for (option, value) in &function.options {
            if !seen.insert(option) {
                return Err(format!("the option `{option}` is given twice"));
            }
            self.option(name, option, value)?;
        }
        let kind = binding.param.kind;
        let (what, literal) = match operand {
            Some(Operand::Literal(value)) => (
                format!("the literal `{}`", literal_text(value)),
                Some(value),
            ),
            Some(Operand::Variable(name)) => (format!("`${name}`"), None),
            None => (format!("`${}`", binding.param.name), None),
        };
        let is = type_phrase(binding.param);
        let fits = |fits, takes: &str| match fits {
            true => Ok(()),
            false => Err(format!("`:{name}` {takes}, and {what} is {is}")),
        };
        if let (Some(value), "integer" | "number" | "percent") = (literal, name) {
            return match is_number(value) {
                true => Ok(()),
                false => Err(format!("`:{name}` formats a number, and {what} is not one")),
            };
        }
        match name {
            "integer" => fits(kind == Kind::Int, "formats an `Int`"),
            "number" | "percent" => fits(
                matches!(kind, Kind::Int | Kind::Float | Kind::Decimal),
                "formats an `Int`, `Float` or `Decimal`",
            ),
            "string" => fits(
                literal.is_some() || matches!(kind, Kind::String | Kind::Enum),
                "formats a `String` or an enum whose variants carry nothing",
            ),
            "nomi:list" => fits(kind == Kind::List, "formats a `List<String>`"),
            "nomi:weekday" => fits(kind == Kind::Date, "selects by a `Date`'s day of the week"),
            "currency" => fits(kind == Kind::Money, "formats a `Money`"),
            "date" | "time" | "datetime" => {
                fits(
                    kind.is_calendar(),
                    "formats a calendar value (std/calendar's `Date`, `Time`, `NaiveDateTime` or `DateTime`)",
                )?;
                match (name, kind) {
                    ("date", Kind::Time) => Err(format!(
                        "`:date` writes a date, and {what} is a `Time`, which has none"
                    )),
                    ("time", Kind::Date) => Err(format!(
                        "`:time` writes a time of day, and {what} is a `Date`, which has none"
                    )),
                    ("datetime", _) => date_time_fields(function, kind, &what),
                    _ => Ok(()),
                }
            }
            // `:nomi:noun` and `:nomi:gender`.
            _ => fits(kind == Kind::Noun, "takes a `Noun`"),
        }
    }

    fn option(&mut self, function: &str, name: &str, value: &Operand) -> Checked {
        let date_time = DATE_TIME_OPTIONS.iter().find(|(known, _)| *known == name);
        let known = match function {
            "number" | "percent" => matches!(
                name,
                "select"
                    | "useGrouping"
                    | "minimumIntegerDigits"
                    | "minimumFractionDigits"
                    | "maximumFractionDigits"
            ),
            "integer" => matches!(name, "select" | "useGrouping" | "minimumIntegerDigits"),
            "nomi:noun" => matches!(name, "case" | "count"),
            "currency" => name == "currencyDisplay",
            "date" | "time" => name == "style",
            "datetime" => date_time.is_some(),
            _ => false,
        };
        if !known {
            return Err(format!("`:{function}` has no option `{name}`"));
        }
        let value = match value {
            Operand::Literal(value) => value,
            Operand::Variable(variable) if name == "count" => {
                let count = self.variable(variable)?;
                if count.literal || count.param.kind == Kind::Int {
                    return Ok(());
                }
                let is = type_phrase(count.param);
                return Err(format!("`count` is an `Int`, and `${variable}` is {is}"));
            }
            Operand::Variable(_) => {
                return Err(format!(
                    "the option `{name}` takes a literal here, not a variable"
                ))
            }
        };
        let one_of = |values: &[&str]| match values.contains(&value.as_str()) {
            true => Ok(()),
            false => {
                let values = join(values, "or");
                Err(format!("`{name}` is {values}, not `{value}`"))
            }
        };
        let whole = value.parse::<i64>().ok();
        match (name, date_time) {
            (_, Some((_, values))) => one_of(values),
            ("style", _) => one_of(STYLES),
            ("currencyDisplay", _) => one_of(&["symbol", "narrowSymbol", "code", "name"]),
            ("select", _) => one_of(&["plural", "ordinal", "exact"]),
            ("useGrouping", _) => one_of(&["auto", "always", "never", "min2"]),
            ("case", _) if self.language.has_case(value) => Ok(()),
            ("case", _) => {
                let language = &self.language.name;
                Err(format!("`{value}` is not a case in {language}"))
            }
            ("count", _) if whole.is_some_and(|n| n >= 0) => Ok(()),
            ("count", _) => Err(format!(
                "`count` is a whole number of zero or more, or an `Int` parameter, not `{value}`"
            )),
            _ => {
                let least = i64::from(name == "minimumIntegerDigits");
                if whole.is_some_and(|n| (least..=20).contains(&n)) {
                    return Ok(());
                }
                Err(format!(
                    "`{name}` is a whole number from {least} to 20, not `{value}`"
                ))
            }
        }
    }

    fn pattern(&mut self, pattern: &'a [Part]) -> Checked {
        for part in pattern {
            match part {
                Part::Text(_) => {}
                Part::Expression(expression) => self.placeholder(expression)?,
                Part::Markup(markup) => self.options_read(&markup.options)?,
            }
        }
        Ok(())
    }

    /// Resolves the variables that options are given.
    fn options_read(&mut self, options: &[(String, Operand)]) -> Checked {
        for (_, value) in options {
            if let Operand::Variable(name) = value {
                self.variable(name)?;
            }
        }
        Ok(())
    }

    fn placeholder(&mut self, expression: &'a Expression) -> Checked {
        if let Some(Operand::Variable(name)) = &expression.operand {
            self.variable(name)?;
            if let Some(function) = &expression.function {
                self.options_read(&function.options)?;
            }
        }
        let binding = self.annotated(expression)?;
        match binding.function {
            Some(function) if function.name == "nomi:weekday" => {
                Err("`:nomi:weekday` selects by the day of the week and writes nothing".to_string())
            }
            None if !binding.literal && !binding.param.localize => Err(format!(
                "`${}` is {}, which does not implement `Localize`",
                binding.param.name,
                type_phrase(binding.param)
            )),
            _ => Ok(()),
        }
    }

    fn matcher(&mut self, message: &'a Message) -> Checked {
        let mut selectors = Vec::new();
        for name in &message.selectors {
            let binding = self.variable(name)?;
            let Some(function) = binding.function else {
                return Err(format!(
                    "the selector `${name}` has no function to select by"
                ));
            };
            selectors.push((name, function, binding.param));
        }
        // The rules of MessageFormat 2's data model.
        let mut seen = BTreeSet::new();
        for variant in &message.variants {
            let (keys, wanted) = (variant.keys.len(), selectors.len());
            if keys != wanted {
                return Err(format!(
                    "this variant has {keys} {} and the `.match` {wanted} {}",
                    if keys == 1 { "key" } else { "keys" },
                    if wanted == 1 { "selector" } else { "selectors" }
                ));
            }
            let id = |key: &Option<String>| match key {
                None => "*".to_string(),
                Some(key) => format!("={key}"),
            };
            let id = variant.keys.iter().map(id).collect::<Vec<_>>().join(" ");
            if seen.contains(&id) {
                let keys = id.replace('=', "");
                return Err(format!("two variants have the keys `{keys}`"));
            }
            seen.insert(id);
            self.pattern(&variant.pattern)?;
        }
        let mut variants = message.variants.iter();
        if !variants.any(|variant| variant.keys.iter().all(Option::is_none)) {
            return Err(format!(
                "`{}` has no variant whose keys are all `*`",
                self.signature.name
            ));
        }
        for (i, (name, function, param)) in selectors.into_iter().enumerate() {
            let keys = message.variants.iter().filter_map(|v| v.keys[i].as_deref());
            self.keys(name, function, param, &keys.collect::<Vec<_>>())?;
        }
        Ok(())
    }

    /// Checks the keys that variants have for one selector.
    fn keys(&self, name: &str, function: &Function, param: &Param, keys: &[&str]) -> Checked {
        let text = &self.signature.name;
        let language = &self.language.name;
        let nothing = |what: &str| {
            Err(format!(
                "`:{}` writes {what} and selects nothing",
                function.name
            ))
        };
        match function.name.as_str() {
            "string" if param.kind == Kind::Enum => {
                let of = &param.type_name;
                let variants: Vec<&str> = param.variants.iter().map(String::as_str).collect();
                if let Some(key) = keys.iter().find(|key| !variants.contains(key)) {
                    return Err(format!("`{key}` is not a variant of `{of}`"));
                }
                if let Some(variant) = variants.iter().find(|variant| !keys.contains(variant)) {
                    return Err(format!("`{text}` has no `{variant}` arm; `.match ${name}` needs an arm for every variant of `{of}`"));
                }
                Ok(())
            }
            "string" => Ok(()),
            "nomi:noun" => nothing("a noun"),
            "currency" => nothing("an amount"),
            "date" | "time" | "datetime" => nothing("a calendar value"),
            "nomi:gender" => {
                if self.language.genders().is_empty() {
                    return Err(format!("{language} nouns have no grammatical gender, so `{text}` cannot select on `${name}`'s"));
                }
                match keys.iter().find(|key| !self.language.has_gender(key)) {
                    Some(key) => Err(format!("`{key}` is not a gender in {language}")),
                    None => Ok(()),
                }
            }
            "nomi:weekday" => {
                if let Some(key) = keys.iter().find(|key| !WEEKDAYS.contains(key)) {
                    return Err(format!("`{key}` is not a day of the week"));
                }
                match WEEKDAYS.iter().find(|day| !keys.contains(day)) {
                    Some(day) if !keys.is_empty() => Err(format!("`{text}` has no `{day}` arm; a `.match` on `${name}`'s day of the week that names one day needs all seven")),
                    _ => Ok(()),
                }
            }
            _ => self.plural_keys(function, param, keys),
        }
    }

    /// Checks the keys of a selector by a plural category.
    fn plural_keys(&self, function: &Function, param: &Param, keys: &[&str]) -> Checked {
        let language = &self.language.name;
        let mode = function.literal("select").unwrap_or("plural");
        let mut named = keys.iter().filter(|key| !is_number(key));
        if mode == "exact" {
            return match named.next() {
                Some(key) => Err(format!(
                    "`{key}` is not a number, and `select=exact` matches numbers only"
                )),
                None => Ok(()),
            };
        }
        let whole = matches!(function.name.as_str(), "integer" | "nomi:list");
        if param.kind == Kind::Float && !whole {
            return Err("a `Float` cannot select a plural category: its category depends on the digits it shows, which a `Float` does not keep".to_string());
        }
        let whole = whole || param.kind == Kind::Int;
        let rules = match mode {
            "ordinal" => &self.language.ordinal,
            _ => &self.language.cardinal,
        };
        let categories = rules.categories();
        if let Some(key) = named.find(|key| !categories.contains(key)) {
            return Err(format!("`{key}` is not a {mode} category in {language}"));
        }
        let missing = categories
            .iter()
            .filter(|category| **category != "other" && !keys.contains(category));
        for category in missing {
            let examples = examples(rules, category, whole);
            if whole && examples.is_empty() {
                // No whole number is of the category.
                continue;
            }
            let selects = if examples.len() > 1 {
                "select"
            } else {
                "selects"
            };
            return Err(format!(
                "`{}` has no `{category}` arm; {} {selects} `{category}` in {language}",
                self.signature.name,
                join_plain(&examples, "and"),
            ));
        }
        Ok(())
    }
}

/// Checks that the options of `:datetime` name parts that its value has, and
/// either its styles or its fields.
fn date_time_fields(function: &Function, kind: Kind, what: &str) -> Checked {
    let names = || function.options.iter().map(|(name, _)| name.as_str());
    for name in names() {
        let of_time = TIME_OPTIONS.contains(&name);
        if kind == Kind::Date && of_time {
            return Err(format!(
                "`{name}` names a time of day, and {what} is a `Date`, which has none"
            ));
        }
        if kind == Kind::Time && !of_time {
            return Err(format!(
                "`{name}` names part of a date, and {what} is a `Time`, which has none"
            ));
        }
    }
    let style = |name: &str| matches!(name, "dateStyle" | "timeStyle");
    let field = |name: &str| !style(name) && name != "hourCycle";
    if names().any(style) && names().any(field) {
        return Err("`:datetime` takes `dateStyle` and `timeStyle`, or the fields it writes (`month=long day=numeric`), not both".to_string());
    }
    Ok(())
}

/// The kind of value a literal is.
pub(crate) fn literal_kind(value: &str) -> Kind {
    match (is_number(value), value.contains(['.', 'e', 'E'])) {
        (false, _) => Kind::String,
        (true, false) => Kind::Int,
        (true, true) => Kind::Decimal,
    }
}

/// What a literal holds, as a parameter of no name and no type.
fn literal_param(value: &str) -> &'static Param {
    const fn of(kind: Kind) -> Param {
        Param {
            name: String::new(),
            kind,
            type_name: String::new(),
            variants: Vec::new(),
            localize: false,
        }
    }
    static INT: Param = of(Kind::Int);
    static DECIMAL: Param = of(Kind::Decimal);
    static STRING: Param = of(Kind::String);
    match literal_kind(value) {
        Kind::Int => &INT,
        Kind::Decimal => &DECIMAL,
        _ => &STRING,
    }
}

fn type_phrase(param: &Param) -> String {
    let name = &param.type_name;
    match name.chars().next() {
        None => "not one".to_string(),
        Some('A' | 'E' | 'I' | 'O' | 'U') => format!("an `{name}`"),
        _ => format!("a `{name}`"),
    }
}

/// Up to three numbers of a category: whole ones first, and then fractions
/// when the value may be one.
fn examples(rules: &PluralRules, category: &str, whole: bool) -> Vec<String> {
    // Every number to 1000, and the powers and multiples of a million that
    // some languages' rules single out.
    const LARGE: [&str; 7] = [
        "10000",
        "100000",
        "1000000",
        "2000000",
        "10000000",
        "100000000",
        "1000000000",
    ];
    const FRACTIONS: &[&str] = &[
        "0.0",
        "0.1",
        "0.5",
        "1.0",
        "1.5",
        "2.5",
        "0.01",
        "1.25",
        "2.0",
        "5.0",
        "10.0",
        "100.0",
        "1000000.0",
    ];
    let fractions = if whole { &[] } else { FRACTIONS };
    let small = (0..=1000).map(|n: i64| n.to_string());
    let rest = LARGE.iter().chain(fractions).map(|n| n.to_string());
    let of_category = |n: &String| rules.category(n) == category;
    small.chain(rest).filter(of_category).take(3).collect()
}

/// Joins names in backticks as English does: `a`, `b` and `c`.
pub(crate) fn join(items: &[impl AsRef<str>], word: &str) -> String {
    let quoted = items.iter().map(|item| format!("`{}`", item.as_ref()));
    join_plain(&quoted.collect::<Vec<_>>(), word)
}

fn join_plain(items: &[String], word: &str) -> String {
    match items {
        [] => String::new(),
        [item] => item.clone(),
        [items @ .., last] => format!("{} {word} {last}", items.join(", ")),
    }
}
