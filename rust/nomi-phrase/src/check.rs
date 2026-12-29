//! Whether a message is right for the phrase it translates and the locale it
//! is in (internal/mf2, validate.go).
//!
//! A check answers every problem, in the order a compiler says them.
//! `Catalog.load` refuses an entry for the first of them.

use std::collections::{BTreeMap, BTreeSet};

use nomi_locale::{Data, Grammar, PluralRules};

use crate::help;
use crate::language::language_name;
use crate::message::{
    is_number, literal_text, Expression, Function, Message, Operand, Part, Variant,
};
use crate::problem::{join, join_plain, At, Problem, Span};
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

const FUNCTIONS: &str = "the functions are `:string`, `:number`, `:integer`, `:percent`, \
    `:currency`, `:date`, `:time`, `:datetime`, `:nomi:noun`, `:nomi:gender`, `:nomi:list` and \
    `:nomi:weekday`";

/// The options of `:datetime` and the values each takes: the two styles, or
/// the fields a skeleton names.
pub(crate) const DATE_TIME_OPTIONS: &[(&str, &[&str])] = &[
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
pub struct Language<'a> {
    /// The locale's tag.
    pub tag: String,
    /// Its language's English name.
    pub name: String,
    cardinal: PluralRules<'a>,
    ordinal: PluralRules<'a>,
    grammar: Grammar,
}

impl<'a> Language<'a> {
    pub fn of(data: &'a Data, locale: &str) -> Language<'a> {
        Language {
            tag: locale.to_string(),
            name: language_name(locale),
            cardinal: PluralRules::of(data, locale, false),
            ordinal: PluralRules::of(data, locale, true),
            grammar: nomi_locale::grammar(data, locale),
        }
    }

    pub fn genders(&self) -> &[String] {
        &self.grammar.genders
    }

    /// The cases a text may ask for a noun in. A language without cases has
    /// the nominative.
    pub fn cases(&self) -> Vec<&str> {
        match &self.grammar.cases[..] {
            [] => vec![NOMINATIVE],
            cases => cases.iter().map(String::as_str).collect(),
        }
    }

    /// Up to three whole numbers of the plural `category`, none above a
    /// thousand.
    pub fn examples(&self, category: &str) -> Vec<String> {
        let mut out = examples(&self.cardinal, category, true);
        out.retain(|x| x.len() < 5);
        out
    }

    /// Whether its nouns have cases.
    pub(crate) fn declines(&self) -> bool {
        !self.grammar.cases.is_empty()
    }

    pub fn has_gender(&self, gender: &str) -> bool {
        self.genders().iter().any(|known| known == gender)
    }

    pub fn has_case(&self, case: &str) -> bool {
        self.cases().contains(&case)
    }

    /// The plural categories that `function` selects a value of `param` by. None
    /// when it selects by the exact number, and for a `Float` that shows its
    /// fraction, whose category depends on digits that it does not keep.
    fn plural(&self, function: &Function, param: &Param) -> Option<Keys<'_>> {
        let integers = matches!(function.name.as_str(), "integer" | "nomi:list");
        let mode = function.literal("select").unwrap_or("plural");
        if mode == "exact" || (param.kind == Kind::Float && !integers) {
            return None;
        }
        let ordinal = mode == "ordinal";
        Some(Keys::Plural {
            rules: match ordinal {
                true => &self.ordinal,
                false => &self.cardinal,
            },
            ordinal,
            integers: integers || param.kind == Kind::Int,
        })
    }

    /// `Polish has `one`, `few` and `many``
    pub(crate) fn has(&self, what: &[impl AsRef<str>]) -> String {
        format!("{} has {}", self.name, join(what, "and"))
    }
}

/// What a variable of a text holds: a parameter, or a literal that a `.local`
/// names, and the function that its declaration gives it.
#[derive(Clone)]
pub(crate) struct Binding<'a> {
    pub param: &'a Param,
    pub function: Option<&'a At<Function>>,
    literal: bool,
    /// Whether the text declares it.
    declared: bool,
    /// Whether it is no parameter, which has been said.
    unknown: bool,
}

impl<'a> Binding<'a> {
    fn of(param: &'a Param) -> Binding<'a> {
        Binding {
            param,
            function: None,
            literal: false,
            declared: false,
            unknown: false,
        }
    }

    fn unknown() -> Binding<'a> {
        Binding {
            unknown: true,
            ..Binding::of(&NOTHING)
        }
    }

    fn literal(value: &str) -> Binding<'a> {
        Binding {
            literal: true,
            ..Binding::of(literal_param(value))
        }
    }

    /// Whether a `.match` on it selects by a noun's gender.
    pub fn selects_gender(&self) -> bool {
        self.param.kind == Kind::Noun && self.function.is_some_and(|f| f.name == "nomi:gender")
    }

    /// The keys that a `.match` on it chooses by. None when it chooses by the
    /// value itself, or by nothing.
    pub fn keys<'b>(&self, language: &'b Language<'b>) -> Option<Keys<'b>>
    where
        'a: 'b,
    {
        let function = self.function.filter(|_| !self.unknown)?;
        let param = self.param;
        match function.name.as_str() {
            "string" if param.kind == Kind::Enum => Some(Keys::Variants(&param.variants)),
            "nomi:weekday" if param.kind == Kind::Date => Some(Keys::Days(&WEEKDAYS)),
            "nomi:gender" if param.kind == Kind::Noun && !language.genders().is_empty() => {
                Some(Keys::Genders(language.genders()))
            }
            "integer" | "number" | "percent" => language.plural(function, param),
            "nomi:list" if param.kind == Kind::List => language.plural(function, param),
            _ => None,
        }
    }
}

/// The keys that a selector chooses by, but for `*`.
pub(crate) enum Keys<'a> {
    /// The categories of the rules, and numbers.
    Plural {
        rules: &'a PluralRules<'a>,
        ordinal: bool,
        /// Whether the value is a whole number at all times.
        integers: bool,
    },
    Variants(&'a [String]),
    Genders(&'a [String]),
    Days(&'a [&'a str]),
}

/// A text being checked.
pub(crate) struct Checker<'a> {
    signature: &'a Signature,
    language: &'a Language<'a>,
    /// What each variable declared, and each that is no parameter, holds.
    known: BTreeMap<&'a str, Binding<'a>>,
    /// The variables read so far.
    read: BTreeSet<&'a str>,
    problems: Vec<Problem>,
}

/// Checks a text: every variable is a parameter or declared; each function is
/// one Nomi writes with, and takes the value's type and its options; a
/// placeholder without one has a type that implements `Localize`; a `.match`
/// has the arms that its selectors need in the locale; and the text of a
/// phrase's own declaration, when it is one, uses every parameter.
pub(crate) fn check(
    message: &Message,
    signature: &Signature,
    language: &Language,
    declaration: bool,
) -> Vec<Problem> {
    let mut checker = Checker::of(message, signature, language);
    if message.selectors.is_empty() {
        checker.pattern(&message.pattern);
    } else {
        checker.matcher(message);
    }
    if declaration {
        for param in &signature.params {
            if !checker.read.contains(param.name.as_str()) {
                let (text, param) = (&signature.name, &param.name);
                checker.say(
                    message.span,
                    format!("the source text of `{text}` does not use `${param}`"),
                    "every parameter of a message appears in its source text, so a translator \
                     sees what it is for",
                );
            }
        }
    }
    checker.problems
}

impl<'a> Checker<'a> {
    /// Checks the declarations of a text.
    pub fn of(
        message: &'a Message,
        signature: &'a Signature,
        language: &'a Language<'a>,
    ) -> Checker<'a> {
        let mut checker = Checker {
            signature,
            language,
            known: BTreeMap::new(),
            read: BTreeSet::new(),
            problems: Vec::new(),
        };
        for declaration in &message.declarations {
            let (name, span) = (declaration.name.as_str(), declaration.name.span);
            if checker.known.get(name).is_some_and(|x| x.declared) {
                checker.wrong(span, format!("`${name}` is declared twice"));
                continue;
            }
            let param = signature.param(name);
            let binding = match (declaration.local, param) {
                (true, Some(_)) => {
                    let of = &signature.name;
                    checker.wrong(
                        span,
                        format!(
                            "`.local ${name}` names a parameter of `{of}`; give the local \
                             another name"
                        ),
                    );
                    continue;
                }
                (true, None) => {
                    if checker.known.contains_key(name) {
                        checker.wrong(span, format!("`${name}` is read before this declaration"));
                    }
                    checker.value(&declaration.value)
                }
                (false, None) => {
                    checker.no_parameter(name, span);
                    Binding::unknown()
                }
                (false, Some(param)) => {
                    if !checker.read.insert(name) {
                        let what = format!("`${name}` is read before its `.input` declaration");
                        checker.wrong(span, what);
                    }
                    checker.annotated(Binding::of(param), &declaration.value)
                }
            };
            let declared = true;
            checker.known.insert(
                name,
                Binding {
                    declared,
                    ..binding
                },
            );
        }
        checker
    }

    fn wrong(&mut self, span: Span, what: impl Into<String>) {
        self.problems.push(Problem::new(span, what));
    }

    fn say(&mut self, span: Span, what: impl Into<String>, hint: impl Into<String>) {
        self.problems.push(Problem::new(span, what).hint(hint));
    }

    /// Resolves the variable `name`, read at `span`.
    pub fn variable(&mut self, name: &'a str, span: Span) -> Binding<'a> {
        if let Some(binding) = self.known.get(name) {
            if binding.declared {
                self.read.insert(&binding.param.name);
            }
            return binding.clone();
        }
        let Some(param) = self.signature.param(name) else {
            self.no_parameter(name, span);
            self.known.insert(name, Binding::unknown());
            return Binding::unknown();
        };
        self.read.insert(name);
        Binding::of(param)
    }

    fn no_parameter(&mut self, name: &str, span: Span) {
        let of = &self.signature.name;
        let params = self.signature.params.iter();
        let params: Vec<String> = params.map(|x| format!("${}", x.name)).collect();
        let takes = match params[..] {
            [] => "no parameters".to_string(),
            _ => join(&params, "and"),
        };
        self.say(
            span,
            format!("`${name}` is not a parameter of `{of}`"),
            format!("`{of}` takes {takes}"),
        );
    }

    /// What a `.local` declared from an expression holds.
    fn value(&mut self, expression: &'a At<Expression>) -> Binding<'a> {
        let Some(operand) = &expression.operand else {
            self.wrong(
                expression.span,
                "a `.local` is declared from a value: `.local $name = {$param :function}`",
            );
            return Binding::unknown();
        };
        let binding = match &operand.is {
            Operand::Variable(name) => self.variable(name, operand.span),
            Operand::Literal(value) => Binding::literal(value),
        };
        self.annotated(binding, expression)
    }

    /// `binding` with the function that `expression` gives it, which is
    /// checked.
    fn annotated(&mut self, binding: Binding<'a>, expression: &'a Expression) -> Binding<'a> {
        let (Some(function), Some(operand)) = (&expression.function, &expression.operand) else {
            return binding;
        };
        self.function(function, &binding, operand);
        Binding {
            function: Some(function),
            ..binding
        }
    }

    /// Checks a function, applied to `operand`, which holds what `binding`
    /// does, and its options.
    fn function(
        &mut self,
        function: &'a At<Function>,
        binding: &Binding,
        operand: &'a At<Operand>,
    ) {
        let (name, span) = (function.name.as_str(), function.span);
        match name {
            "offset" | "unit" => {
                return self.wrong(span, format!("`:{name}` is not supported yet"));
            }
            _ if help::function(name).is_some() => {}
            _ => return self.say(span, format!("unknown function `:{name}`"), FUNCTIONS),
        }
        let mut seen = BTreeSet::new();
        for (option, value) in &function.options {
            if seen.insert(option.as_str()) {
                self.option(name, option, value);
            } else {
                let what = format!("the option `{}` is given twice", option.is);
                self.wrong(option.span, what);
            }
        }
        if binding.unknown {
            return;
        }
        let kind = binding.param.kind;
        let (what, literal) = match &operand.is {
            Operand::Literal(value) => (
                format!("the literal `{}`", literal_text(value)),
                Some(value),
            ),
            Operand::Variable(name) => (format!("`${name}`"), None),
        };
        if let (Some(value), "integer" | "number" | "percent") = (literal, name) {
            if !is_number(value) {
                let what = format!("`:{name}` formats a number, and {what} is not one");
                self.wrong(operand.span, what);
            }
            return;
        }
        let (fits, takes, hint) = match name {
            "integer" => (kind == Kind::Int, "formats an `Int`", None),
            "number" | "percent" => (
                matches!(kind, Kind::Int | Kind::Float | Kind::Decimal),
                "formats an `Int`, `Float` or `Decimal`",
                None,
            ),
            "string" => (
                literal.is_some() || matches!(kind, Kind::String | Kind::Enum),
                "formats a `String` or an enum whose variants carry nothing",
                None,
            ),
            "nomi:list" => (kind == Kind::List, "formats a `List<String>`", None),
            "nomi:weekday" => (
                kind == Kind::Date,
                "selects by a `Date`'s day of the week",
                None,
            ),
            "currency" => (
                kind == Kind::Money,
                "formats a `Money`",
                Some(
                    "a `Money` (std/money) carries its amount and its currency; pass one as the \
                     parameter",
                ),
            ),
            "date" | "time" | "datetime" => (
                kind.is_calendar(),
                "formats a calendar value (std/calendar's `Date`, `Time`, `NaiveDateTime` or \
                 `DateTime`)",
                None,
            ),
            // `:nomi:noun` and `:nomi:gender`.
            _ => (
                kind == Kind::Noun,
                "takes a `Noun`",
                Some(
                    "a `Noun` is the value a `noun` declaration names, passed as a parameter \
                     typed `Noun`",
                ),
            ),
        };
        if !fits {
            let is = type_phrase(binding.param);
            self.wrong(span, format!("`:{name}` {takes}, and {what} is {is}"));
            if let (Some(hint), Some(x)) = (hint, self.problems.last_mut()) {
                x.hints.push(hint.to_string());
            }
            return;
        }
        match (name, kind) {
            ("date", Kind::Time) => self.say(
                span,
                format!("`:date` writes a date, and {what} is a `Time`, which has none"),
                "write it with `:time`",
            ),
            ("time", Kind::Date) => self.say(
                span,
                format!("`:time` writes a time of day, and {what} is a `Date`, which has none"),
                "write it with `:date`",
            ),
            ("datetime", _) => self.date_time_fields(function, kind, &what),
            _ => {}
        }
    }

    /// Checks that the options of `:datetime` name parts that its value has,
    /// and either its styles or its fields.
    fn date_time_fields(&mut self, function: &At<Function>, kind: Kind, what: &str) {
        let names = function.options.iter().map(|x| &x.0);
        let is_known = |name: &str| DATE_TIME_OPTIONS.iter().any(|x| x.0 == name);
        let names: Vec<_> = names.filter(|x| is_known(x)).collect();
        for name in &names {
            let of_time = TIME_OPTIONS.contains(&name.as_str());
            let (part, of) = match kind {
                Kind::Date if of_time => ("a time of day", "a `Date`"),
                Kind::Time if !of_time => ("part of a date", "a `Time`"),
                _ => continue,
            };
            let what = format!(
                "`{}` names {part}, and {what} is {of}, which has none",
                name.is
            );
            self.wrong(name.span, what);
        }
        let style = |name: &str| matches!(name, "dateStyle" | "timeStyle");
        let field = |name: &str| !style(name) && name != "hourCycle";
        if names.iter().any(|x| style(x)) && names.iter().any(|x| field(x)) {
            self.wrong(
                function.span,
                "`:datetime` takes `dateStyle` and `timeStyle`, or the fields it writes \
                 (`month=long day=numeric`), not both",
            );
        }
    }

    fn option(&mut self, function: &str, name: &At<String>, value: &'a At<Operand>) {
        let (at, name) = (name.span, name.as_str());
        let options = help::function(function).map_or(&[][..], |x| x.options);
        let mut takes: Vec<&str> = options.iter().map(|x| x.0).collect();
        takes.sort_unstable();
        if !takes.contains(&name) {
            self.wrong(at, format!("`:{function}` has no option `{name}`"));
            if let (false, Some(x)) = (takes.is_empty(), self.problems.last_mut()) {
                let hint = format!("its options are {}", join(&takes, "and"));
                x.hints.push(hint);
            }
            return;
        }
        let span = value.span;
        let value = match &value.is {
            Operand::Literal(value) => value,
            Operand::Variable(variable) if name == "count" => {
                let count = self.variable(variable, span);
                if !count.unknown && !count.literal && count.param.kind != Kind::Int {
                    let is = type_phrase(count.param);
                    let what = format!("`count` is an `Int`, and `${variable}` is {is}");
                    self.wrong(span, what);
                }
                return;
            }
            Operand::Variable(_) => {
                let what = format!("the option `{name}` takes a literal here, not a variable");
                return self.wrong(span, what);
            }
        };
        let whole = value.parse::<i64>().ok();
        let values = match name {
            "style" => STYLES,
            "currencyDisplay" => &["symbol", "narrowSymbol", "code", "name"],
            "select" => &["plural", "ordinal", "exact"],
            "useGrouping" => &["auto", "always", "never", "min2"],
            "case" if self.language.has_case(value) => return,
            "case" => {
                let of = self.language;
                let hint = match of.declines() {
                    true => of.has(&of.cases()),
                    false => format!(
                        "{}'s nouns have one form, the `nominative`, which `:nomi:noun` writes \
                         when the text names no case",
                        of.name
                    ),
                };
                let what = format!("`{value}` is not a case in {}", of.name);
                return self.say(span, what, hint);
            }
            "count" => {
                if whole.is_none_or(|n| n < 0) {
                    self.wrong(
                        span,
                        format!(
                            "`count` is a whole number of zero or more, or an `Int` parameter, \
                             not `{value}`"
                        ),
                    );
                }
                return;
            }
            _ => match DATE_TIME_OPTIONS.iter().find(|x| x.0 == name) {
                Some((_, values)) => values,
                None => {
                    let least = i64::from(name == "minimumIntegerDigits");
                    if !whole.is_some_and(|n| (least..=20).contains(&n)) {
                        let what =
                            format!("`{name}` is a whole number from {least} to 20, not `{value}`");
                        self.wrong(span, what);
                    }
                    return;
                }
            },
        };
        if !values.contains(&value.as_str()) {
            let values = join(values, "or");
            self.wrong(span, format!("`{name}` is {values}, not `{value}`"));
        }
    }

    fn pattern(&mut self, pattern: &'a [Part]) {
        for part in pattern {
            match part {
                Part::Text(_) => {}
                Part::Expression(expression) => self.placeholder(expression),
                Part::Markup(markup) => self.options_read(&markup.options),
            }
        }
    }

    /// Resolves the variables that options are given.
    fn options_read(&mut self, options: &'a [(At<String>, At<Operand>)]) {
        for (_, value) in options {
            if let Operand::Variable(name) = &value.is {
                self.variable(name, value.span);
            }
        }
    }

    fn placeholder(&mut self, expression: &'a At<Expression>) {
        let span = expression.span;
        let Some(operand) = &expression.operand else {
            let what = "a placeholder formats a value: write `{$name}` or `{|text|}`";
            return self.wrong(span, what);
        };
        let binding = match &operand.is {
            Operand::Literal(value) => {
                self.annotated(Binding::literal(value), expression);
                return;
            }
            Operand::Variable(name) => self.variable(name, operand.span),
        };
        if let Some(function) = &expression.function {
            self.options_read(&function.options);
        }
        let binding = self.annotated(binding, expression);
        match binding.function {
            Some(function) if function.name == "nomi:weekday" => self.say(
                span,
                "`:nomi:weekday` selects by the day of the week and writes nothing",
                "select with it, `.input {$date :nomi:weekday}` then `.match $date`, and write \
                 each day's name in its arm",
            ),
            None if !binding.literal && !binding.unknown && !binding.param.localize => {
                let (name, of) = (&binding.param.name, &binding.param.type_name);
                let is = type_phrase(binding.param);
                self.say(
                    span,
                    format!("`${name}` is {is}, which does not implement `Localize`"),
                    format!(
                        "a placeholder with no function formats its value with `Localize`: \
                         implement `Localize for {of}`, or annotate it, as `{{${name} :string}}` \
                         for an enum"
                    ),
                );
            }
            _ => {}
        }
    }

    fn matcher(&mut self, message: &'a Message) {
        let mut selectors = Vec::new();
        for name in &message.selectors {
            let binding = self.variable(name, name.span);
            if binding.function.is_none() && !binding.unknown {
                self.say(
                    name.span,
                    format!("the selector `${}` has no function to select by", name.is),
                    format!(
                        "declare it with one first, as `.input {{${0} :integer}}` or `.input \
                         {{${0} :string}}`",
                        name.is
                    ),
                );
            }
            selectors.push((name, binding));
        }
        let wanted = selectors.len();
        let is_whole = |variant: &&At<Variant>| variant.keys.len() == wanted;
        let mut seen = BTreeSet::new();
        for variant in &message.variants {
            if !is_whole(&variant) {
                let keys = variant.keys.len();
                let what = format!(
                    "this variant has {keys} {} and the `.match` {wanted} {}",
                    if keys == 1 { "key" } else { "keys" },
                    if wanted == 1 { "selector" } else { "selectors" }
                );
                self.wrong(variant.span, what);
                continue;
            }
            let id = |key: &At<Option<String>>| match &key.is {
                None => "*".to_string(),
                Some(key) => format!("={key}"),
            };
            let id = variant.keys.iter().map(id).collect::<Vec<_>>().join(" ");
            if seen.contains(&id) {
                let keys = id.replace('=', "");
                self.wrong(variant.span, format!("two variants have the keys `{keys}`"));
            }
            seen.insert(id);
            self.pattern(&variant.pattern);
        }
        let whole = || message.variants.iter().filter(is_whole);
        if !whole().any(|variant| variant.keys.iter().all(|key| key.is_none())) {
            let of = &self.signature.name;
            let stars = vec!["*"; wanted].join(" ");
            self.say(
                message.span,
                format!("`{of}` has no variant whose keys are all `*`"),
                format!(
                    "MessageFormat 2 requires one, even where the other arms cover every value: \
                     add `{stars} {{{{...}}}}`"
                ),
            );
        }
        for (i, (name, binding)) in selectors.into_iter().enumerate() {
            let Some(function) = binding.function else {
                continue;
            };
            let keys = whole().filter_map(|variant| {
                let key = &variant.keys[i];
                Some((key.as_deref()?, key.span))
            });
            self.keys(name, function, binding.param, &keys.collect::<Vec<_>>());
        }
    }

    /// Checks the keys that variants have for one selector.
    fn keys(
        &mut self,
        selector: &At<String>,
        function: &At<Function>,
        param: &Param,
        keys: &[(&str, Span)],
    ) {
        let (name, whole) = (selector.as_str(), selector.span);
        let text = &self.signature.name;
        let language = self.language;
        let of = function.name.as_str();
        let (what, instead) = match of {
            "string" if param.kind == Kind::Enum => {
                let of = &param.type_name;
                let arms = Arms {
                    all: &param.variants,
                    unknown: &|key| format!("`{key}` is not a variant of `{of}`"),
                    known: format!("`{of}` has {}", join(&param.variants, "and")),
                    missing: &|variant| {
                        format!(
                            "`{text}` has no `{variant}` arm; `.match ${name}` needs an arm for \
                             every variant of `{of}`"
                        )
                    },
                };
                return self.arms(whole, keys, &arms, |_| true);
            }
            "nomi:weekday" if param.kind == Kind::Date => {
                let arms = Arms {
                    all: &WEEKDAYS,
                    unknown: &|key| format!("`{key}` is not a day of the week"),
                    known: format!("the days are {}", join(&WEEKDAYS, "and")),
                    missing: &|day| {
                        format!(
                            "`{text}` has no `{day}` arm; a `.match` on `${name}`'s day of the \
                             week that names one day needs all seven"
                        )
                    },
                };
                return self.arms(whole, keys, &arms, |named| named > 0);
            }
            "nomi:gender" if param.kind == Kind::Noun => {
                let of = &language.name;
                if language.genders().is_empty() {
                    let what = format!(
                        "{of} nouns have no grammatical gender, so `{text}` cannot select on \
                         `${name}`'s"
                    );
                    let hint = "select on a gender only in a translation into a language whose \
                                nouns have one";
                    return self.say(whole, what, hint);
                }
                let arms = Arms {
                    all: language.genders(),
                    unknown: &|key| format!("`{key}` is not a gender in {of}"),
                    known: language.has(language.genders()),
                    missing: &|_| String::new(),
                };
                return self.arms(whole, keys, &arms, |_| false);
            }
            "integer" | "number" | "percent" => {
                return self.plural_keys(whole, function, param, keys)
            }
            "nomi:list" if param.kind == Kind::List => {
                return self.plural_keys(whole, function, param, keys)
            }
            "nomi:noun" => (
                "a noun",
                format!("select on the noun's gender with `.input {{${name} :nomi:gender}}`"),
            ),
            "currency" => (
                "an amount",
                "select on a count instead, as `.input {$count :integer}`".to_string(),
            ),
            "date" | "time" | "datetime" => (
                "a calendar value",
                format!("select by the day of the week with `.input {{${name} :nomi:weekday}}`"),
            ),
            _ => return,
        };
        let what = format!("`:{of}` writes {what} and selects nothing");
        self.say(whole, what, instead);
    }

    /// Checks that `keys` are of `arms`, and that each of those has one when
    /// `needed` says so of how many have.
    fn arms(
        &mut self,
        whole: Span,
        keys: &[(&str, Span)],
        arms: &Arms<impl AsRef<str>>,
        needed: impl Fn(usize) -> bool,
    ) {
        let mut named = BTreeSet::new();
        for &(key, span) in keys {
            if arms.all.iter().any(|x| x.as_ref() == key) {
                named.insert(key);
            } else {
                self.say(span, (arms.unknown)(key), arms.known.clone());
            }
        }
        if needed(named.len()) {
            let all = arms.all.iter().map(AsRef::as_ref);
            for arm in all.filter(|x| !named.contains(x)) {
                self.wrong(whole, (arms.missing)(arm));
            }
        }
    }

    /// Checks the keys of a selector by a plural category.
    fn plural_keys(
        &mut self,
        whole: Span,
        function: &At<Function>,
        param: &Param,
        keys: &[(&str, Span)],
    ) {
        let language = self.language;
        let mode = function.literal("select").unwrap_or("plural");
        let named = keys.iter().filter(|key| !is_number(key.0));
        if mode == "exact" {
            for (key, span) in named {
                let what =
                    format!("`{key}` is not a number, and `select=exact` matches numbers only");
                self.wrong(*span, what);
            }
            return;
        }
        let Some(Keys::Plural {
            rules,
            ordinal,
            integers,
        }) = language.plural(function, param)
        else {
            return self.say(
                function.span,
                "a `Float` cannot select a plural category: its category depends on the digits \
                 it shows, which a `Float` does not keep",
                format!(
                    "make `${}` a `Decimal`, or format it with `:integer`",
                    param.name
                ),
            );
        };
        let mode = if ordinal { "ordinal" } else { "plural" };
        let categories = rules.categories();
        for (key, span) in named.filter(|key| !categories.contains(&key.0)) {
            let of = &language.name;
            let what = format!("`{key}` is not a {mode} category in {of}");
            self.say(*span, what, language.has(&categories));
        }
        for category in needed(rules, integers) {
            if keys.iter().any(|key| key.0 == category) {
                continue;
            }
            let examples = examples(rules, category, integers);
            let selects = if examples.len() > 1 {
                "select"
            } else {
                "selects"
            };
            let what = format!(
                "`{}` has no `{category}` arm; {} {selects} `{category}` in {}",
                self.signature.name,
                join_plain(&examples, "and"),
                language.name
            );
            self.wrong(whole, what);
        }
    }
}

/// The names that the keys of a selector are of, and what is said of a key.
struct Arms<'a, T> {
    all: &'a [T],
    unknown: &'a dyn Fn(&str) -> String,
    /// What there is, said beside a key that is none of them.
    known: String,
    missing: &'a dyn Fn(&str) -> String,
}

/// The categories that need an arm: `*` is for `other`, and a category may be
/// of no whole number.
pub(crate) fn needed(rules: &PluralRules, integers: bool) -> Vec<&'static str> {
    let mut out = rules.categories();
    let is_some = |x: &str| !integers || !examples(rules, x, true).is_empty();
    out.retain(|x| *x != "other" && is_some(x));
    out
}

/// What a variable that is no parameter holds.
static NOTHING: Param = param_of(Kind::Other);

const fn param_of(kind: Kind) -> Param {
    Param {
        name: String::new(),
        kind,
        type_name: String::new(),
        variants: Vec::new(),
        localize: false,
    }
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
    static INT: Param = param_of(Kind::Int);
    static DECIMAL: Param = param_of(Kind::Decimal);
    static STRING: Param = param_of(Kind::String);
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
pub(crate) fn examples(rules: &PluralRules, category: &str, whole: bool) -> Vec<String> {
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
