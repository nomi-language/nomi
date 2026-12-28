//! Plural categories: CLDR's rules (UTS #35 Part 3, "Language Plural
//! Rules"), and std's plural functions (internal/stdplural).

use nomi_num::Int;

use crate::data::{Data, Records};
use crate::locale::{chain, Inheritance};

/// The categories in the order std's `PluralCategory` declares them and a
/// record of six forms lists them.
const CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];
const OTHER: usize = 5;

/// A locale's rules: the condition of each category but `other`, which is
/// the category of a number none holds for.
#[derive(Debug, Default)]
pub(crate) struct Rules(Vec<(usize, Condition)>);

/// Relations that must all hold, or those of another list.
type Condition = Vec<Vec<Relation>>;

/// `i % 10 != 2..4,9`: whether an operand of the number is in a range.
#[derive(Debug)]
struct Relation {
    operand: char,
    modulus: Option<u64>,
    negated: bool,
    ranges: Vec<(u64, u64)>,
}

/// A number as a reader sees it.
struct Number<'a> {
    whole: &'a str,
    fraction: &'a str,
}

impl Rules {
    /// Reads the rules of a record, each `<category> <condition>`.
    pub fn parse(rules: &[&str]) -> Result<Rules, String> {
        let rule = |rule: &&str| {
            let (name, condition) = rule.split_once(' ').unwrap_or((rule, ""));
            let category = CATEGORIES.iter().position(|c| *c == name);
            let category = category
                .filter(|c| *c != OTHER)
                .ok_or_else(|| format!("bad category {name:?}"))?;
            let any = condition.split(" or ").filter(|_| !condition.is_empty());
            let any = any.map(|all| all.split(" and ").map(Relation::parse).collect());
            let any: Result<Condition, String> = any.collect();
            let any = any.map_err(|why| format!("plural rule {condition:?}: {why}"))?;
            Ok((category, any))
        };
        rules.iter().map(rule).collect::<Result<_, _>>().map(Rules)
    }

    /// The rules of a locale: the first along its chain, along the program's
    /// own locale's when the program carries none of the locale's, or
    /// root's, by which every number is `other`.
    fn of<'a>(data: &'a Data, locale: &str, ordinal: bool) -> Option<&'a Rules> {
        let sets = if ordinal {
            &data.ordinal
        } else {
            &data.cardinal
        };
        let mut tags = chain(data, locale, Inheritance::Plural);
        if let Some(source) = data.source_of(&chain(data, locale, Inheritance::Main)) {
            tags.extend(chain(data, source, Inheritance::Plural));
        }
        tags.push("und".to_string());
        tags.iter().find_map(|tag| sets.get(tag)).map(|set| &**set)
    }

    /// The category of the number `text` writes, `other` for other text.
    fn category(&self, text: &str) -> usize {
        let text = text.strip_prefix('-').unwrap_or(text);
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || !digits(whole) || !digits(fraction) {
            return OTHER;
        }
        let number = Number { whole, fraction };
        let holds = |all: &Vec<Relation>| all.iter().all(|relation| relation.holds(&number));
        let mut rules = self.0.iter();
        rules
            .find(|(_, any)| any.iter().any(holds))
            .map_or(OTHER, |(category, _)| *category)
    }

    /// The categories the rules can give.
    fn categories(&self) -> Vec<i64> {
        let named = self.0.iter().map(|(category, _)| *category);
        named.chain([OTHER]).map(|c| c as i64).collect()
    }
}

impl Relation {
    fn parse(text: &str) -> Result<Relation, String> {
        let bad = |what: &str| format!("relation {:?} has {what}", text.trim());
        let (left, right, negated) = match (text.split_once("!="), text.split_once('=')) {
            (Some((left, right)), _) => (left, right, true),
            (_, Some((left, right))) => (left, right, false),
            _ => return Err(bad("no = or !=")),
        };
        let fields: Vec<&str> = left.split_whitespace().collect();
        let (operand, modulus) = match fields[..] {
            [operand] => (operand, None),
            [operand, "%" | "mod", modulus] => {
                let modulus = modulus.parse().ok().filter(|m| *m > 0);
                (operand, Some(modulus.ok_or_else(|| bad("a bad modulus"))?))
            }
            _ => return Err(bad("a bad expression")),
        };
        let mut chars = operand.chars();
        let (Some(operand @ ('n' | 'i' | 'w' | 'v' | 'f' | 't' | 'c' | 'e')), None) =
            (chars.next(), chars.next())
        else {
            return Err(bad(&format!("unknown operand {operand:?}")));
        };
        let range = |item: &str| {
            let (low, high) = item.trim().split_once("..").unwrap_or((item, item));
            let bounds = (low.trim().parse().ok(), high.trim().parse().ok());
            match bounds {
                (Some(low), Some(high)) if low <= high => Ok((low, high)),
                _ => Err(bad(&format!("a bad range {:?}", item.trim()))),
            }
        };
        Ok(Relation {
            operand,
            modulus,
            negated,
            ranges: right.split(',').map(range).collect::<Result<_, _>>()?,
        })
    }

    fn holds(&self, number: &Number) -> bool {
        let value = number.operand(self.operand, self.modulus);
        let within = |(low, high): &(u64, u64)| value.is_some_and(|v| (*low..=*high).contains(&v));
        self.ranges.iter().any(within) != self.negated
    }
}

impl Number<'_> {
    /// An operand's value modulo `modulus`, or `None` when it is no whole
    /// number or is past every bound a rule can have.
    fn operand(&self, name: char, modulus: Option<u64>) -> Option<u64> {
        let trimmed = self.fraction.trim_end_matches('0');
        let of = |digits: &str| match modulus {
            Some(m) => Some(digits.bytes().fold(0, |n, b| {
                ((u128::from(n) * 10 + u128::from(b - b'0')) % u128::from(m)) as u64
            })),
            None => match digits.trim_start_matches('0') {
                "" => Some(0),
                digits => digits.parse().ok(),
            },
        };
        match name {
            'n' if !trimmed.is_empty() => None,
            'n' | 'i' => of(self.whole),
            'v' => of(&self.fraction.len().to_string()),
            'w' => of(&trimmed.len().to_string()),
            'f' => of(self.fraction),
            't' => of(trimmed),
            // The exponent of a compact number, which std writes none of.
            _ => Some(0),
        }
    }
}

/// How many of a thing a text is about: the category that picks its form.
pub(crate) struct Count(usize);

impl Count {
    /// The count `number`, as digits, in a locale.
    pub fn of(data: &Data, locale: &str, number: &str) -> Count {
        Count(Rules::of(data, locale, false).map_or(OTHER, |rules| rules.category(number)))
    }

    /// The form of a record of six, or its last when it has none for this
    /// count. A record of another shape gives "".
    pub fn form<'a>(&self, records: &Records<'a>, key: &str) -> &'a str {
        let forms: Vec<&str> = records.get(key).split('\t').collect();
        match forms[..] {
            [.., other] if forms.len() == CATEGORIES.len() => match forms[self.0] {
                "" => other,
                form => form,
            },
            _ => "",
        }
    }
}

/// `PluralCategory.cardinal`: the place in `PluralCategory` of the category a
/// Decimal's text takes.
pub fn plural_cardinal_tag(data: &Data, locale: &str, value: &str) -> i64 {
    Count::of(data, locale, value).0 as i64
}

/// `PluralCategory.ordinal`.
pub fn plural_ordinal_tag(data: &Data, locale: &str, value: &Int) -> i64 {
    let rules = Rules::of(data, locale, true);
    rules.map_or(OTHER, |rules| rules.category(&value.to_string())) as i64
}

/// `PluralCategory.cardinals`: the categories a locale's cardinals take.
pub fn plural_cardinal_tags(data: &Data, locale: &str) -> Vec<i64> {
    Rules::of(data, locale, false).map_or(vec![OTHER as i64], Rules::categories)
}

/// `PluralCategory.ordinals`.
pub fn plural_ordinal_tags(data: &Data, locale: &str) -> Vec<i64> {
    Rules::of(data, locale, true).map_or(vec![OTHER as i64], Rules::categories)
}

/// The rules of one kind in one locale, by the names of the categories.
pub struct PluralRules<'a>(Option<&'a Rules>);

impl<'a> PluralRules<'a> {
    pub fn of(data: &'a Data, locale: &str, ordinal: bool) -> PluralRules<'a> {
        PluralRules(Rules::of(data, locale, ordinal))
    }

    /// The category of the number `text` writes, whose digits after the point
    /// are those a reader sees.
    pub fn category(&self, text: &str) -> &'static str {
        CATEGORIES[self.0.map_or(OTHER, |rules| rules.category(text))]
    }

    /// The categories the rules can give, `other` last.
    pub fn categories(&self) -> Vec<&'static str> {
        let all = self.0.map_or(vec![OTHER as i64], Rules::categories);
        all.iter().map(|at| CATEGORIES[*at as usize]).collect()
    }
}
