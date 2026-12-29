//! What `nomi add` and `nomi update` say of the entries of `[dependencies]`
//! that they changed: the effects of what each leads to, and what the
//! project's lists make of them.

use std::collections::BTreeMap;

use nomi_project::manifest::Effects;

use crate::lists::quoted;
use crate::names::calls;
use crate::reach::{EntryReach, Reach};
use crate::report::Host;

/// What `nomi update` says of `entries`, which are sorted: what each has, and
/// how that differs from `before`, the project before the update. The error of
/// `after` is why the project does not check.
pub fn updated(entries: &[String], before: Option<&Reach>, after: Result<&Reach, &str>) -> String {
    let after = match (entries, after) {
        ([], _) => return String::new(),
        (_, Ok(after)) => after,
        ([one], Err(why)) => return unknown(one, why),
        (_, Err(why)) => return unknown("the updated packages", why),
    };
    let mut out = said(entries, before, after);
    if let Some(lists) = &after.lists {
        out += &format!("\n{}", note(after, lists));
    }
    out
}

/// What `nomi add` says of `entry`. Where the project's lists require it, the
/// entry gets its smallest list, through `host`.
pub fn added(entry: &str, after: Result<&Reach, &str>, host: &Host) -> String {
    let after = match after {
        Ok(after) => after,
        Err(why) => return unknown(entry, why),
    };
    let mut out = said(&[entry.to_string()], None, after);
    if let Some(lists) = &after.lists {
        let mut lists = lists.clone();
        out += &format!("\n{}", hold(after, &mut lists, entry, host));
        out += &note(after, &lists);
    }
    out
}

fn unknown(what: &str, why: &str) -> String {
    let why = why.trim().lines().next().unwrap_or_default();
    format!("could not work out the effects of {what}: {why}\n")
}

fn said(entries: &[String], before: Option<&Reach>, after: &Reach) -> String {
    let by_key = |x: &Reach| -> BTreeMap<String, EntryReach> {
        let all = x.of_entries().into_iter();
        all.map(|x| (x.key.clone(), x)).collect()
    };
    let (was, now) = (before.map(by_key).unwrap_or_default(), by_key(after));
    let mut out = "\npackages\n".to_string();
    for key in entries {
        out += &format!("  {key}\n");
        let Some(now) = now.get(key) else {
            out += "    not imported yet\n";
            continue;
        };
        out += &now.text("    ");
        if let Some(was) = was.get(key) {
            out += &change(was, now);
        }
    }
    out
}

fn change(was: &EntryReach, now: &EntryReach) -> String {
    let (was, now) = (was.all(), now.all());
    let mut out = String::new();
    for name in now.keys().filter(|x| !was.contains_key(*x)) {
        out += &format!("    now also has the effect {name}\n");
    }
    for name in was.keys().filter(|x| !now.contains_key(*x)) {
        out += &format!("    no longer has the effect {name}\n");
    }
    if out.is_empty() {
        out += "    no change\n";
    }
    out
}

/// Whether `lists` allow everything.
fn note(of: &Reach, lists: &Effects) -> String {
    match of.refused(lists).len() {
        0 => "nomi.toml's [effects] tables allow every effect the program has\n".to_string(),
        n => format!("nomi check refuses {} under nomi.toml's [effects] tables; nomi effects says how they differ\n", calls(n)),
    }
}

/// Gives `entry` its list in `lists` where the project requires one, and says
/// what was done or can be.
fn hold(of: &Reach, lists: &mut Effects, entry: &str, host: &Host) -> String {
    let Some(deps) = lists.dependencies.as_mut() else {
        return String::new();
    };
    if deps.entries.contains_key(entry) {
        return String::new();
    }
    let is_required = deps.entries_required;
    let tight = of.of_entries();
    let Some(tight) = tight.into_iter().find(|x| x.key == entry) else {
        return match is_required {
            true => "once a file imports it, entries_required needs an effects key on its [dependencies] entry; nomi effects --write writes it\n".to_string(),
            false => String::new(),
        };
    };
    let mut text = format!("effects = [{}]", quoted(&tight.effects));
    if !tight.effects_in_tests.is_empty() {
        let names = quoted(&tight.effects_in_tests);
        text += &format!(" and effects_in_tests = [{names}]");
    }
    if !is_required {
        return format!("to hold {entry} to what it has now, write {text} on its [dependencies] entry; nomi effects --write writes it\n");
    }
    let was = deps.clone();
    let in_tests = Some(tight.effects_in_tests).filter(|x| !x.is_empty());
    deps.entries.insert(entry.to_string(), tight.effects);
    deps.entries_in_tests
        .extend(in_tests.map(|x| (entry.to_string(), x)));
    match of.write(lists, host) {
        Ok(_) => format!("wrote {text} on {entry} under [dependencies] in nomi.toml\n"),
        Err(why) => {
            lists.dependencies = Some(was);
            format!("could not write nomi.toml's [effects] tables: {why}\n")
        }
    }
}
