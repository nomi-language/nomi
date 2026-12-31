//! Writing a phrase and a noun in a locale (internal/mf2, format.go, and
//! internal/stdphraseformat).

use std::borrow::Cow;
use std::collections::BTreeMap;

use nomi_locale::{
    civil_format_fields, civil_format_style, currency_digits_of, likely_script, locale_fallbacks,
    money_format_raw, number_format, Civil, Data, Grouping, NumberStyle, Parts, PluralRules,
};
use nomi_num::float::parse_float;
use nomi_zones::civil::{read_date, read_naive, read_offset, read_time, Date, Naive, Time};

use crate::check::{literal_kind, NOMINATIVE, WEEKDAYS};
use crate::message::{is_number, Expression, Function, Message, Operand, Part, Pattern};
use crate::table::{Kind, NounForms, NounTable, PhraseTable, Translations, COUNT};

/// What a table that does not read is written as: MessageFormat 2's fallback
/// for what cannot be formatted, since formatting does not fail.
const FALLBACK: &str = "{\u{fffd}}";

/// The two locales that show the source text changed: accented, padded and
/// in brackets, and mirrored from right to left.
#[derive(Clone, Copy, PartialEq)]
enum Pseudo {
    Accents,
    Mirror,
}

impl Pseudo {
    fn of(locale: &str) -> Option<Pseudo> {
        match locale {
            "en-XA" => Some(Pseudo::Accents),
            "ar-XB" => Some(Pseudo::Mirror),
            _ => None,
        }
    }
}

/// One argument of a phrase.
#[derive(Clone, Debug, Default)]
struct Value {
    kind: Kind,
    /// A number, or how many items a list has, as a Decimal's text.
    number: String,
    /// What `:string` writes, a date's or a time's ISO 8601 text, or a
    /// currency's text.
    key: String,
    /// What a placeholder with no function writes, or a noun's table.
    text: String,
}

/// A value and the function that a declaration or a placeholder gives it.
#[derive(Clone)]
struct Resolved<'a> {
    /// The argument it is, or a literal in bars.
    name: String,
    value: Value,
    function: Option<&'a Function>,
}

/// `Phrase.format`: the phrase `table` in `locale`, with `catalogs`, which
/// `load_raw` encoded, before the program's own texts. An argument is its
/// kind, its number, its key and its text in the locale, each at its place in
/// `kinds`, `numbers`, `keys` and `texts`.
#[allow(clippy::too_many_arguments)]
pub fn format_raw<S: AsRef<str>>(
    data: &Data,
    table: &str,
    locale: &str,
    catalogs: &[S],
    kinds: &[i64],
    numbers: &[S],
    keys: &[S],
    texts: &[S],
) -> String {
    let Some(table) = PhraseTable::read(table) else {
        return FALLBACK.to_string();
    };
    let catalogs = catalogs.iter();
    let catalogs = catalogs.filter_map(|catalog| Translations::read(catalog.as_ref()));
    let catalogs: Vec<Translations> = catalogs.collect();
    let pseudo = Pseudo::of(locale);
    let chain = match pseudo {
        Some(_) => Vec::new(),
        None => locale_fallbacks(data, locale),
    };
    let translated = chain.iter().find_map(|tag| {
        let mut loaded = catalogs.iter().filter(|catalog| catalog.locale == *tag);
        let read = |text: &str| Message::read(text).ok();
        let found = loaded.find_map(|catalog| read(catalog.phrases.get(&table.name)?));
        let message = found.or_else(|| read(&table.text(data, tag)?))?;
        Some((tag.as_str(), message))
    });
    let source = || {
        let message = Message::read(table.texts.get(&table.source)?).ok()?;
        Some((table.source.as_str(), message))
    };
    let Some((text_locale, message)) = translated.or_else(source) else {
        return FALLBACK.to_string();
    };
    let mut arguments = BTreeMap::new();
    for (i, (param, kind)) in table.signature.params.iter().zip(kinds).enumerate() {
        let at = |list: &[S]| list.get(i).map_or("", S::as_ref).to_string();
        let value = argument(*kind, at(numbers), at(keys), at(texts));
        arguments.insert(param.name.as_str(), value);
    }
    let writer = Writer::new(data, &catalogs, locale, &table.source, text_locale, pseudo);
    writer.finish(writer.message(&message, &arguments))
}

/// A noun's `Localize`: the nominative of the noun `table` for one thing, in
/// the nearest locale of `locale`'s fallbacks that translates it.
pub fn noun_raw(data: &Data, table: &str, locale: &str) -> String {
    let Some(noun) = NounTable::read(table) else {
        return FALLBACK.to_string();
    };
    let pseudo = Pseudo::of(locale);
    let text_locale = pseudo.map_or(locale, |_| &noun.source);
    let writer = Writer::new(data, &[], locale, &noun.source, text_locale, pseudo);
    writer.finish(writer.noun(table, NOMINATIVE, "1"))
}

/// An argument of the kind that std's `argument_kind` numbers.
fn argument(kind: i64, number: String, key: String, text: String) -> Value {
    let (kind, number) = match kind {
        0 => (Kind::Int, number),
        1 => {
            let plain = parse_float(&number).map(|f| f.to_string());
            (Kind::Float, plain.unwrap_or(number))
        }
        2 => (Kind::Decimal, number),
        3 => (Kind::String, number),
        4 => (Kind::Enum, number),
        6 => (Kind::Noun, number),
        7 => (Kind::List, number),
        8 => (Kind::Date, number),
        9 => (Kind::Money, number),
        10 => (Kind::Time, number),
        11 => (Kind::DateTime, number),
        _ => (Kind::Other, number),
    };
    Value {
        kind,
        number,
        key,
        text,
    }
}

/// Writes messages for one reader.
#[derive(Clone)]
struct Writer<'a> {
    data: &'a Data,
    catalogs: &'a [Translations],
    /// The locale that numbers and dates are written in.
    locale: &'a str,
    /// The locale of the phrase's text, which its nouns are written in.
    text_locale: &'a str,
    /// The locale whose rules pick a plural category.
    plurals: &'a str,
    pseudo: Option<Pseudo>,
    /// Whether the reader's locale is written from right to left.
    mirrored: bool,
}

impl<'a> Writer<'a> {
    fn new(
        data: &'a Data,
        catalogs: &'a [Translations],
        reader: &'a str,
        source: &'a str,
        text_locale: &'a str,
        pseudo: Option<Pseudo>,
    ) -> Writer<'a> {
        let locale = pseudo.map_or(reader, |_| source);
        Writer {
            data,
            catalogs,
            locale,
            text_locale,
            plurals: plural_locale(data, locale, text_locale),
            pseudo,
            mirrored: match pseudo {
                Some(pseudo) => pseudo == Pseudo::Mirror,
                None => right_to_left(reader),
            },
        }
    }

    /// Pads and brackets a whole text in the accented locale.
    fn finish(&self, text: String) -> String {
        if self.pseudo != Some(Pseudo::Accents) {
            return text;
        }
        // About a third of the length, as translations into longer languages
        // are.
        const WORDS: [&str; 10] = [
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        ];
        let wanted = text.chars().count().div_ceil(3);
        let mut padding = String::new();
        for word in WORDS.iter().cycle() {
            if padding.len() >= wanted {
                break;
            }
            padding = padding + " " + word;
        }
        format!("[{text}{padding}]")
    }

    fn message(&self, message: &Message, arguments: &BTreeMap<&str, Value>) -> String {
        let mut scope = Scope {
            arguments,
            declared: BTreeMap::new(),
        };
        for declaration in &message.declarations {
            if let Some(value) = scope.resolve(&declaration.value) {
                scope.declared.insert(&declaration.name, value);
            }
        }
        match message.selectors[..] {
            [] => self.pattern(&message.pattern, &scope),
            _ => match self.choose(message, &scope) {
                Some(pattern) => self.pattern(pattern, &scope),
                None => String::new(),
            },
        }
    }

    fn pattern(&self, pattern: &Pattern, scope: &Scope) -> String {
        let mut out = String::new();
        for part in pattern {
            match part {
                Part::Text(text) => match self.pseudo {
                    None => out.push_str(text),
                    Some(Pseudo::Accents) => out.extend(text.chars().map(accented)),
                    Some(Pseudo::Mirror) => {
                        out.push_str(&format!("\u{202e}{text}\u{202c}"));
                    }
                },
                Part::Expression(expression) => {
                    let text = self.placeholder(expression, scope);
                    if self.mirrored {
                        out.push_str(&format!("\u{2068}{text}\u{2069}"));
                    } else {
                        out.push_str(&text);
                    }
                }
                Part::Markup(_) => {}
            }
        }
        out
    }

    /// The variant whose keys fit the selectors best, by the first selector
    /// before the ones after it.
    fn choose<'m>(&self, message: &'m Message, scope: &Scope<'m>) -> Option<&'m Pattern> {
        let selectors = message.selectors.iter().enumerate();
        let fitting = selectors.map(|(i, name)| {
            let keys = message
                .variants
                .iter()
                .filter_map(|v| v.keys.get(i)?.as_deref());
            let value = scope.variable(name);
            value.map_or(Vec::new(), |value| {
                self.fitting(&value, &keys.collect::<Vec<_>>())
            })
        });
        let fitting: Vec<Vec<&str>> = fitting.collect();
        let variants = message.variants.iter();
        let whole = variants.filter(|variant| variant.keys.len() == fitting.len());
        let ranked = whole.filter_map(|variant| {
            let ranks = variant
                .keys
                .iter()
                .zip(&fitting)
                .map(|(key, fitting)| match &key.is {
                    Some(key) => fitting.iter().position(|fits| fits == key),
                    None => Some(fitting.len()),
                });
            Some((ranks.collect::<Option<Vec<_>>>()?, &variant.pattern))
        });
        let best = ranked.min_by(|(a, _), (b, _)| a.cmp(b));
        best.map(|(_, pattern)| pattern)
    }

    /// The keys that fit a value, best first.
    fn fitting<'m>(&self, resolved: &Resolved, keys: &[&'m str]) -> Vec<&'m str> {
        let Some(function) = resolved.function else {
            return Vec::new();
        };
        let value = &resolved.value;
        let only = |wanted: &str| {
            let equal = keys.iter().filter(|key| **key == wanted);
            equal.take(1).copied().collect()
        };
        match function.name.as_str() {
            "string" => only(&value.key),
            "nomi:gender" => match self.gender(&value.text) {
                Some(gender) if !gender.is_empty() => only(&gender),
                _ => Vec::new(),
            },
            "nomi:weekday" => match read_date(&value.key) {
                // The days count from Sunday.
                Ok(date) => only(WEEKDAYS[(date.day_of_week() as usize + 6) % 7]),
                Err(_) => Vec::new(),
            },
            "integer" | "number" | "percent" | "nomi:list" => {
                let number = operand(value, function);
                let is = |key: &&&str| is_number(key) && same_number(key, &number);
                let mut fitting: Vec<&str> = keys.iter().filter(is).copied().collect();
                let mode = function.literal("select").unwrap_or("plural");
                if mode != "exact" {
                    let rules = PluralRules::of(self.data, self.plurals, mode == "ordinal");
                    let unsigned = number.strip_prefix('+').unwrap_or(&number);
                    let category = rules.category(unsigned);
                    fitting.extend(keys.iter().filter(|key| **key == category));
                }
                fitting
            }
            _ => Vec::new(),
        }
    }

    fn placeholder(&self, expression: &Expression, scope: &Scope) -> String {
        let Some(Resolved {
            name: of,
            value,
            function,
        }) = scope.resolve(expression)
        else {
            return match expression.operand.as_deref() {
                Some(Operand::Variable(name)) => format!("{{${name}}}"),
                _ => FALLBACK.to_string(),
            };
        };
        let name = function.map(|f| f.name.as_str());
        match (name, function, value.kind) {
            (Some("nomi:noun"), Some(function), Kind::Noun) => {
                let count = match function.option("count") {
                    Some(Operand::Literal(count)) => Some(count.clone()),
                    Some(Operand::Variable(name)) => scope
                        .variable(name)
                        .map(|count| count.value.number)
                        .filter(|count| !count.is_empty()),
                    None => None,
                };
                let case = function.literal("case").unwrap_or(NOMINATIVE);
                self.noun(&value.text, case, count.as_deref().unwrap_or("1"))
            }
            (None | Some("nomi:gender"), _, Kind::Noun) => self.noun(&value.text, NOMINATIVE, "1"),
            (Some("string"), ..) => value.key,
            (Some("integer" | "number" | "percent"), Some(function), kind) => {
                self.number(&operand(&value, function), &number_style(function, kind))
            }
            (Some("currency"), Some(function), Kind::Money) => self.money(&value, function),
            (Some("date" | "time" | "datetime"), Some(function), kind) if kind.is_calendar() => {
                self.date(&value, function)
            }
            // A value's `Localize`, or the items that the locale joined.
            (None, ..) | (Some("nomi:list"), _, Kind::List) => value.text,
            // A function that does not take the value, which no text that the
            // compiler checked has.
            _ => format!("{{{of}}}"),
        }
    }

    fn number(&self, number: &str, style: &NumberStyle) -> String {
        number_format(self.data, self.locale, number, style)
    }

    fn money(&self, value: &Value, function: &Function) -> String {
        let code = value.key.split(':').next().unwrap_or_default();
        let digits = currency_digits_of(self.data, &value.key);
        let display = match function.literal("currencyDisplay") {
            Some("narrowSymbol") => 1,
            Some("code") => 2,
            Some("name") => 3,
            _ => 0,
        };
        money_format_raw(
            self.data,
            self.locale,
            &value.number,
            code,
            &digits.into(),
            code == value.key,
            display,
            false,
        )
    }

    fn date(&self, value: &Value, function: &Function) -> String {
        let Some(civil) = civil(value) else {
            return format!("{{{}}}", value.key);
        };
        let skeleton = skeleton(function);
        if !skeleton.is_empty() {
            return civil_format_fields(self.data, self.locale, &civil, &skeleton);
        }
        let of = |name| function.literal(name);
        let (date, time) = match function.name.as_str() {
            "date" => (of("style").or(Some("medium")), None),
            "time" => (None, of("style").or(Some("short"))),
            _ => {
                let (date, time) = match (of("dateStyle"), of("timeStyle")) {
                    (None, None) => (Some("medium"), Some("short")),
                    styles => styles,
                };
                // A value has no part that its type lacks.
                (
                    date.filter(|_| value.kind != Kind::Time),
                    time.filter(|_| value.kind != Kind::Date),
                )
            }
        };
        let style = format!("{}/{}", date.unwrap_or("-"), time.unwrap_or("-"));
        civil_format_style(self.data, self.locale, &civil, &style)
    }

    /// The noun of a table in the locale of the text, and that locale: the
    /// nearest of its fallbacks that translates the noun, or the source.
    fn noun_at<'n>(&self, noun: &'n NounTable) -> (String, Option<Cow<'n, NounForms>>)
    where
        'a: 'n,
    {
        let chain = match self.pseudo {
            Some(_) => Vec::new(),
            None => locale_fallbacks(self.data, self.text_locale),
        };
        for tag in chain.into_iter().take_while(|tag| *tag != noun.source) {
            let loaded = self.catalogs.iter().filter(|catalog| catalog.locale == tag);
            let mut found = loaded.filter_map(|catalog| catalog.nouns.get(&noun.name));
            let found = found.next().map(Cow::Borrowed);
            if let Some(forms) = found.or_else(|| noun.forms(self.data, &tag)) {
                return (tag, Some(forms));
            }
        }
        let source = noun.nouns.get(&noun.source).map(Cow::Borrowed);
        (noun.source.clone(), source)
    }

    fn gender(&self, table: &str) -> Option<String> {
        let noun = NounTable::read(table)?;
        self.noun_at(&noun).1.map(|forms| forms.gender.clone())
    }

    /// Writes a noun in a case for `count` things. A form that is not there,
    /// which no table of the compiler's lacks, is the nominative, or the
    /// source's.
    fn noun(&self, table: &str, case: &str, count: &str) -> String {
        let Some(noun) = NounTable::read(table) else {
            return FALLBACK.to_string();
        };
        let near = self.noun_at(&noun);
        let source = noun.nouns.get(&noun.source).map(Cow::Borrowed);
        let source = (noun.source.clone(), source);
        for (locale, forms) in [near, source] {
            let form = |case| Message::read(forms.as_ref()?.forms.get(case)?).ok();
            let Some(message) = form(case).or_else(|| form(NOMINATIVE)) else {
                continue;
            };
            let writer = Writer {
                plurals: plural_locale(self.data, self.locale, &locale),
                ..self.clone()
            };
            let plain = NumberStyle {
                percent: false,
                grouping: Grouping::Auto,
                min_integer: 1,
                min_fraction: 0,
                max_fraction: None,
            };
            let count = Value {
                kind: Kind::Int,
                number: count.to_string(),
                text: self.number(count, &plain),
                key: String::new(),
            };
            return writer.message(&message, &BTreeMap::from([(COUNT, count)]));
        }
        FALLBACK.to_string()
    }
}

/// The variables a message reads.
struct Scope<'a> {
    arguments: &'a BTreeMap<&'a str, Value>,
    declared: BTreeMap<&'a str, Resolved<'a>>,
}

impl<'a> Scope<'a> {
    fn variable(&self, name: &str) -> Option<Resolved<'a>> {
        let argument = || {
            Some(Resolved {
                name: name.to_string(),
                value: self.arguments.get(name)?.clone(),
                function: None,
            })
        };
        self.declared.get(name).cloned().or_else(argument)
    }

    fn resolve(&self, expression: &'a Expression) -> Option<Resolved<'a>> {
        let resolved = match expression.operand.as_deref()? {
            Operand::Variable(name) => self.variable(name)?,
            Operand::Literal(text) => {
                let kind = literal_kind(text);
                Resolved {
                    name: format!("|{text}|"),
                    value: Value {
                        kind,
                        number: match kind {
                            Kind::String => String::new(),
                            _ => plain_number(text),
                        },
                        key: text.clone(),
                        text: text.clone(),
                    },
                    function: None,
                }
            }
        };
        Some(Resolved {
            function: expression.function.as_deref().or(resolved.function),
            ..resolved
        })
    }
}

/// The locale whose plural rules pick a variant of a text: the reader's, when
/// the text is in the reader's language, and else the text's, whose keys are
/// that language's categories.
fn plural_locale<'a>(data: &Data, reader: &'a str, text: &'a str) -> &'a str {
    match locale_fallbacks(data, reader).iter().any(|tag| tag == text) {
        true => reader,
        false => text,
    }
}

fn right_to_left(locale: &str) -> bool {
    const SCRIPTS: [&str; 11] = [
        "Arab", "Hebr", "Thaa", "Syrc", "Nkoo", "Adlm", "Rohg", "Mand", "Samr", "Mend", "Yezi",
    ];
    likely_script(locale).is_some_and(|script| SCRIPTS.contains(&script.as_str()))
}

fn accented(c: char) -> char {
    const PLAIN: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const ACCENTED: &str = "åƀçðéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýžÅƁÇÐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ";
    let at = PLAIN.find(c);
    at.and_then(|at| ACCENTED.chars().nth(at)).unwrap_or(c)
}

/// A number literal without its exponent.
fn plain_number(literal: &str) -> String {
    let written_out = |text| parse_float(text).map(|f| f.to_string());
    let exponent = Some(literal).filter(|text| text.contains(['e', 'E']));
    exponent
        .and_then(written_out)
        .unwrap_or_else(|| literal.to_string())
}

/// Whether two decimal texts are of one value.
fn same_number(a: &str, b: &str) -> bool {
    parse_float(a).is_some_and(|a| Some(a) == parse_float(b))
}

/// The number, as a Decimal's text, that a value is written and selects by:
/// cut to a whole one, or times 100, with the zeros its options add.
fn operand(value: &Value, function: &Function) -> String {
    let number = match value.number.as_str() {
        "" => "0",
        number => number,
    };
    let mut number = match function.name.as_str() {
        "integer" => match number.split('.').next() {
            Some("-0") | None => "0".to_string(),
            Some(whole) => whole.to_string(),
        },
        "percent" => times_hundred(number),
        _ => number.to_string(),
    };
    let least = function.literal("minimumFractionDigits");
    if let Some(least) = least.and_then(|least| least.parse::<usize>().ok()) {
        let has = number.split_once('.').map_or(0, |(_, digits)| digits.len());
        if has == 0 && least > 0 {
            number.push('.');
        }
        number += &"0".repeat(least.saturating_sub(has));
    }
    number
}

fn times_hundred(number: &str) -> String {
    let unsigned = number.strip_prefix('-');
    let (whole, fraction) = unsigned
        .unwrap_or(number)
        .split_once('.')
        .unwrap_or((unsigned.unwrap_or(number), ""));
    let fraction = format!("{fraction:0<2}");
    let (moved, fraction) = fraction.split_at(2);
    let digits = format!("{whole}{moved}");
    let mut out = match digits.trim_start_matches('0') {
        "" => "0".to_string(),
        digits => digits.to_string(),
    };
    if !fraction.is_empty() {
        out = out + "." + fraction;
    }
    if unsigned.is_some() && out.contains(|c| c != '0' && c != '.') {
        out.insert(0, '-');
    }
    out
}

fn number_style(function: &Function, kind: Kind) -> NumberStyle {
    let percent = function.name == "percent";
    let mut style = NumberStyle {
        percent,
        grouping: Grouping::Auto,
        min_integer: 1,
        min_fraction: 0,
        max_fraction: match kind {
            _ if percent || function.name == "integer" => Some(0),
            Kind::Float => Some(3),
            _ => None,
        },
    };
    for (name, value) in &function.options {
        let Operand::Literal(value) = &value.is else {
            continue;
        };
        let digits = value.parse().unwrap_or(0);
        match name.as_str() {
            "useGrouping" => {
                style.grouping = match value.as_str() {
                    "never" => Grouping::Never,
                    "min2" => Grouping::Min2,
                    _ => Grouping::Auto,
                }
            }
            "minimumIntegerDigits" => style.min_integer = digits,
            // The later of the two bounds moves the other.
            "minimumFractionDigits" => {
                style.min_fraction = digits;
                style.max_fraction = style.max_fraction.map(|most| most.max(digits));
            }
            "maximumFractionDigits" => {
                style.max_fraction = Some(digits);
                style.min_fraction = style.min_fraction.min(digits);
            }
            _ => {}
        }
    }
    style
}

/// The CLDR skeleton that the field options of `:datetime` name, in the order
/// a skeleton has, or "" when they name no field: `MMMMEEEEd` for
/// `weekday=long month=long day=numeric`.
fn skeleton(function: &Function) -> String {
    const FIELDS: [(&str, char); 9] = [
        ("era", 'G'),
        ("year", 'y'),
        ("month", 'M'),
        ("weekday", 'E'),
        ("day", 'd'),
        ("hour", 'j'),
        ("minute", 'm'),
        ("second", 's'),
        ("fractionalSecondDigits", 'S'),
    ];
    if function.name != "datetime" {
        return String::new();
    }
    let cycle = match function.literal("hourCycle") {
        Some("h11") => 'K',
        Some("h12") => 'h',
        Some("h23") => 'H',
        Some("h24") => 'k',
        _ => 'j',
    };
    let mut out = String::new();
    for (name, letter) in FIELDS {
        let letters = match (function.literal(name), name) {
            (Some("long"), _) => 4,
            (Some("short"), "era") => 1,
            (Some("short" | "3"), _) => 3,
            (Some("narrow"), _) => 5,
            (Some("numeric" | "1"), _) => 1,
            (Some("2-digit" | "2"), _) => 2,
            _ => 0,
        };
        let letter = if letter == 'j' { cycle } else { letter };
        out.extend(std::iter::repeat_n(letter, letters));
    }
    out
}

/// What of the locale data the texts of the phrase `table` read beside what
/// [`format_raw`] does for every phrase, and the skeletons that they write dates
/// with.
pub fn reads(table: &str) -> (Parts, Vec<String>) {
    let (mut parts, mut skeletons) = (Parts::default(), Vec::new());
    let table = PhraseTable::read(table);
    let texts = table.iter().flat_map(|x| x.texts.values());
    for message in texts.filter_map(|x| Message::read(x).ok()) {
        for function in message.expressions().filter_map(|x| x.is.function.as_ref()) {
            match function.name.as_str() {
                "currency" => {
                    parts |= Parts::CURRENCIES | Parts::CURRENCY_CODES;
                    // A `$variable` may hold any of them.
                    let display = function.option("currencyDisplay");
                    if display.is_some()
                        && function
                            .literal("currencyDisplay")
                            .is_none_or(|x| x == "name")
                    {
                        parts |= Parts::CURRENCY_NAMES | Parts::PLURALS;
                    }
                }
                "date" | "time" | "datetime" => {
                    parts |= Parts::DATES;
                    skeletons.extend(Some(skeleton(function)).filter(|x| !x.is_empty()));
                }
                _ => {}
            }
        }
    }
    (parts, skeletons)
}

/// What the text of a catalog that a program loads while it runs can read, which
/// is what any text can.
pub fn reads_of_a_catalog() -> Parts {
    let names = Parts::CURRENCY_NAMES | Parts::PLURALS;
    let amounts = Parts::CURRENCIES | Parts::CURRENCY_CODES | names;
    amounts | Parts::DATES | Parts::SKELETONS
}

/// The date and the time that a value's ISO 8601 text gives.
fn civil(value: &Value) -> Option<Civil> {
    let text = value.key.as_str();
    let (date, time, offset) = match value.kind {
        Kind::Date => (Some(read_date(text).ok()?), None, None),
        Kind::Time => (None, Some(read_time(text).ok()?), None),
        _ => {
            // The zone after the offset says nothing that is written.
            let text = text.split('[').next().unwrap_or(text);
            let (naive, offset) = match read_offset(text) {
                Ok(at) => (at.wall(), Some(at.seconds)),
                Err(_) => (read_naive(text).ok()?, None),
            };
            let Naive { date, time } = naive;
            (Some(date), Some(time), offset)
        }
    };
    let has = [date.is_some(), time.is_some(), offset.is_some()];
    let has = (0..).zip(has).map(|(bit, has)| i64::from(has) << bit).sum();
    let Date { year, month, day } = date.unwrap_or(Date {
        year: 1970i64.into(),
        month: 1,
        day: 1,
    });
    let Time {
        hour,
        minute,
        second,
        nanosecond,
    } = time.unwrap_or(Time {
        hour: 0,
        minute: 0,
        second: 0,
        nanosecond: 0,
    });
    let offset = offset.unwrap_or(0);
    let fields = [month, day, hour, minute, second, nanosecond, offset, has];
    Civil::of(&year, &fields).ok()
}
