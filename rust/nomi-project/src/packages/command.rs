//! The commands as a user types them, with what each prints.

use std::path::{Path, PathBuf};

use nomi_cache::disk::names;

use super::{edit, fetch, reselect, Session};
use crate::manifest::{self, Needs, Requirement};
use crate::paths::{absolute, below, from_to};
use crate::problem::listed;
use crate::version::{compare, is_version, line_rule};
use crate::workspace::{self, Workspace};

/// How `nomi add` is used.
pub const ADD: &str = "usage: nomi add [--offline] [<name>=]<repository>[/<subdir>][@<version>|@<commit>] | [<name>=]<directory>";
/// How `nomi fetch` is used.
pub const FETCH: &str = "usage: nomi fetch [--offline] [--update] [dir]";
/// How `nomi outdated` is used.
pub const OUTDATED: &str = "usage: nomi outdated [dir]";
/// How `nomi remove` is used.
pub const REMOVE: &str = "usage: nomi remove <name>";
/// How `nomi update` is used.
pub const UPDATE: &str = "usage: nomi update [name]";

/// What a command did.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    /// The project's directory.
    pub root: PathBuf,
    /// What it prints on the standard output.
    pub text: String,
    /// The names of the entries whose effects `nomi add` and `nomi update` then
    /// tell of. The program has to be checked for that, so the caller does it.
    pub entries: Vec<String>,
}

fn usage(name: &str) -> Option<&'static str> {
    Some(match name {
        "add" => ADD,
        "fetch" => FETCH,
        "outdated" => OUTDATED,
        "remove" => REMOVE,
        "update" => UPDATE,
        _ => return None,
    })
}

/// Runs the command `name` with `args`, the words after it, or answers None
/// when it is none of these. An error is what the command prints on the
/// standard error before it exits with 1.
pub fn run(name: &str, args: &[String], session: &Session) -> Option<Result<Done, String>> {
    let usage = usage(name)?;
    if args.iter().any(|x| x == "--help" || x == "-h") {
        let text = format!("{usage}\n");
        return Some(Ok(Done {
            text,
            ..Done::default()
        }));
    }
    let mut session = Session {
        settings: session.settings.clone(),
        git: session.git.clone(),
        served: session.served.clone(),
        here: session.here.clone(),
        ..*session
    };
    let mut args = args.to_vec();
    if matches!(name, "add" | "fetch") {
        let count = args.len();
        args.retain(|x| x != "--offline");
        session.is_offline |= args.len() < count;
    }
    let is_reselecting = name == "fetch" && args.iter().any(|x| x == "--update");
    if is_reselecting {
        args.retain(|x| x != "--update");
    }
    let is_flag = |x: &&String| x.len() > 1 && x.starts_with('-');
    let of_directory = matches!(name, "fetch" | "outdated");
    // The words are read in order, and the first that is wrong is the one to
    // tell of.
    let extra = args.iter().position(|x| x != ".").map(|x| x + 1);
    let extra = extra.filter(|x| of_directory && *x < args.len());
    let flag = args.iter().position(|x| is_flag(&x));
    let quoted = |at: usize| nomi_text::quote::quote(args[at].as_bytes());
    match (flag, extra) {
        (Some(at), extra) if extra.is_none_or(|x| at <= x) => {
            let arg = quoted(at);
            return Some(Err(format!("nomi {name}: unknown flag {arg}\n{usage}")));
        }
        (_, Some(at)) => {
            let arg = quoted(at);
            let why = format!("nomi {name}: unexpected argument {arg}\n{usage}");
            return Some(Err(why));
        }
        _ => {}
    }
    let is_count_right = match name {
        "add" | "remove" => args.len() == 1,
        "update" => args.len() < 2,
        _ => true,
    };
    if !is_count_right {
        return Some(Err(usage.to_string()));
    }
    let command = Command {
        name,
        session: &session,
    };
    let arg = args.last().map(String::as_str);
    Some(match name {
        "add" => command.add(arg.unwrap_or_default()),
        "fetch" => command.fetch(arg.unwrap_or("."), is_reselecting),
        "outdated" => command.outdated(arg.unwrap_or(".")),
        "remove" => command.remove(arg.unwrap_or_default()),
        _ => command.update(arg),
    })
}

struct Command<'a> {
    name: &'a str,
    session: &'a Session<'a>,
}

impl Command<'_> {
    /// `why` as this command says it.
    fn failed(&self, why: impl std::fmt::Display) -> String {
        format!("nomi {}: {why}", self.name)
    }

    /// `path` from the directory that the command runs in when it is below
    /// that.
    fn shown(&self, path: &Path) -> String {
        let here = absolute(&self.session.here);
        let path = below(&here, &path.to_string_lossy());
        match path.starts_with(&here) {
            true => from_to(&here, &path),
            false => path.display().to_string(),
        }
    }

    /// The nearest directory from `dir` upward that is a package, or the root
    /// of a workspace.
    fn project(&self, dir: &str) -> Result<PathBuf, String> {
        let path = below(&absolute(&self.session.here), dir);
        let found = std::fs::metadata(&path).map_err(|why| {
            self.failed(match why.kind() {
                std::io::ErrorKind::NotFound => format!("{dir}: no such file or directory"),
                _ => format!("{dir}: {why}"),
            })
        })?;
        let path = match path.parent() {
            Some(parent) if !found.is_dir() => parent,
            _ => &path,
        };
        let files = [manifest::FILE, workspace::FILE];
        let is_it = |x: &&Path| files.iter().any(|file| x.join(file).is_file());
        match path.ancestors().find(is_it) {
            Some(root) => Ok(root.to_path_buf()),
            None => Err(self.failed(format!("no nomi.toml in {} or above it, so there is no project to change; start one with `nomi new <name>`, or make this directory one with `nomi init <name>`", self.shown(path)))),
        }
    }

    /// The project, when it is a package, whose manifest the command edits.
    fn package(&self) -> Result<PathBuf, String> {
        let root = self.project(".")?;
        let instead = format!(
            "run nomi {} in the member whose nomi.toml it changes",
            self.name
        );
        let shown = |x: &Path| self.shown(x);
        let refused = Workspace::refuse_root(&root, &self.session.settings, &instead, &shown);
        refused.map_err(|why| self.failed(why))?;
        Ok(root)
    }

    fn fetch(&self, dir: &str, is_reselecting: bool) -> Result<Done, String> {
        let root = self.project(dir)?;
        let done = match is_reselecting {
            true => reselect(&root, self.session),
            false => fetch(&root, self.session),
        };
        let done = done.map_err(|why| self.failed(why))?;
        let mut text = String::new();
        for x in &done.changes {
            let (Some(from), Some(to)) = (&x.from, &x.to) else {
                continue;
            };
            if is_version(from) && is_version(to) && compare(to, from).is_lt() {
                let id = &x.id;
                text += &format!("{id} {from} -> {to} (down: no package asks for more)\n");
            }
        }
        let (count, root) = (done.packages.len(), self.shown(&done.root));
        let s = plural(count);
        text += &format!("{count} package{s} in the package cache for {root}\n");
        Ok(Done {
            root: done.root,
            text,
            entries: Vec::new(),
        })
    }

    fn add(&self, arg: &str) -> Result<Done, String> {
        let root = self.package()?;
        let named = arg.split_once('=');
        let named = named.filter(|x| !x.0.contains(['/', '\\', '.', '@']));
        let (name, arg) = named.unwrap_or(("", arg));
        let name = Some(name).filter(|x| !x.is_empty());
        let added = match is_directory(arg) {
            true => edit::add_directory(&root, name, arg, self.session),
            false => edit::add(&root, name, arg, self.session),
        };
        let added = added.map_err(|why| self.failed(why))?;
        let (name, release) = (&added.name, &added.release);
        let (repo, version) = (&release.id.repo, &release.version);
        let mut text = match &added.dir {
            Some(dir) => format!("added {name} from {dir} (import {name})\n"),
            None => {
                let held = format!(", at the version the project already takes {repo} at");
                let note = match (added.is_held, added.is_pinned) {
                    (true, _) => &held,
                    (_, true) => ", at this nomi's own release: a release takes the first-party libraries at its version",
                    _ => "",
                };
                format!("added {name}, {release} (import {name}){note}\n")
            }
        };
        for name in &added.moved {
            text += &format!("moved {name} to {version} with it, since one tag versions {repo}\n");
        }
        for x in &added.moved_in {
            let (names, member) = (listed(&x.names), &x.member);
            text += &format!("moved {names} in {member} to {version} with it, since the workspace takes one version of {repo}\n");
        }
        Ok(Done {
            root,
            text,
            entries: vec![added.name],
        })
    }

    /// The entry that `arg` names, by its name or by its package.
    fn entry(&self, root: &Path, arg: &str) -> Result<Requirement, String> {
        let needs = Needs::load(root, &self.session.settings);
        let needs = needs.map_err(|why| self.failed(why))?;
        let Some(needs) = needs else {
            let root = self.shown(root);
            return Err(self.failed(format!("no nomi.toml in {root}")));
        };
        let find = |is: &dyn Fn(&&Requirement) -> bool| needs.dependencies.iter().find(is);
        let found = find(&|x| x.name == arg);
        let found = found.or_else(|| find(&|x| !x.id.is_empty() && x.id.to_string() == arg));
        let none = || self.failed(format!("nomi.toml has no dependency {arg}"));
        found.cloned().ok_or_else(none)
    }

    fn remove(&self, arg: &str) -> Result<Done, String> {
        let root = self.package()?;
        let name = self.entry(&root, arg)?.name;
        let mut uses = Vec::new();
        self.uses(&root, "", &name, &mut uses);
        if let [first, more @ ..] = &uses[..] {
            let more = match more.len() {
                0 => String::new(),
                count => format!(" (and {count} more use{})", plural(count)),
            };
            return Err(self.failed(format!("{first}{more}; remove the import first")));
        }
        let removed = edit::remove(&root, &name, self.session);
        let removed = removed.map_err(|why| self.failed(why))?;
        let Requirement {
            id, version, dir, ..
        } = &removed.entry;
        let mut text = match &**dir {
            "" => format!("removed {name} ({id} {version})\n"),
            dir => format!("removed {name} (from {dir})\n"),
        };
        for x in removed.unneeded.iter().filter(|x| x.id != *id) {
            text += &format!("removed {x}, which nothing else needs\n");
        }
        Ok(Done {
            root,
            text,
            entries: Vec::new(),
        })
    }

    /// Finds where a file below `dir` of the package imports `name`. `path` is
    /// what leads to `dir` from the package's root. A directory that is a
    /// package of its own is left out.
    fn uses(&self, dir: &Path, path: &str, name: &str, out: &mut Vec<String>) {
        for (entry, is_dir) in names(dir).unwrap_or_default() {
            let at = dir.join(&entry);
            let path = format!("{path}{entry}");
            if is_dir {
                let is_other = entry.starts_with('.') || entry == "node_modules";
                if !is_other && !at.join(manifest::FILE).is_file() {
                    self.uses(&at, &format!("{path}/"), name, out);
                }
            } else if entry.ends_with(".nomi") {
                // A file that cannot be read says nothing.
                let text = std::fs::read(&at).unwrap_or_default();
                let imports = self.session.host.imports(&String::from_utf8_lossy(&text));
                let uses = imports.iter().filter(|x| x.name == name);
                out.extend(uses.map(|x| format!("{path}:{} imports {name}", x.line)));
            }
        }
    }

    fn update(&self, arg: Option<&str>) -> Result<Done, String> {
        let (root, only) = match arg {
            None => (self.project(".")?, None),
            Some(arg) => {
                let root = self.package()?;
                let only = self.entry(&root, arg)?.name;
                (root, Some(only))
            }
        };
        self.session.host.updating(&root);
        let updated = edit::update(&root, only.as_deref(), self.session);
        let updated = updated.map_err(|why| self.failed(why))?;
        let mut text = String::new();
        for x in &updated.at_commit {
            let (name, version) = (&x.name, &x.version);
            text += &format!("{name} is at commit {version}, which nomi update leaves as it is\n");
        }
        if updated.changes.is_empty() {
            text += &match only {
                None => "every repository of the build is at the latest release of its line\n"
                    .to_string(),
                Some(_) if !updated.at_commit.is_empty() => String::new(),
                Some(name) => format!("{name} is at the latest release of its line\n"),
            };
        }
        for x in &updated.changes {
            let id = &x.id;
            text += &match (&x.from, &x.to) {
                (None, to) => {
                    let to = to.as_deref().unwrap_or_default();
                    format!("{id} {to} (added: an updated package requires it)\n")
                }
                (Some(from), None) => format!("{id} {from} (removed: nothing needs it any more)\n"),
                (Some(from), Some(to)) => {
                    let note = match updated.raised.contains(&id.repo) {
                        true => " (only a dependency names it)",
                        false => "",
                    };
                    format!("{id} {from} -> {to}{note}\n")
                }
            };
        }
        for x in &updated.later {
            let Requirement { id, version, .. } = &x.entry;
            let (repo, newest, rule) = (&id.repo, &x.newest, line_rule(version));
            text += &format!("{repo} has {newest}, past the {version} the project takes; {rule}, which nomi update does not leave: `nomi add {id}@{newest}` takes it\n");
        }
        Ok(Done {
            root,
            text,
            entries: updated.entries,
        })
    }

    fn outdated(&self, dir: &str) -> Result<Done, String> {
        let root = self.project(dir)?;
        let behind = edit::outdated(&root, self.session);
        let behind = behind.map_err(|why| self.failed(why))?;
        let mut rows = vec![[
            "repository",
            "version",
            "latest in its line",
            "latest",
            "reached",
        ]
        .map(String::from)
        .to_vec()];
        rows.extend(behind.into_iter().map(|x| {
            let reached = match x.via.is_empty() {
                true => "direct".to_string(),
                false => format!("through {}", listed(&x.via)),
            };
            vec![x.repo, x.version, x.in_line, x.newest, reached]
        }));
        let text = match rows.len() {
            1 => "every repository of the build is at its latest release\n".to_string(),
            _ => columns(&rows),
        };
        Ok(Done {
            root,
            text,
            entries: Vec::new(),
        })
    }
}

/// The rows as lines. Each text but a row's last is as wide as the widest in
/// its column, and two blanks more. A column goes on only for as long as each
/// row has a text after the one in it.
pub fn columns(rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for (at, row) in rows.iter().enumerate() {
        let Some((last, texts)) = row.split_last() else {
            continue;
        };
        for (column, text) in texts.iter().enumerate() {
            let is_in = |x: &&Vec<String>| x.len() > column + 1;
            let above = rows[..at].iter().rev().take_while(is_in);
            let of_column = above.chain(rows[at..].iter().take_while(is_in));
            let width = of_column.map(|x| x[column].chars().count()).max();
            let width = width.unwrap_or_default() + 2;
            out += &format!("{text:width$}");
        }
        out += &format!("{last}\n");
    }
    out
}

/// Whether the word after `nomi add` names a directory. A repository starts
/// with no dot and no slash.
fn is_directory(arg: &str) -> bool {
    let starts = ["./", "../", ".\\", "..\\"];
    matches!(arg, "." | "..")
        || Path::new(arg).is_absolute()
        || starts.iter().any(|x| arg.starts_with(x))
}

fn plural(count: usize) -> &'static str {
    match count {
        1 => "",
        _ => "s",
    }
}
