//! `nomi.toml`'s lists: which of them a call is over, the smallest that a
//! program is within, and how two sets of them differ.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use nomi_project::manifest::{DependencyEffects, Effects, OwnEffects};
use nomi_text::quote::quote;

use crate::names::{allows, is_listed, joined};
use crate::program::Charged;

/// A list that a call can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum List {
    /// `[effects.self]`, for the project's own files.
    Own,
    /// The file's entry in `[effects.self.modules]`.
    OwnEntry,
    /// `[effects.dependencies]`, for every dependency's files.
    Dependencies,
    /// The `effects` of the entries of `[dependencies]` through which the
    /// project reaches the package.
    Entry,
    /// What the package's own `nomi.toml` says of its own files.
    Declared,
}

/// A call that a list does not allow.
#[derive(Clone, Debug)]
pub struct Refusal<'c> {
    pub call: &'c Charged,
    pub list: List,
    /// The key of the entry that refuses it, in an `[effects.self.modules]`.
    pub entry: Option<String>,
    /// What the list allows.
    pub allowed: Vec<String>,
    /// For a call over what its package says: the project's entries for that
    /// do not allow it either.
    pub entry_denies: bool,
    /// The table that the entry is under does not allow it either.
    pub ceiling_denies: bool,
    /// For a call over an entry that its package has: the package's
    /// `[effects.self]` does not allow it either.
    pub own_denies: bool,
    /// The tests reach it.
    pub is_tests: bool,
}

/// What `list` allows, with what it adds for the tests.
fn with_tests(list: &[String], in_tests: &[String], is_tests: bool) -> Vec<String> {
    let more = in_tests.iter().filter(|_| is_tests);
    list.iter().chain(more).cloned().collect()
}

/// What the entries that lead to a package allow its files together. None when
/// one of them has no `effects`, for then only the ceiling holds the package.
fn together(of: &DependencyEffects, through: &[String], is_tests: bool) -> Option<Vec<String>> {
    let mut out = BTreeSet::new();
    for key in through {
        let in_tests = of.entries_in_tests.get(key);
        let in_tests = in_tests.map_or(&[][..], |x| x);
        out.extend(with_tests(of.entries.get(key)?, in_tests, is_tests));
    }
    (!through.is_empty()).then(|| out.into_iter().collect())
}

/// What each list of `lists` that is over the files of the package of `call`
/// allows it: an entry first, and then the table above that. None stands for
/// one that is not there.
type Holding = [(List, Option<Vec<String>>); 2];

fn holding(call: &Charged, is_tests: bool, lists: &Effects) -> Option<Holding> {
    let home = &call.home;
    if home.package.is_empty() {
        let own = lists.own.as_ref()?;
        let ceiling = with_tests(&own.effects, &own.effects_in_tests, is_tests);
        let entry = own.modules.as_ref().and_then(|x| x.get(&home.import));
        return Some([(List::OwnEntry, entry.cloned()), (List::Own, Some(ceiling))]);
    }
    let of = lists.dependencies.as_ref()?;
    let ceiling = of.effects.as_ref();
    let ceiling = ceiling.map(|x| with_tests(x, &of.effects_in_tests, is_tests));
    let entry = together(of, &home.through, is_tests);
    Some([(List::Entry, entry), (List::Dependencies, ceiling)])
}

/// How the lists of a project stand on a call, as an editor says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Standing {
    pub is_refused: bool,
    /// The one that refuses it, or each that allows it.
    pub lists: Vec<String>,
    /// The package whose own list refuses it.
    pub package: Option<String>,
}

/// How `lists` and `declared` stand on `call`, by the rules of [`refusal`].
pub(crate) fn standing(
    call: &Charged,
    is_tests: bool,
    lists: &Effects,
    declared: Option<&OwnEffects>,
) -> Standing {
    let home = &call.home;
    let named = |list: List| match list {
        List::Own => "`[effects.self]`".to_string(),
        List::Dependencies => "`[effects.dependencies]`".to_string(),
        List::OwnEntry => format!("the entry for `{}`", home.import),
        List::Entry | List::Declared => {
            let keys: Vec<_> = home.through.iter().map(|x| format!("`{x}`")).collect();
            let which = if keys.len() == 1 { "entry" } else { "entries" };
            format!("the {which} for {}", joined(&keys))
        }
    };
    match refusal(call, is_tests, lists, declared) {
        Some(Refusal {
            list: List::Declared,
            ..
        }) => Standing {
            is_refused: true,
            lists: Vec::new(),
            package: Some(home.package.clone()),
        },
        Some(of) => Standing {
            is_refused: true,
            lists: vec![named(of.list)],
            package: None,
        },
        None => {
            let all = holding(call, is_tests, lists).into_iter().flatten().rev();
            let all = all.filter(|x| x.1.is_some()).map(|x| named(x.0));
            Standing {
                lists: all.collect(),
                ..Standing::default()
            }
        }
    }
}

/// How `lists`, and `declared`, what the call's package says of its own files,
/// refuse `call`. A call over several is refused by the narrowest: its
/// package's own, then an entry, then the table above that.
pub fn refusal<'c>(
    call: &'c Charged,
    is_tests: bool,
    lists: &Effects,
    declared: Option<&OwnEffects>,
) -> Option<Refusal<'c>> {
    let (name, home) = (&call.name, &call.home);
    let is_own = home.package.is_empty();
    let holding = holding(call, is_tests, lists)?;
    let [(entry_list, entry), (ceiling_list, ceiling)] = holding;
    let denies = |x: &Option<Vec<String>>| x.as_ref().is_some_and(|x| !allows(x, name));
    let (entry_denies, ceiling_denies) = (denies(&entry), denies(&ceiling));
    let mut out = Refusal {
        call,
        list: List::Declared,
        entry: None,
        allowed: Vec::new(),
        entry_denies: false,
        ceiling_denies,
        own_denies: false,
        is_tests,
    };
    if let Some(own) = declared.filter(|_| !is_own) {
        out.entry_denies = entry_denies;
        out.own_denies = !allows(&own.effects, name);
        let entry = own.modules.as_ref().and_then(|x| x.get(&home.import));
        if let Some(entry) = entry.filter(|x| !allows(x, name)) {
            out.entry = Some(home.import.clone());
            out.allowed = entry.clone();
            return Some(out);
        }
        if out.own_denies {
            out.own_denies = false;
            out.allowed = own.effects.clone();
            return Some(out);
        }
        out.entry_denies = false;
    }
    if entry_denies {
        out.list = entry_list;
        out.entry = is_own.then(|| home.import.clone());
        out.allowed = entry.unwrap_or_default();
        return Some(out);
    }
    if !ceiling_denies {
        return None;
    }
    out.list = ceiling_list;
    out.ceiling_denies = false;
    out.allowed = ceiling.unwrap_or_default();
    Some(out)
}

/// Each call of `walks` that `lists`, with what its package says of its own
/// files, refuse, and which walk it is of. A call that two walks reach is
/// refused once.
pub fn refusals<'c>(
    walks: impl IntoIterator<Item = (bool, &'c [Charged])>,
    lists: &Effects,
    declared: &dyn Fn(&str) -> Option<&'c OwnEffects>,
) -> Vec<(usize, Refusal<'c>)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (at, (is_tests, calls)) in walks.into_iter().enumerate() {
        for call in calls {
            let of = refusal(call, is_tests, lists, declared(&call.home.package));
            let of = of.filter(|_| seen.insert(call.key()));
            out.extend(of.map(|x| (at, x)));
        }
    }
    out
}

/// The smallest lists that every call of `walks` is within, by whether the
/// tests reach it. `entries` are the entries of `[dependencies]` that get a
/// list, and `modules` the project's modules that do.
pub fn tightest<'c>(
    walks: impl IntoIterator<Item = (bool, &'c [Charged])>,
    entries: &[String],
    modules: Option<&[String]>,
) -> Effects {
    #[derive(Default)]
    struct Pair([BTreeSet<String>; 2]);
    impl Pair {
        /// The names that a run reaches, and those that the tests alone do.
        fn parts(self) -> [Vec<String>; 2] {
            let [run, tests] = self.0;
            let tests = tests.into_iter().filter(|x| !run.contains(x));
            let tests = tests.collect();
            [run.into_iter().collect(), tests]
        }
    }
    let (mut own, mut deps) = (Pair::default(), Pair::default());
    let keyed = |x: &[String]| -> BTreeMap<String, Pair> {
        x.iter().map(|x| (x.clone(), Pair::default())).collect()
    };
    let mut entries = keyed(entries);
    let mut held = modules.map(keyed);
    for (is_tests, calls) in walks {
        let at = usize::from(is_tests);
        for call in calls.iter().filter(|x| is_listed(&x.name)) {
            let mut add = |x: &mut Pair| _ = x.0[at].insert(call.name.clone());
            let home = &call.home;
            if home.package.is_empty() {
                add(&mut own);
                held.as_mut().and_then(|x| x.get_mut(&home.import)).map(add);
            } else {
                add(&mut deps);
                for key in &home.through {
                    entries.get_mut(key).map(&mut add);
                }
            }
        }
    }
    let [effects, effects_in_tests] = own.parts();
    // An entry of a module holds the tests' calls too.
    let whole = |x: Pair| {
        let [run, tests] = x.0;
        run.into_iter().chain(tests).collect::<BTreeSet<_>>()
    };
    let modules = held.map(|x| {
        let all = x.into_iter();
        all.map(|(key, x)| (key, whole(x).into_iter().collect()))
            .collect()
    });
    let own = OwnEffects {
        entries_required: false,
        effects,
        effects_in_tests,
        modules,
    };
    let [effects, effects_in_tests] = deps.parts();
    let mut deps = DependencyEffects {
        entries_required: false,
        effects: Some(effects),
        effects_in_tests,
        ..DependencyEffects::default()
    };
    for (key, of) in entries {
        let [run, tests] = of.parts();
        if !tests.is_empty() {
            deps.entries_in_tests.insert(key.clone(), tests);
        }
        deps.entries.insert(key, run);
    }
    Effects {
        own: Some(own),
        dependencies: Some(deps),
    }
}

/// A list of `nomi.toml`, or a whole table, by its key's path.
pub mod key {
    pub const OWN: &str = "effects.self";
    pub const OWN_EFFECTS: &str = "effects.self.effects";
    pub const OWN_IN_TESTS: &str = "effects.self.effects_in_tests";
    pub const MODULES: &str = "effects.self.modules";
    pub const DEPENDENCIES: &str = "effects.dependencies";
    pub const DEPENDENCIES_EFFECTS: &str = "effects.dependencies.effects";
    pub const DEPENDENCIES_IN_TESTS: &str = "effects.dependencies.effects_in_tests";
    /// An entry's `effects` in `[dependencies]`.
    pub const ENTRY: &str = "dependencies.effects";
    pub const ENTRY_IN_TESTS: &str = "dependencies.effects_in_tests";
    /// Those that have a list for each of several keys.
    pub const KEYED: [&str; 3] = [MODULES, ENTRY, ENTRY_IN_TESTS];
}

/// A name that a list gains or loses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub is_added: bool,
    /// One of [`key`].
    pub list: &'static str,
    /// The entry's key, for one of [`key::KEYED`].
    pub entry: String,
    /// Empty for a table, or a list with no names, that one side alone has.
    pub name: String,
}

impl Change {
    /// The list, as a report names it.
    pub fn label(&self) -> String {
        match key::KEYED.contains(&self.list) {
            true => format!("{} {}", self.list, quote(self.entry.as_bytes())),
            false => self.list.to_string(),
        }
    }
}

type Entries = BTreeMap<String, Vec<String>>;

#[derive(Default)]
struct Changes {
    added: Vec<Change>,
    removed: Vec<Change>,
}

impl Changes {
    fn add(&mut self, is_added: bool, list: &'static str, entry: &str, name: &str) {
        let of = if is_added {
            &mut self.added
        } else {
            &mut self.removed
        };
        of.push(Change {
            is_added,
            list,
            entry: entry.to_string(),
            name: name.to_string(),
        });
    }

    fn names(&mut self, list: &'static str, entry: &str, was: &[String], to: &[String]) {
        for (is_added, some, others) in [(true, to, was), (false, was, to)] {
            for name in some.iter().filter(|x| !others.contains(x)) {
                self.add(is_added, list, entry, name);
            }
        }
    }

    /// Something that one side alone has, whose names do not say so.
    fn whole(&mut self, list: &'static str, had: bool, has: bool) {
        if had != has {
            self.add(has, list, "", "");
        }
    }

    fn entries(&mut self, list: &'static str, was: Option<&Entries>, to: Option<&Entries>) {
        let sides = [was, to].into_iter().flatten();
        let keys: BTreeSet<&String> = sides.flat_map(|x| x.keys()).collect();
        for key in keys {
            let of = |x: Option<&Entries>| x.and_then(|x| x.get(key).cloned());
            let (had, has) = (of(was), of(to));
            match (&had, &has) {
                (None, Some(x)) if x.is_empty() => self.add(true, list, key, ""),
                (Some(x), None) if x.is_empty() => self.add(false, list, key, ""),
                _ => {
                    let (had, has) = (had.unwrap_or_default(), has.unwrap_or_default());
                    self.names(list, key, &had, &has);
                }
            }
        }
    }
}

/// What makes `to` of `was`: what to add, and then what to take out.
pub fn changes(was: Option<&Effects>, to: &Effects) -> Vec<Change> {
    let mut out = Changes::default();
    let own = |x: Option<&Effects>| x.and_then(|x| x.own.clone());
    let deps = |x: Option<&Effects>| x.and_then(|x| x.dependencies.clone());
    let (had, has) = (own(was), own(Some(to)));
    out.whole(key::OWN, had.is_some(), has.is_some());
    let (had, has) = (had.unwrap_or_default(), has.unwrap_or_default());
    out.names(key::OWN_EFFECTS, "", &had.effects, &has.effects);
    let (from, into) = (&had.effects_in_tests, &has.effects_in_tests);
    out.names(key::OWN_IN_TESTS, "", from, into);
    out.entries(key::MODULES, had.modules.as_ref(), has.modules.as_ref());
    let (had, has) = (deps(was), deps(Some(to)));
    out.whole(key::DEPENDENCIES, had.is_some(), has.is_some());
    let (had, has) = (had.unwrap_or_default(), has.unwrap_or_default());
    // A ceiling that allows nothing is not the same as none.
    let list = |x: &DependencyEffects| x.effects.clone().unwrap_or_default();
    let (from, into) = (list(&had), list(&has));
    if from.is_empty() && into.is_empty() {
        let (had, has) = (had.effects.is_some(), has.effects.is_some());
        out.whole(key::DEPENDENCIES_EFFECTS, had, has);
    }
    out.names(key::DEPENDENCIES_EFFECTS, "", &from, &into);
    let (from, into) = (&had.effects_in_tests, &has.effects_in_tests);
    out.names(key::DEPENDENCIES_IN_TESTS, "", from, into);
    out.entries(key::ENTRY, Some(&had.entries), Some(&has.entries));
    let (from, into) = (&had.entries_in_tests, &has.entries_in_tests);
    out.entries(key::ENTRY_IN_TESTS, Some(from), Some(into));
    [out.added, out.removed].concat()
}

/// Whether `lists` ask for `change`, one that makes the smallest lists of
/// them. What a file leaves out is a choice, and no difference: a whole table,
/// which the second part names, the ceiling over the dependencies, or an entry
/// that nothing requires.
fn is_held(change: &Change, lists: &Effects) -> (bool, Option<&'static str>) {
    let (own, deps) = (&lists.own, &lists.dependencies);
    let list = change.list;
    if list.starts_with(key::OWN) {
        let Some(own) = own else {
            return (false, Some(key::OWN));
        };
        let has = |x: &Entries| x.contains_key(&change.entry);
        let has = own.modules.as_ref().is_some_and(has);
        let is_choice = list == key::MODULES && change.is_added;
        return (!is_choice || own.entries_required || has, None);
    }
    let Some(deps) = deps else {
        return (false, Some(key::DEPENDENCIES));
    };
    let is_held = match list {
        key::DEPENDENCIES_EFFECTS | key::DEPENDENCIES_IN_TESTS => deps.effects.is_some(),
        key::ENTRY | key::ENTRY_IN_TESTS => {
            let has = deps.entries.contains_key(&change.entry);
            !change.is_added || deps.entries_required || has
        }
        _ => true,
    };
    (is_held, None)
}

/// Those of `all` that `lists` ask for.
pub fn held(all: &[Change], lists: Option<&Effects>) -> Vec<Change> {
    let is_held = |x: &&Change| lists.is_none_or(|lists| is_held(x, lists).0);
    all.iter().filter(is_held).cloned().collect()
}

/// The tables that `lists` leave out and that `all` would add to.
pub fn left_out(all: &[Change], lists: Option<&Effects>) -> Vec<&'static str> {
    let mut out = Vec::new();
    for change in all {
        let table = lists.and_then(|x| is_held(change, x).1);
        out.extend(table.filter(|x| !out.contains(x)));
    }
    out
}

/// `names`, as a list of TOML holds them.
pub(crate) fn quoted(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|x| quote(x.as_bytes())).collect();
    names.join(", ")
}
