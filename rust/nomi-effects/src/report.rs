//! `nomi effects`: its words, and what it prints of a project.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nomi_project::files::slashed;
use nomi_project::manifest::{Effects, FILE};
use nomi_project::Settings;
use nomi_text::quote::quote;

use crate::diagnostic::Diagnostic;
use crate::json::{text, texts, Json};
use crate::lists::{changes, held, key, left_out, Change, List};
use crate::names::{calls, wrapped};
use crate::reach::{EntryReach, Reach, Why};
use crate::write::written;

/// How `nomi effects` is used.
pub const USAGE: &str = "usage: nomi effects [--write | --check | --why <name> | --tree [--tests]] [--format text|json|mermaid] [path]";

/// What a command line asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Report,
    Write,
    /// The command fails when the lists are not the smallest.
    Check,
    Why(String),
    Tree {
        /// Each test's tree, and not a line for the tests of a file.
        has_tests: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    #[default]
    Text,
    Json,
    Mermaid,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub path: PathBuf,
    pub mode: Mode,
    pub form: Form,
}

impl Args {
    /// Reads the words after `effects`.
    pub fn parse(args: &[String]) -> Result<Args, String> {
        let refuse = |why: String| Err(format!("nomi effects: {why}\n{USAGE}"));
        let (mut path, mut why) = ("", "");
        let (mut write, mut check, mut tree, mut tests) = (false, false, false, false);
        let (mut json, mut mermaid) = (false, false);
        let mut words = args.iter().map(String::as_str);
        while let Some(word) = words.next() {
            let flag = match word {
                "--write" => Some(&mut write),
                "--check" => Some(&mut check),
                "--tree" => Some(&mut tree),
                "--tests" => Some(&mut tests),
                _ => None,
            };
            if let Some(flag) = flag {
                *flag = true;
                continue;
            }
            let (name, value) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (word, None),
            };
            if ["--format", "--why"].contains(&name) {
                let Some(value) = value.or_else(|| words.next()) else {
                    return refuse(format!("{name} needs a value"));
                };
                match (name, value) {
                    ("--why", value) => why = value,
                    (_, "text") => {}
                    (_, "json") => json = true,
                    (_, "mermaid") => mermaid = true,
                    (_, other) => {
                        let other = quote(other.as_bytes());
                        return refuse(format!(
                            "unknown format {other}; use text, json or mermaid"
                        ));
                    }
                }
                continue;
            }
            if word.len() > 1 && word.starts_with('-') {
                return refuse(format!("unknown flag {}", quote(word.as_bytes())));
            }
            if !path.is_empty() {
                return refuse(format!("unexpected argument {}", quote(word.as_bytes())));
            }
            path = word;
        }
        let modes = [
            ("--check", check),
            ("--tree", tree),
            ("--why", !why.is_empty()),
            ("--write", write),
        ];
        let modes: Vec<_> = modes.iter().filter(|x| x.1).map(|x| x.0).collect();
        if modes.len() > 1 {
            return refuse(format!("{} do not go together", modes.join(" and ")));
        }
        if tests && !tree {
            return refuse("--tests goes with --tree".to_string());
        }
        if mermaid && !tree {
            return refuse("--format mermaid goes with --tree".to_string());
        }
        if json && tree {
            return refuse("--tree prints text or mermaid".to_string());
        }
        Ok(Args {
            path: PathBuf::from(if path.is_empty() { "." } else { path }),
            mode: match modes.first() {
                Some(&"--check") => Mode::Check,
                Some(&"--tree") => Mode::Tree { has_tests: tests },
                Some(&"--why") => Mode::Why(why.to_string()),
                Some(_) => Mode::Write,
                None => Mode::Report,
            },
            form: match (json, mermaid) {
                (true, _) => Form::Json,
                (_, true) => Form::Mermaid,
                _ => Form::Text,
            },
        })
    }
}

/// What the reports need of the command.
pub struct Host<'h> {
    pub settings: &'h Settings,
    /// An error on one line.
    pub line: &'h dyn Fn(&Diagnostic) -> String,
    /// Puts a text in a file.
    pub save: &'h dyn Fn(&Path, &str) -> Result<(), String>,
}

/// What a report prints, and whether the command then fails.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub is_failed: bool,
}

/// Reports on each package of a workspace, as `nomi effects` does at its root:
/// `of` answers the report of one, and `print` is given the text of each as it
/// comes. A member is its directory and what a report calls it. Answers
/// whether the command fails, which one report's failure makes it. An error
/// ends it.
pub fn of_members(
    args: &Args,
    members: &[(PathBuf, String)],
    of: &mut dyn FnMut(&Args) -> Result<Said, String>,
    print: &mut dyn FnMut(&str),
) -> Result<bool, String> {
    let mut is_failed = false;
    for (at, (path, name)) in members.iter().enumerate() {
        // A report in JSON names its project itself.
        if args.form != Form::Json {
            let above = if at > 0 { "\n" } else { "" };
            print(&format!("{above}{name}:\n"));
        }
        let said = of(&Args {
            path: path.clone(),
            ..args.clone()
        })?;
        print(&said.text);
        is_failed |= said.is_failed;
    }
    Ok(is_failed)
}

/// One report on the lists.
struct Report<'r> {
    of: &'r Reach,
    tight: Effects,
    /// How the lists differ from the smallest, as far as they ask for those.
    /// All of it for `--write`.
    changes: Vec<Change>,
    left_out: Vec<&'static str>,
    /// The tables that `--write` wrote.
    written: String,
}

impl Reach {
    /// What `nomi effects` prints for `args`. `is_file` when they name a file,
    /// whose own tests are then in its tree.
    pub fn report(&self, args: &Args, is_file: bool, host: &Host) -> Result<Said, String> {
        let said = |text| Said {
            text,
            is_failed: false,
        };
        match &args.mode {
            Mode::Why(name) => {
                let all = self.why(name).map_err(|x| format!("nomi effects: {x}"))?;
                Ok(said(match args.form {
                    Form::Json => why_json(name, &all).document(),
                    _ => self.why_text(name, &all, usize::MAX),
                }))
            }
            Mode::Tree { has_tests } => {
                let has_tests = *has_tests || is_file;
                Ok(said(match args.form {
                    Form::Mermaid => self.trees.mermaid(has_tests),
                    _ => self.trees.text(has_tests),
                }))
            }
            _ => self.lists_report(args, host),
        }
    }

    fn lists_report(&self, args: &Args, host: &Host) -> Result<Said, String> {
        let tight = self.tightest();
        let lists = self.lists.as_ref();
        let all = changes(lists, &tight);
        let mut report = Report {
            of: self,
            changes: held(&all, lists),
            left_out: left_out(&all, lists),
            written: String::new(),
            tight,
        };
        if args.mode == Mode::Write {
            report.changes = all;
            if lists.is_none() || !report.changes.is_empty() {
                let done = self.write(&report.tight, host);
                report.written = done.map_err(|x| format!("nomi effects --write: {x}"))?;
            }
        }
        let is_check = args.mode == Mode::Check;
        let text = match (args.form, &args.mode) {
            (Form::Json, _) => report.json(host).document(),
            (_, Mode::Write) => report.written(),
            (_, Mode::Check) => report.table(true, host),
            _ => report.text(host),
        };
        let has_problem = !self.problems.is_empty() || !self.undetermined.is_empty();
        let is_wrong = !report.changes.is_empty() || has_problem;
        Ok(Said {
            text,
            is_failed: is_check && lists.is_some() && is_wrong,
        })
    }

    /// Puts `lists` in the project's manifest, and answers their tables.
    pub(crate) fn write(&self, lists: &Effects, host: &Host) -> Result<String, String> {
        let path = self.root.join(FILE);
        let text = fs::read_to_string(&path).map_err(|x| {
            let why = match x.kind() {
                ErrorKind::NotFound => "no such file or directory".to_string(),
                _ => x.to_string(),
            };
            format!("open {}: {why}", slashed(&path))
        })?;
        let done = written(&path, &text, lists, host.settings);
        let (edited, tables) = done.map_err(|x| format!("{}: {x}", slashed(&path)))?;
        (host.save)(&path, &edited)?;
        Ok(tables)
    }
}

/// A line for a table that is not there, when what it is for has effects.
fn left_out_line(table: &str) -> &'static str {
    match table {
        key::OWN => "nomi.toml has no [effects.self] table, so the project's own code is not held; nomi effects --write writes one\n",
        _ => "nomi.toml has no [effects.dependencies] table and no [dependencies] entry with an effects key, so the dependencies are not held; nomi effects --write writes them\n",
    }
}

impl Report<'_> {
    fn text(&self, host: &Host) -> String {
        let row = |name: &str, names: &[String]| {
            let line = wrapped(&format!("  {name:<19}"), names);
            format!("{line}\n")
        };
        let own = self.tight.own.clone().unwrap_or_default();
        let deps = self.tight.dependencies.clone().unwrap_or_default();
        let mut out = format!("self: {}\n", self.of.project);
        out += &row("effects", &own.effects);
        out += &row("effects_in_tests", &own.effects_in_tests);
        out += "\ndependencies\n";
        out += &row("effects", &deps.effects.unwrap_or_default());
        out += &row("effects_in_tests", &deps.effects_in_tests);
        let entries = self.of.of_entries();
        if entries.is_empty() {
            out += &row("entries", &[]);
        } else {
            out += "  entries\n";
        }
        for x in entries {
            out += &format!("    {}\n{}", x.key, x.text("      "));
        }
        out + "\n" + &self.table(false, host)
    }

    /// How the lists differ from the smallest, and what `nomi check` makes of
    /// them.
    fn table(&self, is_check: bool, host: &Host) -> String {
        let mut problems = self.of.problems.iter().chain(&self.of.undetermined);
        let problems = Vec::from_iter(&mut problems);
        let none = "nomi.toml has no [effects.self] or [effects.dependencies] table";
        let mut out = match &self.of.lists {
            None if is_check => {
                format!("{none}, so there is nothing to hold; nomi effects --write writes them\n")
            }
            None => format!("{none}; nomi effects --write writes these\n"),
            Some(_) if self.changes.is_empty() => {
                let what = if is_check {
                    "the effects the program has"
                } else {
                    "this"
                };
                format!("nomi.toml's [effects] tables allow exactly {what}\n")
            }
            Some(lists) => {
                let mut out = "nomi.toml's [effects] tables differ:\n".to_string();
                out += &self.change_lines("missing", "unused");
                let what = if is_check {
                    "the tightest tables"
                } else {
                    "the tables above"
                };
                if problems.is_empty() {
                    out += &match self.of.refused(lists).len() {
                        0 => {
                            "nomi check passes; an unused name allows an effect nothing here has\n"
                                .to_string()
                        }
                        n => format!(
                            "nomi check refuses {}; nomi effects --write writes {what}\n",
                            calls(n)
                        ),
                    };
                }
                out
            }
        };
        if !is_check {
            out.extend(self.left_out.iter().map(|x| left_out_line(x)));
        }
        for x in &problems {
            out += &format!("{}\n", (host.line)(x));
        }
        match problems.len() {
            0 => {}
            1 => out += "nomi check fails on the problem above\n",
            n => out += &format!("nomi check fails on the {n} problems above\n"),
        }
        out + &self.declared_less_lines()
    }

    fn change_lines(&self, added: &str, removed: &str) -> String {
        let labels = self.changes.iter().map(|x| x.label().len());
        let width = labels.max().unwrap_or(0);
        let line = |x: &Change| {
            let word = if x.is_added { added } else { removed };
            let name = match &*x.name {
                "" if key::KEYED.contains(&x.list) => "(an empty entry)",
                "" if [key::OWN, key::DEPENDENCIES].contains(&x.list) => "(the table)",
                "" => "(an empty list)",
                name => name,
            };
            format!("  {word:<8} {:<width$}  {name}\n", x.label())
        };
        self.changes.iter().map(line).collect()
    }

    /// Each effect that a dependency's own manifest does not allow it, which
    /// no list of the project can.
    fn declared_less(&self) -> Vec<(String, String)> {
        let mut seen = HashSet::new();
        let all = self.of.refused(&self.tight).into_iter();
        let all = all.filter(|x| x.list == List::Declared);
        let all = all.map(|x| (x.call.home.package.clone(), x.call.name.clone()));
        all.filter(|x| seen.insert(x.clone())).collect()
    }

    fn declared_less_lines(&self) -> String {
        let line = |(package, name): (String, String)| {
            format!("{package} declares fewer effects than its code has: its own [effects.self] does not allow {name}, and nomi check refuses it until it does\n")
        };
        self.declared_less().into_iter().map(line).collect()
    }

    fn written(&self) -> String {
        if self.written.is_empty() {
            return "nomi.toml's [effects] tables are current\n".to_string();
        }
        let mut out = format!("wrote nomi.toml's [effects] tables:\n\n{}", self.written);
        if self.of.lists.is_some() {
            out += &format!("\n{}", self.change_lines("added", "removed"));
        }
        out + &self.declared_less_lines()
    }

    fn json(&self, host: &Host) -> Json {
        let own = self.tight.own.clone().unwrap_or_default();
        let deps = self.tight.dependencies.clone().unwrap_or_default();
        let entry = |x: &EntryReach| {
            Json::Object(vec![
                ("package", text(&x.key)),
                ("effects", texts(&x.effects)),
                ("effects_in_tests", texts(&x.effects_in_tests)),
            ])
        };
        let entries = self.of.of_entries();
        let less = self.declared_less().into_iter().map(|(package, name)| {
            Json::Object(vec![("package", text(&package)), ("name", text(&name))])
        });
        let table = |lists: &Effects| {
            let problems = self.of.problems.iter().map(|x| Json::Text((host.line)(x)));
            Json::Object(vec![
                (
                    "changes",
                    Json::List(self.changes.iter().map(change).collect()),
                ),
                ("left_out", texts(&self.left_out)),
                ("refused", Json::Count(self.of.refused(lists).len())),
                ("problems", Json::List(problems.collect())),
            ])
        };
        Json::Object(vec![
            ("project", text(&self.of.project)),
            (
                "self",
                Json::Object(vec![
                    ("effects", texts(&own.effects)),
                    ("effects_in_tests", texts(&own.effects_in_tests)),
                ]),
            ),
            (
                "dependencies",
                Json::Object(vec![
                    ("effects", texts(deps.effects.iter().flatten())),
                    ("effects_in_tests", texts(&deps.effects_in_tests)),
                    ("entries", Json::List(entries.iter().map(entry).collect())),
                ]),
            ),
            ("table", self.of.lists.as_ref().map_or(Json::Null, table)),
            ("written", Json::Bool(!self.written.is_empty())),
            ("declared_less", Json::List(less.collect())),
        ])
    }
}

fn change(x: &Change) -> Json {
    let word = if x.is_added { "add" } else { "remove" };
    let mut out = vec![("change", text(word)), ("list", text(x.list))];
    if !x.entry.is_empty() {
        let is_module = x.list == key::MODULES;
        out.push((if is_module { "module" } else { "package" }, text(&x.entry)));
    }
    out.push(("name", text(&x.name)));
    Json::Object(out)
}

fn why_json(name: &str, all: &[Why]) -> Json {
    let call = |x: &Why| {
        let mut out = vec![
            ("name", text(&x.name)),
            ("package", text(&x.package)),
            ("site", text(&x.site)),
            ("callee", text(&x.callee)),
            ("tests", Json::Bool(x.is_tests)),
            ("reach", text(&x.reach)),
        ];
        if !x.through.is_empty() {
            out.push(("through", texts(&x.through)));
        }
        Json::Object(out)
    };
    let all = Json::List(all.iter().map(call).collect());
    Json::Object(vec![("name", text(name)), ("calls", all)])
}
