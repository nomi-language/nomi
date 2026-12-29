//! What an editor says of a place in a text (internal/lsp, phrase_hover.go):
//! what a function, an option and a keyword do, what a variable is, and which
//! values a key of a variant is for.

use nomi_locale::{Data, PluralRules};

use crate::check::{examples, Checker, Keys, Language, DATE_TIME_OPTIONS};
use crate::message::{is_number, pieces, Message, Piece, PieceKind};
use crate::problem::{join, Span};
use crate::table::{Kind, Param, Signature};

/// A function that a text may call.
pub(crate) struct FunctionHelp {
    /// With its namespace, and without its colon.
    pub name: &'static str,
    /// What a placeholder with it writes.
    writes: &'static str,
    takes: &'static str,
    /// How a `.match` picks an arm by it, when it does.
    selects: &'static str,
    pub options: &'static [(&'static str, Does)],
}

/// What an option does.
pub(crate) enum Does {
    Says(&'static str),
    /// It writes this part of a date or a time, as one of
    /// [`DATE_TIME_OPTIONS`].
    Writes(&'static str),
}

const SELECT: (&str, Does) = ("select", Does::Says("How the value selects under `.match`: `plural` (the default) by its plural category, `ordinal` by its ordinal category (1st, 2nd, 3rd), `exact` by its exact value alone."));
const GROUPING: (&str, Does) = ("useGrouping", Does::Says("Whether the number is written with grouping separators (`1,234`): `auto` (the default) as the locale writes it, `always`, `never`, or `min2`, only from five digits on."));
const INTEGER_DIGITS: (&str, Does) = ("minimumIntegerDigits", Does::Says("The fewest integer digits written, padded with zeros: `minimumIntegerDigits=2` writes 5 as `05`. From 1 to 20."));
const LEAST_DIGITS: (&str, Does) = ("minimumFractionDigits", Does::Says("The fewest fraction digits written, padded with zeros. From 0 to 20. The padded digits count for the plural category: in English `1` is `one` and `1.0` is `other`."));
const MOST_DIGITS: (&str, Does) = ("maximumFractionDigits", Does::Says("The most fraction digits written; the number is rounded half to even to them. From 0 to 20."));

/// The functions that Nomi writes with, and what the options of each do.
pub(crate) const FUNCTIONS: &[FunctionHelp] = &[
    FunctionHelp {
        name: "string",
        writes: "Writes a `String` as it is, or the name of an enum's variant.",
        takes: "`String`, or an enum whose variants carry nothing",
        selects: "by the exact value: a `String` by its text, an enum by its variant's name. A text that selects by an enum needs an arm for each variant.",
        options: &[],
    },
    FunctionHelp {
        name: "number",
        writes: "Writes a number with the locale's digits, separators and grouping.",
        takes: "`Int`, `Float` or `Decimal`",
        selects: "by the number's plural category in the locale (`one`, `few`, `other`, ...). A key that is a number (`0`) matches that value exactly and wins over a category.",
        options: &[SELECT, GROUPING, INTEGER_DIGITS, LEAST_DIGITS, MOST_DIGITS],
    },
    FunctionHelp {
        name: "integer",
        writes: "Writes a number as a whole number, its fraction cut off, with the locale's digits, separators and grouping.",
        takes: "`Int`",
        selects: "by the number's plural category in the locale (`one`, `few`, `other`, ...). A key that is a number (`0`) matches that value exactly and wins over a category. Only the categories some whole number is in need an arm.",
        options: &[SELECT, GROUPING, INTEGER_DIGITS],
    },
    FunctionHelp {
        name: "percent",
        writes: "Writes a number times 100 as a percentage in the locale: `0.25` is `25%`.",
        takes: "`Int`, `Float` or `Decimal`",
        selects: "by the plural category of the number times 100, as `:number` does.",
        options: &[SELECT, GROUPING, INTEGER_DIGITS, LEAST_DIGITS, MOST_DIGITS],
    },
    FunctionHelp {
        name: "currency",
        writes: "Writes a `Money`'s amount with its currency, as `Money.format` does.",
        takes: "`Money` (std::money)",
        selects: "",
        options: &[("currencyDisplay", Does::Says("How the currency is shown: `symbol` (the default, `$`), `narrowSymbol`, `code` (`USD`) or `name` (`US dollars`)."))],
    },
    FunctionHelp {
        name: "date",
        writes: "Writes the date of a calendar value at a style.",
        takes: "`Date`, `NaiveDateTime` or `DateTime` (std::calendar)",
        selects: "",
        options: &[("style", Does::Says("How much of the date is written: `full`, `long`, `medium` (the default) or `short`."))],
    },
    FunctionHelp {
        name: "time",
        writes: "Writes the time of day of a calendar value at a style.",
        takes: "`Time`, `NaiveDateTime` or `DateTime` (std::calendar)",
        selects: "",
        options: &[("style", Does::Says("How much of the time is written: `full`, `long`, `medium` or `short` (the default)."))],
    },
    FunctionHelp {
        name: "datetime",
        writes: "Writes a calendar value at its `dateStyle` and `timeStyle`, or by the fields its options name; with neither, the date at `medium` and the time at `short`.",
        takes: "`Date`, `Time`, `NaiveDateTime` or `DateTime` (std::calendar)",
        selects: "",
        options: &[
            ("dateStyle", Does::Says("How much of the date is written: `full`, `long`, `medium` or `short`. Not beside the fields.")),
            ("timeStyle", Does::Says("How much of the time of day is written: `full`, `long`, `medium` or `short`. Not beside the fields.")),
            ("weekday", Does::Writes("day of the week")),
            ("era", Does::Writes("era")),
            ("year", Does::Writes("year")),
            ("month", Does::Writes("month")),
            ("day", Does::Writes("day of the month")),
            ("hour", Does::Writes("hour")),
            ("minute", Does::Writes("minute")),
            ("second", Does::Writes("second")),
            ("fractionalSecondDigits", Does::Writes("fraction of the second")),
            ("hourCycle", Does::Says("The clock the hour is written on: `h11` and `h12` (12 hours), `h23` and `h24` (24 hours). The locale's own when left out.")),
        ],
    },
    FunctionHelp {
        name: "nomi:noun",
        writes: "Writes a `Noun` in the form for its case and count, from the noun's text in the locale of this text.",
        takes: "`Noun`",
        selects: "",
        options: &[
            ("case", Does::Says("The grammatical case the noun is written in: one of the locale's cases, `nominative` when left out. A catalog gives each noun a form per case.")),
            ("count", Does::Says("How many of the noun: a whole number or an `Int` parameter, 1 when left out. It is the `$count` the noun's text selects its plural form by.")),
        ],
    },
    FunctionHelp {
        name: "nomi:gender",
        writes: "Selects by a `Noun`'s grammatical gender; a placeholder with it writes the noun's nominative for one.",
        takes: "`Noun`",
        selects: "by the noun's gender in the locale: the keys are the language's genders, and a text needs an arm for each gender its nouns have.",
        options: &[],
    },
    FunctionHelp {
        name: "nomi:list",
        writes: "Writes a `List<String>` joined as `String.join_list` does in the locale (`a, b and c`).",
        takes: "`List<String>`",
        selects: "by the list's length, as a plural selector of an `Int` does.",
        options: &[],
    },
    FunctionHelp {
        name: "nomi:weekday",
        writes: "Selects by a `Date`'s day of the week; it writes nothing.",
        takes: "`Date` (std::calendar)",
        selects: "by the day of the week: the keys are `monday` through `sunday`, and a selector that names one day needs all seven.",
        options: &[],
    },
];

pub(crate) fn function(name: &str) -> Option<&'static FunctionHelp> {
    FUNCTIONS.iter().find(|x| x.name == name)
}

/// A text of a phrase or a noun that an editor asks about.
pub struct Text<'a> {
    pub text: &'a str,
    /// The declaration's name, without its file's.
    pub name: &'a str,
    /// A phrase's parameters, each with what the comments around it say. A
    /// noun has none of its own.
    pub params: Option<&'a [(Param, String)]>,
    /// The locale the text is in.
    pub locale: &'a str,
}

impl Text<'_> {
    /// What to say of the byte `at` of the text, and the part of it that this
    /// is about. None in what a pattern writes.
    pub fn help(&self, data: &Data, at: usize) -> Option<(String, Span)> {
        let pieces = pieces(self.text);
        let own = pieces
            .iter()
            .position(|x| x.span.start <= at && at < x.span.end);
        // The end of one, when no other starts there.
        let own = own.or_else(|| pieces.iter().rposition(|x| x.span.end == at));
        let (before, piece) = (&pieces[..own?], pieces[own?]);
        let word = |x: &Piece| &self.text[x.span.start..x.span.end];
        let own = word(&piece);
        let message = Message::read(self.text).ok();
        let text = match piece.kind {
            PieceKind::Keyword => of_keyword(own)?.to_string(),
            PieceKind::Variable => self.variable(message.as_ref(), own.strip_prefix('$')?),
            PieceKind::Function => of_function(own.strip_prefix(':')?),
            PieceKind::Option => {
                // It follows its function. The options of a markup have none.
                let mut before = before.iter().rev();
                let of = before.find(|x| matches!(x.kind, PieceKind::Function | PieceKind::Markup));
                let is_attribute = own.starts_with('@');
                self.option(
                    data,
                    word(of.filter(|_| !is_attribute)?).strip_prefix(':')?,
                    own,
                )?
            }
            PieceKind::Name => self.key(data, &message?, piece.span)?,
            PieceKind::Markup | PieceKind::Number | PieceKind::Quoted | PieceKind::Mark => {
                return None;
            }
        };
        Some((text, piece.span))
    }

    fn signature(&self) -> Signature {
        match self.params {
            Some(params) => Signature {
                name: self.name.to_string(),
                params: params.iter().map(|x| x.0.clone()).collect(),
            },
            None => Signature::of_noun(self.name),
        }
    }

    /// By each parameter that is an `Int`, the text with a `.match` on it: an
    /// arm for each plural category that a whole number is in, and one for the
    /// rest, each with what the text is now. None when it has a `.match`.
    pub fn plural_forms(&self, data: &Data) -> Vec<(String, String)> {
        let signature = self.signature();
        let params = signature.params.iter().filter(|x| x.kind == Kind::Int);
        let forms = params.filter_map(|x| {
            let text = self.plural_form(data, &signature, &x.name)?;
            Some((x.name.clone(), text))
        });
        forms.collect()
    }

    fn plural_form(&self, data: &Data, signature: &Signature, name: &str) -> Option<String> {
        let message = Message::read(self.text).ok()?;
        if !message.selectors.is_empty() {
            return None;
        }
        let declared = message.declarations.iter();
        let end = declared.clone().map(|x| x.span.end).max();
        let rest = &self.text[end.unwrap_or_default()..];
        let quoted = rest.trim().strip_prefix("{{");
        let pattern = match quoted.and_then(|x| x.strip_suffix("}}")) {
            Some(pattern) => pattern,
            None => rest,
        };
        let mut lines: Vec<String> = declared
            .clone()
            .map(|x| self.text[x.span.start..x.span.end].to_string())
            .collect();
        if !declared.clone().any(|x| *x.name == *name) {
            lines.insert(0, format!(".input {{${name} :integer}}"));
        }
        lines.push(format!(".match ${name}"));
        let probe = Message::read(&format!("{}\n* {{{{}}}}", lines.join("\n"))).ok()?;
        let language = Language::of(data, self.locale);
        let mut checker = Checker::of(&probe, signature, &language);
        let selector = probe.selectors.first()?;
        let binding = checker.variable(selector, selector.span);
        let Some(Keys::Plural {
            rules, integers, ..
        }) = binding.keys(&language)
        else {
            return None;
        };
        let has_number = |x: &&str| *x != "other" && !examples(rules, x, integers).is_empty();
        let keys = rules.categories().into_iter().filter(has_number);
        lines.extend(keys.chain(["*"]).map(|x| format!("{x} {{{{{pattern}}}}}")));
        Some(lines.join("\n"))
    }

    fn variable(&self, message: Option<&Message>, name: &str) -> String {
        let mut declared = message.into_iter().flat_map(|x| &x.declarations);
        let declared = declared.find(|x| *x.name == *name);
        let of = declared.map(|x| &self.text[x.span.start..x.span.end]);
        if let Some(of) = of.filter(|_| declared.is_some_and(|x| x.local)) {
            return format!("```\n{of}\n```\n\nA variable this text declares.");
        }
        let own = self.name;
        let counted = Signature::of_noun(own);
        let mut params = self.params.into_iter().flatten().map(|x| (&x.0, &*x.1));
        let mut counts = counted.params.iter().map(|x| (x, ""));
        let found = match self.params {
            Some(_) => params.find(|x| x.0.name == name),
            None => counts.find(|x| x.0.name == name),
        };
        let Some((param, doc)) = found else {
            return format!("`${name}` is not a parameter of `{own}`.");
        };
        let ty = &param.type_name;
        let colon = if ty.is_empty() { "" } else { ": " };
        let mut out = format!("```nomi\n{name}{colon}{ty}\n```\n\n");
        out.push_str(&match self.params {
            Some(_) => format!("A parameter of `{own}`."),
            None => format!("How many: a phrase that writes `{own}` passes it with `count=` on `:nomi:noun`, as in `{{$coin :nomi:noun count=$n}}`, and 1 when it names none. The noun's text selects its plural form by it."),
        });
        if !doc.is_empty() {
            out.push_str(&format!("\n\n{doc}"));
        }
        if let Some(of) = of {
            out.push_str(&format!("\n\nAnnotated by `{of}`."));
        }
        out
    }

    fn option(&self, data: &Data, of: &str, name: &str) -> Option<String> {
        let function = function(of)?;
        let Some((_, does)) = function.options.iter().find(|x| x.0 == name) else {
            return Some(format!("`:{of}` has no option `{name}`."));
        };
        let does = does.text(name);
        let mut out = format!("`{name}`, an option of `:{of}`\n\n{does}");
        if (of, name) == ("nomi:noun", "case") {
            let language = Language::of(data, self.locale);
            let named = &language.name;
            out.push_str(&match language.declines() {
                false => format!("\n\n{named} nouns have one form, the `nominative`."),
                true => {
                    let cases = quoted(&language.cases());
                    format!("\n\nThe cases of {named}: {cases}.")
                }
            });
        }
        Some(out)
    }

    /// What the key of a variant at `span` is for. `*` is for what no other key
    /// names.
    fn key(&self, data: &Data, message: &Message, span: Span) -> Option<String> {
        let mut keys = message
            .variants
            .iter()
            .flat_map(|x| x.keys.iter().enumerate());
        let (of, key) = keys.find(|x| x.1.span == span)?;
        let key = key.is.as_deref();
        let language = Language::of(data, self.locale);
        let signature = self.signature();
        let mut checker = Checker::of(message, &signature, &language);
        let selector = message.selectors.get(of)?;
        let binding = checker.variable(selector, selector.span);
        let keys = binding.keys(&language);
        let on = format!("`${}`", selector.is);
        let within = format!("{} (`{}`)", language.name, language.tag);
        let Some(key) = key else {
            let all = message.variants.iter().filter_map(|x| x.keys.get(of));
            let named: Vec<&str> = all.filter_map(|x| x.is.as_deref()).collect();
            let covers = keys.map(|x| covered(&x, &named, &within));
            let covers = covers.unwrap_or_default();
            return Some(format!("`*` is the catch-all key: the arm {on} takes when no other key matches it. MessageFormat 2 requires a variant whose keys are all `*`.{covers}"));
        };
        let has = |all: &[String]| all.iter().any(|x| x == key);
        Some(match keys {
            Some(Keys::Plural {
                rules,
                ordinal,
                integers,
            }) => {
                let kind = category(ordinal);
                let known = rules.categories();
                let numbers = numbers(rules, key, integers);
                if is_number(key) {
                    format!("`{key}` matches {on} exactly when it is {key}, ahead of its {kind}.")
                } else if !known.contains(&key) {
                    let known = quoted(&known);
                    format!("`{key}` is not a {kind} in {within}, whose categories are {known}.")
                } else if numbers.is_empty() {
                    format!("`{key}` is a {kind} in {within} that no whole number is in, so {on} never takes this arm.")
                } else {
                    let end = if numbers.ends_with('…') { "" } else { "." };
                    format!("`{key}` is a {kind} in {within}: {on} takes this arm for {numbers}{end}")
                }
            }
            Some(Keys::Genders(all)) if has(all) => format!(
                "`{key}` is a gender of {} nouns: the arm {on} takes when its noun is {key} in this locale.",
                language.name
            ),
            Some(Keys::Genders(all)) => format!(
                "`{key}` is not a gender of {} nouns, which are {}.",
                language.name,
                quoted(all)
            ),
            Some(Keys::Days(_)) => {
                let (first, rest) = key.split_at_checked(1).unwrap_or((key, ""));
                let first = first.to_uppercase();
                format!("`{key}` is a day of the week: the arm {on} takes on a {first}{rest}.")
            }
            Some(Keys::Variants(_)) => {
                let param = signature.param(selector);
                let ty = param.filter(|x| !x.type_name.is_empty());
                let ty = ty.map_or("the enum".to_string(), |x| format!("`{}`", x.type_name));
                format!("`{key}` is a variant of {ty}: the arm {on} takes when it is `{key}`.")
            }
            None => format!("`{key}` matches {on} exactly."),
        })
    }
}

fn of_keyword(word: &str) -> Option<&'static str> {
    Some(match word {
        ".input" => "`.input {$name :function options}` annotates a parameter: every use of `$name` in the text formats and selects with that function.",
        ".local" => "`.local $name = {expression}` names a value for the rest of the text: a parameter or literal with a function and options.",
        ".match" => "`.match $name ...` picks one variant by the selectors' values: each variant's keys are matched in order, and the variant of `*` keys is the fallback.",
        _ => return None,
    })
}

fn of_function(name: &str) -> String {
    let head = format!("```\n:{name}\n```\n\n");
    if matches!(name, "offset" | "unit") {
        return format!("{head}MessageFormat 2 defines `:{name}`; Nomi does not support it yet.");
    }
    let Some(of) = function(name) else {
        return format!("{head}`:{name}` is not a function Nomi formats.");
    };
    let mut out = format!("{head}{}", of.writes);
    if name.starts_with("nomi:") {
        out.push_str(&format!("\n\n`:{name}` is one of Nomi's own functions, in the `nomi` namespace: MessageFormat 2 reserves names without a namespace for its standard functions."));
    }
    out.push_str(&format!("\n\nTakes {}.\n\n", of.takes));
    out.push_str(&match of.selects {
        "" => "It selects nothing under `.match`.".to_string(),
        selects => format!("Under `.match` it selects {selects}"),
    });
    if !of.options.is_empty() {
        out.push_str("\n\n**Options**\n");
    }
    for (name, does) in of.options {
        out.push_str(&format!("\n- `{name}`: {}", does.text(name)));
    }
    out
}

impl Does {
    fn text(&self, name: &str) -> String {
        let part = match self {
            Does::Says(text) => return text.to_string(),
            Does::Writes(part) => part,
        };
        let values = DATE_TIME_OPTIONS.iter().find(|x| x.0 == name);
        let values = join(values.map_or(&[][..], |x| x.1), "or");
        format!("Writes the {part}, as {values}. The fields named make a CLDR skeleton the locale writes in its own order.")
    }
}

fn category(ordinal: bool) -> &'static str {
    match ordinal {
        true => "ordinal category",
        false => "plural category",
    }
}

fn quoted(names: &[impl AsRef<str>]) -> String {
    let names = names.iter().map(|x| format!("`{}`", x.as_ref()));
    names.collect::<Vec<_>>().join(", ")
}

/// What `*` is for beside the keys `named`.
fn covered(keys: &Keys, named: &[&str], within: &str) -> String {
    let left = |all: &[&str]| -> Vec<String> {
        let left = all.iter().filter(|x| !named.contains(x));
        left.map(|x| x.to_string()).collect()
    };
    let of = |all: &[String]| left(&all.iter().map(|x| &**x).collect::<Vec<_>>());
    let left = match keys {
        Keys::Plural {
            rules,
            ordinal,
            integers,
        } => {
            let kind = category(*ordinal);
            let mut all = rules.categories();
            all.sort_by_key(|x| *x == "other");
            let mut covers = Vec::new();
            for key in left(&all) {
                match &*numbers(rules, &key, *integers) {
                    // No whole number is of the category.
                    "" if *integers => {}
                    "" => covers.push(format!("`{key}`")),
                    numbers => covers.push(format!("`{key}` ({numbers})")),
                }
            }
            let whole = if *integers {
                " that a whole number is in"
            } else {
                ""
            };
            return match covers.is_empty() {
                true => format!(
                    "\n\nEvery {kind} of {within}{whole} has an arm here, so `*` covers none."
                ),
                false => format!("\n\nIn {within} it covers {}.", covers.join(", ")),
            };
        }
        Keys::Variants(all) | Keys::Genders(all) => of(all),
        Keys::Days(all) => left(all),
    };
    match left.is_empty() {
        true => "\n\nEvery key has an arm here, so `*` covers none.".to_string(),
        false => format!("\n\nIt covers {}.", quoted(&left)),
    }
}

/// The numbers of a plural category, as ranges: `2–4, 22–24, 32–34, …`. One
/// that no whole number is of has fractions, unless there are `integers` alone.
fn numbers(rules: &PluralRules, category: &str, integers: bool) -> String {
    const LAST: u32 = 1000;
    const RUNS: usize = 3;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for n in (0..=LAST).filter(|x| rules.category(&x.to_string()) == category) {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == n => run.1 = n,
            _ => runs.push((n, n)),
        }
    }
    if runs.is_empty() {
        return match integers {
            true => String::new(),
            false => examples(rules, category, false).join(", "),
        };
    }
    let mut out: Vec<String> = Vec::new();
    for (first, last) in &runs {
        if out.len() == RUNS {
            out.push("…".to_string());
            break;
        }
        match last - first {
            _ if *last == LAST => {
                // It goes on past the last number that was asked for.
                out.push(format!("{first}, {}, {}, …", first + 1, first + 2));
                break;
            }
            0 => out.push(first.to_string()),
            1 => out.extend([first.to_string(), last.to_string()]),
            _ => out.push(format!("{first}–{last}")),
        }
    }
    out.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_of_a_date_has_its_values() {
        let datetime = function("datetime").expect("the function");
        let options: Vec<&str> = datetime.options.iter().map(|x| x.0).collect();
        let values: Vec<&str> = DATE_TIME_OPTIONS.iter().map(|x| x.0).collect();
        assert_eq!(options, values);
    }
}
