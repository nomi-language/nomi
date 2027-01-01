//! What the programs of a project reach together: what `nomi effects` reports
//! and writes, and what `nomi add` and `nomi update` say of a dependency.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use nomi_project::manifest::{Effects, OwnEffects};

use crate::crossings::shown;
use crate::diagnostic::Diagnostic;
use crate::lists::{refusals, tightest, Refusal};
use crate::names::{calls, effect_list, is_listed, wrapped};
use crate::program::{Charged, Program, Walked};
use crate::refusal::Undetermined;
use crate::tree::Trees;

/// What the programs of one project have.
#[derive(Default)]
pub struct Reach {
    /// The project's directory.
    pub root: PathBuf,
    pub project: String,
    /// The packages that the programs have files of beside the project's.
    pub packages: BTreeSet<String>,
    /// The entries of `[dependencies]` through which they have them.
    pub entries: BTreeSet<String>,
    /// The project's modules that they have.
    pub modules: BTreeSet<String>,
    pub lists: Option<Effects>,
    /// Each walk, by whether it is of tests.
    pub(crate) walks: Vec<(bool, Vec<Charged>)>,
    /// What is wrong with the lists' own text.
    pub problems: Vec<Diagnostic>,
    /// The public functions whose effects are not known at every type.
    pub undetermined: Vec<Diagnostic>,
    declared: BTreeMap<String, OwnEffects>,
    pub(crate) trees: Trees,
}

/// The effects of what one entry of `[dependencies]` leads to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryReach {
    pub key: String,
    pub effects: Vec<String>,
    /// Those that the tests alone reach.
    pub effects_in_tests: Vec<String>,
}

/// A call that `nomi effects --why` tells of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    pub name: String,
    /// The project, or the dependency that holds it.
    pub package: String,
    /// The file as the code of its own package imports it, and where it is.
    pub import: String,
    pub path: PathBuf,
    /// Where what it calls starts, and the line and the column that it ends
    /// before, both from 1.
    pub start: (i32, i32),
    pub end: (i32, i32),
    pub site: String,
    pub callee: String,
    pub is_tests: bool,
    pub reach: String,
    pub through: Vec<String>,
}

fn add(to: &mut Vec<Diagnostic>, from: Vec<Diagnostic>) {
    for x in from {
        if !to.contains(&x) {
            to.push(x);
        }
    }
}

impl Reach {
    /// Adds `program`, one of the same project as those before it, with what
    /// `nomi check` walks of it.
    pub fn add(&mut self, program: &Program, walks: Vec<Walked>, undetermined: &[Undetermined]) {
        let own = program.project.own();
        if self.project.is_empty() {
            self.project = program.name.clone();
            self.root = own.root.clone();
            self.lists = program.lists().cloned();
        }
        let required = program.required();
        for x in &required {
            let declared = program.declared(&x.key).cloned();
            self.declared.extend(declared.map(|y| (x.key.clone(), y)));
        }
        self.packages.extend(required.iter().map(|x| x.key.clone()));
        self.entries.extend(program.entries());
        self.modules.extend(program.modules());
        add(&mut self.problems, program.list_problems(&[]));
        add(&mut self.undetermined, program.undetermined(undetermined));
        for walk in walks {
            self.trees.add(program, &walk, undetermined);
            self.walks.push((walk.is_tests, walk.calls));
        }
    }

    /// The calls of each walk, and whether it is of tests.
    fn held(&self) -> impl Iterator<Item = (bool, &[Charged])> {
        self.walks.iter().map(|x| (x.0, &x.1[..]))
    }

    /// The smallest lists that everything the programs have is within. A
    /// module gets one where the project's lists give modules theirs.
    pub fn tightest(&self) -> Effects {
        self.tightest_for(self.lists.as_ref())
    }

    /// The same, when the project's lists are `lists`.
    pub(crate) fn tightest_for(&self, lists: Option<&Effects>) -> Effects {
        let own = lists.and_then(|x| x.own.as_ref());
        let is_keyed = own.is_some_and(|x| x.modules.is_some() || x.entries_required);
        let modules: Option<Vec<_>> = is_keyed.then(|| self.modules.iter().cloned().collect());
        let entries: Vec<_> = self.entries.iter().cloned().collect();
        tightest(self.held(), &entries, modules.as_deref())
    }

    /// Each call that `lists` do not allow.
    pub fn refused(&self, lists: &Effects) -> Vec<Refusal<'_>> {
        let all = refusals(self.held(), lists, &|x| self.declared.get(x));
        all.into_iter().map(|x| x.1).collect()
    }

    /// The effects of each entry of `[dependencies]`, by its key.
    pub fn of_entries(&self) -> Vec<EntryReach> {
        let of = tightest(self.held(), &Vec::from_iter(self.entries.clone()), None);
        let of = of.dependencies.unwrap_or_default();
        let in_tests = |key: &str| of.entries_in_tests.get(key).cloned().unwrap_or_default();
        let entry = |(key, effects): (&String, &Vec<String>)| EntryReach {
            key: key.clone(),
            effects: effects.clone(),
            effects_in_tests: in_tests(key),
        };
        of.entries.iter().map(entry).collect()
    }

    /// The effects of each module of the project, by its import, whether the
    /// lists give modules theirs or not.
    pub fn of_modules(&self) -> BTreeMap<String, Vec<String>> {
        let modules: Vec<_> = self.modules.iter().cloned().collect();
        let of = tightest(self.held(), &[], Some(&modules));
        of.own.and_then(|x| x.modules).unwrap_or_default()
    }

    /// The effects of one module of the project, by its import. None when no
    /// program has it.
    pub fn of_module(&self, module: &str) -> Option<EntryReach> {
        if !self.modules.contains(module) {
            return None;
        }
        let of = |in_tests: bool| {
            let walks = self.walks.iter().filter(move |x| x.0 == in_tests);
            let calls = walks.flat_map(|x| &x.1);
            let calls = calls.filter(|x| x.home.package.is_empty() && x.home.import == module);
            let names = calls.map(|x| &x.name).filter(|x| is_listed(x));
            names.cloned().collect::<BTreeSet<String>>()
        };
        let (run, tests) = (of(false), of(true));
        Some(EntryReach {
            key: module.to_string(),
            effects_in_tests: tests.difference(&run).cloned().collect(),
            effects: run.into_iter().collect(),
        })
    }

    /// Each call that has the effect `name`, or that is in the package or the
    /// module of that name.
    pub fn why(&self, name: &str) -> Result<Vec<Why>, String> {
        let is_effect = name.starts_with("std::");
        let (mut out, mut seen, mut names) = (Vec::new(), HashSet::new(), BTreeSet::new());
        for (is_tests, calls) in &self.walks {
            for x in calls {
                names.insert(&*x.name);
                let home = &x.home;
                let is_own = home.package.is_empty();
                let package = if is_own { &self.project } else { &home.package };
                let is_it = match is_effect {
                    true => x.name == name,
                    false => package == name || is_own && home.import == name,
                };
                if is_it && seen.insert(x.key()) {
                    out.push(Why {
                        name: x.name.clone(),
                        package: package.clone(),
                        import: home.import.clone(),
                        path: home.path.clone(),
                        start: (x.at.line, x.at.col),
                        end: x.end,
                        site: x.site(),
                        callee: shown(&x.call.callee).to_string(),
                        is_tests: *is_tests,
                        reach: x.call.reach(),
                        through: home.through.clone(),
                    });
                }
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
        let lacks = match is_effect {
            true => format!("this program does not have {}", effect_list(&[name])),
            false => format!("nothing in {name} has effects in this program"),
        };
        let has = effect_list(&Vec::from_iter(names));
        let from = [&self.project].into_iter().chain(&self.packages);
        let from: Vec<&str> = from.map(String::as_str).collect();
        let from = from.join(", ");
        Err(format!(
            "{lacks}; it has {has}, and its code comes from {from}"
        ))
    }

    /// What `nomi effects --why` prints of `all`, which are for `name`. Those
    /// after the first `limit` are only counted.
    pub fn why_text(&self, name: &str, all: &[Why], limit: usize) -> String {
        let is_effect = name.starts_with("std::");
        let n = calls(all.len());
        let (have, has) = match all.len() {
            1 => ("has", "has an effect"),
            _ => ("have", "have effects"),
        };
        let mut out = if is_effect {
            format!("{n} {have} {}:\n", effect_list(&[name]))
        } else if name == self.project {
            format!("{n} in this project's own files {has}:\n")
        } else {
            format!("{n} in {name} {has}:\n")
        };
        for x in all.iter().take(limit) {
            let of = match is_effect {
                false => format!(": {}", x.name),
                true if x.package != self.project => format!(" in {}", x.package),
                true => String::new(),
            };
            out += &format!("  {}{of}\n    {}\n", x.site, x.reach);
        }
        if all.len() > limit {
            out += &format!("  and {} more\n", calls(all.len() - limit));
        }
        out
    }
}

impl EntryReach {
    /// Every effect, with whether the tests alone reach it.
    pub fn all(&self) -> BTreeMap<&str, bool> {
        let run = self.effects.iter().map(|x| (&**x, false));
        run.chain(self.effects_in_tests.iter().map(|x| (&**x, true)))
            .collect()
    }

    /// The lines under the entry's key.
    pub fn text(&self, indent: &str) -> String {
        let name = |(name, is_tests): (&str, bool)| match is_tests {
            true => format!("{name} (tests only)"),
            false => name.to_string(),
        };
        let names: Vec<_> = self.all().into_iter().map(name).collect();
        match names.is_empty() {
            true => format!("{indent}no effects\n"),
            false => format!("{}\n", wrapped(indent, &names)),
        }
    }
}

/// Whether no list needs a name for the effect.
pub(crate) fn is_free(name: &str) -> bool {
    !is_listed(name)
}
