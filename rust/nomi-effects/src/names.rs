//! The names of effects, and the words that a refusal and a report say about
//! them.

use nomi_text::suggest::closest;

use crate::crossings::shown;
use crate::EffectCall;

/// The modules of std that a program can import, each as an import writes it,
/// in order.
const STD: &str = include_str!("std_names.txt");

/// How wide a list of names is, in a report and in a manifest.
pub(crate) const WIDTH: usize = 80;

/// The other way out of a refusal.
pub(crate) const REMOVE: &str = ", or remove the call";

impl EffectCall {
    /// What a list names the effect by: `std::fs`, or `host:` and the key of a
    /// host function of the program's own. A `dbg` has its own name alone,
    /// which no list holds.
    pub fn name(&self) -> String {
        match (self.unlisted, &*self.std) {
            (true, _) => shown(&self.crossing).to_string(),
            (false, "") => format!("host:{}", shown(&self.crossing)),
            (false, std) => format!("std::{std}"),
        }
    }
}

/// Every name that a list may hold, in order.
pub fn std_names() -> impl Iterator<Item = &'static str> {
    STD.lines()
}

/// Whether a list could name the effect `name`.
pub fn is_listed(name: &str) -> bool {
    name.starts_with("std::") || name.starts_with("host:")
}

/// Whether `list` lets a call have the effect `name`.
pub fn allows(list: &[String], name: &str) -> bool {
    !is_listed(name) || list.iter().any(|x| x == name)
}

/// What to write in the place of `name` when no module of std has it.
pub(crate) fn unknown(name: &str) -> Option<String> {
    if std_names().any(|x| x == name) {
        return None;
    }
    let near = closest(own_name(name), std_names().map(own_name));
    Some(match near {
        Some(near) => format!("did you mean \"std::{near}\"?"),
        None => "name a std module as an import writes it, such as std::fs".to_string(),
    })
}

/// A name without what every one starts with, which would make a far one look
/// close.
fn own_name(name: &str) -> &str {
    name.strip_prefix("std::").unwrap_or(name)
}

/// `a, b and c`.
pub(crate) fn joined<T: AsRef<str>>(names: &[T]) -> String {
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    match &names[..] {
        [] => String::new(),
        [one] => one.to_string(),
        [more @ .., last] => format!("{} and {last}", more.join(", ")),
    }
}

/// `names` as they are said after "has".
pub(crate) fn effect_list<T: AsRef<str>>(names: &[T]) -> String {
    match names {
        [] => "no effects".to_string(),
        [one] => format!("the effect {}", one.as_ref()),
        all => format!("the effects {}", joined(all)),
    }
}

/// The first line of a refusal: `who` has the effect, and `holder`, a list,
/// allows only others. `them` is who the list is for, with a space before.
pub(crate) fn message(
    who: &str,
    name: &str,
    holder: &str,
    them: &str,
    allowed: &[String],
) -> String {
    let allowed = match allowed {
        [] => "no effects".to_string(),
        all => format!("only {}", all.join(", ")),
    };
    let has = effect_list(&[name]);
    format!("{who} {has}, and {holder} allows{them} {allowed}")
}

/// `names` after `prefix`, on lines that line up under the first.
pub(crate) fn wrapped<T: AsRef<str>>(prefix: &str, names: &[T]) -> String {
    if names.is_empty() {
        return format!("{prefix}(none)");
    }
    let mut out = String::new();
    let mut line = prefix.to_string();
    for (i, name) in names.iter().enumerate() {
        let comma = if i + 1 < names.len() { "," } else { "" };
        let item = format!("{}{comma}", name.as_ref());
        if line == prefix {
            line += &item;
        } else if line.len() + 1 + item.len() > WIDTH {
            out += &format!("{line}\n");
            line = format!("{}{item}", " ".repeat(prefix.len()));
        } else {
            line += &format!(" {item}");
        }
    }
    out + &line
}

/// `1 call`, or `n calls`.
pub(crate) fn calls(n: usize) -> String {
    match n {
        1 => "1 call".to_string(),
        n => format!("{n} calls"),
    }
}
