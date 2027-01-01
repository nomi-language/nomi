//! A program held to its `nomi.toml`'s lists.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use nomi_project::files::slashed;
use nomi_project::manifest::FILE;
use nomi_text::quote::quote;

use crate::calls::Place;
use crate::diagnostic::{Diagnostic, Related, Spot};
use crate::fix::Fixes;
use crate::lists::{refusals, List, Refusal};
use crate::names::{effect_list, joined, message, REMOVE};
use crate::program::{Program, Walked};

/// The variable of the environment that asks for every refused call
/// (`--all-calls`).
pub const ALL_CALLS: &str = "NOMI_ALL_CALLS";

/// A list's name, as a tool reads it from an error.
const OWN: &str = "effects.self";
const OWN_ENTRY: &str = "effects.self.modules";

/// A public function whose effects are not known: its body, or that of a
/// function that it may run, cannot be read with its type parameters held as
/// their bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undetermined {
    pub at: Place,
    /// A function of a type has the type's name first.
    pub name: String,
    pub is_generic: bool,
    /// The function whose body it is, when it is another's.
    pub through: Option<String>,
    pub why: String,
}

/// Why a program is refused.
#[derive(Debug, Default)]
pub struct Refused {
    /// Every error, that of each refused call first.
    pub all: Vec<Diagnostic>,
    /// For each call, the effect, and what it shares with the calls that a
    /// report gives with it.
    calls: Vec<(String, String)>,
}

impl Refused {
    /// The errors that a report gives: for each effect and the list that it is
    /// over, the first call and how many more there are. `is_every` asks for
    /// each call, and for each place in the project that leads to it.
    pub fn shown(&self, is_every: bool) -> Vec<Diagnostic> {
        if is_every || self.calls.is_empty() {
            return self.all.clone();
        }
        let mut more: HashMap<&str, usize> = HashMap::new();
        for (_, group) in &self.calls {
            *more.entry(group).or_default() += 1;
        }
        let mut out = Vec::new();
        for ((name, group), whole) in self.calls.iter().zip(&self.all) {
            let Some(n) = more.remove(&**group) else {
                continue;
            };
            let mut x = whole.clone();
            if n > 1 {
                let (calls, them) = match n - 1 {
                    1 => ("1 more call has".to_string(), "it"),
                    n => (format!("{n} more calls have"), "them"),
                };
                let hint = format!("and {calls} the effect {name}; --all-calls lists {them}");
                x.hints.push(hint);
            }
            let places = x.related.len();
            x.related.truncate(1);
            if let Some(first) = x.related.first_mut().filter(|_| places > 1) {
                first.message += &match places - 1 {
                    1 => "; and 1 more place in your code; --all-calls lists it".to_string(),
                    n => format!("; and {n} more places in your code; --all-calls lists them"),
                };
            }
            out.push(x);
        }
        out
    }

    /// The errors that the environment asks for.
    pub fn asked(&self) -> Vec<Diagnostic> {
        self.shown(std::env::var_os(ALL_CALLS).is_some_and(|x| !x.is_empty()))
    }
}

/// What the lists of the project say against `walks`, or None. A list whose
/// own text is wrong holds no call. `undetermined` counts when one of the
/// walks is from the public functions.
pub fn refused(
    program: &Program,
    walks: &[Walked],
    undetermined: &[Undetermined],
) -> Option<Refused> {
    let lists = program.lists()?;
    let mut out = Refused {
        all: program.list_problems(walks),
        calls: Vec::new(),
    };
    if out.all.is_empty() {
        let mut fixes = Fixes::default();
        let calls = walks.iter().map(|x| (x.is_tests, &x.calls[..]));
        for (at, of) in refusals(calls, lists, &|x| program.declared(x)) {
            out.all.push(Diagnostic {
                fix: fixes.of(program, &of),
                ..program.error(&of, &walks[at])
            });
            let entry = of.entry.as_deref().unwrap_or_default();
            let (name, package) = (&of.call.name, &of.call.home.package);
            let tests = of.is_tests;
            let group = format!("{name}\0{:?}\0{package}\0{entry}\0{tests}", of.list);
            out.calls.push((name.clone(), group));
        }
        if walks.iter().any(|x| x.is_public) {
            out.all.extend(program.undetermined(undetermined));
        }
    }
    (!out.all.is_empty()).then_some(out)
}

/// The key of a list that a call is held to.
fn key_of(is_tests: bool) -> &'static str {
    match is_tests {
        true => "effects_in_tests",
        false => "effects",
    }
}

impl Program<'_> {
    pub(crate) fn spot(&self, at: &Place) -> Spot {
        let path = self.files.get(&at.file).cloned();
        Spot {
            path: path.unwrap_or_else(|| PathBuf::from(&at.file)),
            line: at.line,
            col: at.col,
        }
    }

    /// An error where the program's text is at `at`.
    fn at(&self, at: &Place, message: String, hints: Vec<String>) -> Diagnostic {
        Diagnostic {
            at: self.spot(at),
            message,
            code: "",
            args: Vec::new(),
            hints,
            related: Vec::new(),
            fix: None,
        }
    }

    /// The errors of what [`Undetermined`] says, when the project's own code is
    /// held to a list.
    pub(crate) fn undetermined(&self, all: &[Undetermined]) -> Vec<Diagnostic> {
        let is_held = self.lists().is_some_and(|x| x.own.is_some());
        let all = all
            .iter()
            .filter(|x| is_held && self.syntax.is_public(&x.at));
        let error = |x: &Undetermined| {
            let name = &x.name;
            let whose = match &x.through {
                None => "its body, with".to_string(),
                Some(of) => format!("it may run `{of}`, whose body, with"),
            };
            let mut hints = vec![format!(
                "{whose} its type parameters held as their bounds, does not lower: {}",
                x.why
            )];
            let mut of = "";
            if x.is_generic {
                of = " for every type it may be called at";
                hints.push("a call that gives it types is checked at those types".to_string());
            }
            let message = format!(
                "the effects of `{name}`{of} are not known, so [effects.self] cannot hold it"
            );
            Diagnostic {
                code: "effects-not-determined",
                args: vec![name.clone(), "self".to_string()],
                ..self.at(&x.at, message, hints)
            }
        };
        all.map(error).collect()
    }

    fn error(&self, x: &Refusal, walk: &Walked) -> Diagnostic {
        let (name, package) = (&x.call.name, &x.call.home.package);
        let entry = x.entry.as_deref().unwrap_or_default();
        let say =
            |who: &str, holder: &str, them: &str| message(who, name, holder, them, &x.allowed);
        let of_package = format!("{package} has");
        let (list, message) = match (x.list, &x.entry) {
            (List::Own, _) if x.is_tests => (
                OWN,
                say("this package's tests have", "[effects.self]", " them"),
            ),
            (List::Own, _) => {
                let who = "this package's own code has";
                (OWN, say(who, "[effects.self]", " it"))
            }
            (List::OwnEntry, _) => {
                let holder = "its entry under [effects.self.modules]";
                (OWN_ENTRY, say(&format!("`{entry}` has"), holder, " it"))
            }
            (List::Dependencies, _) => {
                let holder = "[effects.dependencies]";
                (
                    "effects.dependencies",
                    say(&of_package, holder, " dependencies"),
                )
            }
            (List::Entry, _) => ("dependencies", entry_message(x)),
            (List::Declared, Some(_)) => {
                let who = format!("{package}'s `{entry}` has");
                let holder = "its entry under the package's own [effects.self.modules]";
                (OWN_ENTRY, say(&who, holder, " it"))
            }
            (List::Declared, None) => (OWN, say(&of_package, "its own [effects.self]", " it")),
        };
        let module = match (x.list, &**package) {
            (List::OwnEntry, _) => entry,
            (_, "") => &self.name,
            (_, package) => package,
        };
        let args = [name, list, module].map(str::to_string).into_iter();
        let mut hints = vec![x.call.call.reach()];
        hints.extend(self.help(x));
        Diagnostic {
            code: match x.list {
                List::Declared => "effect-not-declared",
                _ => "effect-not-allowed",
            },
            args: args.chain(x.allowed.iter().cloned()).collect(),
            related: self.leads(x, walk),
            ..self.at(&x.call.at, message, hints)
        }
    }

    /// Where the project's own code leads to a call that a dependency holds.
    fn leads(&self, x: &Refusal, walk: &Walked) -> Vec<Related> {
        let package = &x.call.home.package;
        if package.is_empty() {
            return Vec::new();
        }
        let own: RefCell<HashMap<String, bool>> = RefCell::default();
        let from = &walk.from;
        let is_own = |func| {
            let file = from.walk.declared(func).file;
            if from.walk.is_std(func) || file.is_empty() {
                return false;
            }
            let mut own = own.borrow_mut();
            let home = || self.home(&file).package.is_empty();
            *own.entry(file.clone()).or_insert_with(home)
        };
        let leads = from.leads(&x.call.call, is_own).into_iter();
        let has = format!("has the effect {} in {package}", x.call.name);
        let note = |lead: crate::Lead| {
            let (at, end) = self.shown(&lead.at);
            Related {
                at: self.spot(&at),
                end,
                message: format!("your code {has} here: {}", lead.text),
            }
        };
        leads.map(note).collect()
    }

    /// Which list to add what to, or the other way out.
    fn help(&self, x: &Refusal) -> Vec<String> {
        let (name, home) = (&x.call.name, &x.call.home);
        let (package, key) = (&home.package, key_of(x.is_tests));
        let item = format!("add {}", quote(name.as_bytes()));
        let entry = quote(x.entry.as_deref().unwrap_or_default().as_bytes());
        let lists = additions(x).join(" and ");
        let mut out = Vec::new();
        if x.list == List::Declared {
            if !lists.is_empty() {
                out.push(format!("the project's nomi.toml does not allow {name} to it either; to allow it there, {item} {lists}"));
            }
            let own = match (&x.entry, x.own_denies) {
                (None, _) => "to effects under [effects.self]".to_string(),
                (_, false) => format!("to {entry} under [effects.self.modules]"),
                (_, true) => format!(
                    "to {entry} under [effects.self.modules] and to effects under [effects.self]"
                ),
            };
            let file = self.manifest_of(package);
            out.push(format!("{package} declares fewer effects than its code has, and the fix is in that package: {item} {own} in {file}{REMOVE}"));
            return out;
        }
        if x.list == List::Entry && home.through.len() > 1 {
            let through = joined(&home.through);
            out.push(format!("the project reaches {package} through {through}, and {package} may have what any of their entries allows"));
        }
        if x.ceiling_denies {
            let table = match x.list {
                List::OwnEntry => "[effects.self]",
                _ => "[effects.dependencies]",
            };
            out.push(format!("{key} under {table} does not allow {name} either"));
        }
        let space = if lists.is_empty() { "" } else { " " };
        out.push(format!("{item}{space}{lists} in {FILE}{REMOVE}"));
        out
    }

    /// The manifest of the package with `key`, from the project's root.
    fn manifest_of(&self, key: &str) -> String {
        let of = self.project.packages.iter().find(|x| x.key == key);
        let Some(of) = of else {
            return format!("its {FILE}");
        };
        let path = of.root.join(FILE);
        let path = path.strip_prefix(&self.project.own().root).unwrap_or(&path);
        slashed(path)
    }
}

/// The lists of the project to add to, the one that refuses the call first.
/// Any one of the entries that lead to a package is enough, so the first is
/// named.
fn additions(x: &Refusal) -> Vec<String> {
    let key = key_of(x.is_tests);
    let own = format!("to {key} under [effects.self]");
    let mut out = Vec::new();
    match (x.list, x.call.home.through.first()) {
        (List::Own, _) => return vec![own],
        (List::OwnEntry, _) => {
            let entry = quote(x.entry.as_deref().unwrap_or_default().as_bytes());
            out.push(format!("to {entry} under [effects.self.modules]"));
            out.extend(x.ceiling_denies.then_some(own));
            return out;
        }
        (List::Entry, Some(first)) => out.push(format!("to {key} of {first} under [dependencies]")),
        (List::Declared, Some(first)) if x.entry_denies => {
            out.push(format!("to {key} of {first} under [dependencies]"));
        }
        _ => {}
    }
    if x.list == List::Dependencies || x.ceiling_denies {
        out.push(format!("to {key} under [effects.dependencies]"));
    }
    out
}

/// What is said of a call over the entries that lead to its package.
fn entry_message(x: &Refusal) -> String {
    let (name, home) = (&x.call.name, &x.call.home);
    let package = &home.package;
    let who = format!("{package} has");
    match &home.through[..] {
        [one] if one == package => {
            let holder = "its entry under [dependencies]";
            message(&who, name, holder, " it", &x.allowed)
        }
        [one] => {
            let holder = format!(
                "the entry for {one} under [dependencies], through which the project reaches it,"
            );
            message(&who, name, &holder, " it", &x.allowed)
        }
        all => {
            let allowed = match &x.allowed[..] {
                [] => "no effects".to_string(),
                all => format!("only {}", all.join(", ")),
            };
            let (has, all) = (effect_list(&[name]), joined(all));
            format!("{who} {has}, and the entries for {all} under [dependencies], through which the project reaches it, allow it {allowed}")
        }
    }
}
