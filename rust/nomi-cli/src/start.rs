//! `nomi new` and `nomi init`, which start a project (cmd/nomi/packages_cmd.go,
//! cmd/nomi/init_cmd.go).
//!
//! The Go command has the text of each file as a constant of its own. The
//! ones here are held to it by the command lines that both sides run.

use std::fs;
use std::io;
use std::path::Path;

use nomi_cache::version::release;
use nomi_compile::command::{is_flag, say, unknown_flag, Ended};
use nomi_compile::std::locale_data;
use nomi_host::words;
use nomi_project::files::{joined, nomi_files_but, shown};
use nomi_project::manifest::{is_package_name, is_tool};
use nomi_project::{listed, manifest, Problem, Settings, Workspace};
use nomi_syntax::ast::NodeKind;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;
use nomi_vm::Standard;

pub const NEW: &str = "usage: nomi new <name> [dir]";
pub const INIT: &str = "usage: nomi init <name>";

const MAIN: &str = include_str!("start/main.txt");
const AGENTS: &str = include_str!("start/agents.txt");

/// What a workspace's root is told of a package there.
const APART: &str = "a package goes in a directory of its own, as its members do";

/// The manifest of the package `name`, which needs the `release` that writes it.
/// A command that is built from its source is none.
fn manifest_text(name: &str, release: Option<&str>, entries: &[String]) -> String {
    let entries: Vec<String> = entries.iter().map(|x| quote(x.as_bytes())).collect();
    let (name, entries) = (quote(name.as_bytes()), entries.join(", "));
    let needs = release.map(|x| format!("nomi = {}\n", quote(x.as_bytes())));
    let needs = needs.unwrap_or_default();
    format!("[package]\nname = {name}\n{needs}entry_points = [{entries}]\n")
}

struct Command {
    name: &'static str,
    usage: &'static str,
}

impl Command {
    fn failed(&self, why: impl std::fmt::Display) -> String {
        format!("nomi {}: {why}", self.name)
    }

    /// The words, of which none may be a flag.
    fn words<'a>(&self, args: &'a [String]) -> Result<Vec<&'a str>, String> {
        let name = format!("nomi {}", self.name);
        match args.iter().find(|x| is_flag(x)) {
            Some(flag) => Err(unknown_flag(&name, flag, self.usage)),
            None => Ok(args.iter().map(String::as_str).collect()),
        }
    }

    fn check_name(&self, name: &str) -> Result<(), String> {
        if name == "std" {
            let why = "std is the standard library's name; choose another";
            return Err(self.failed(why));
        }
        if is_package_name(name) {
            return Ok(());
        }
        let hint = match name.contains('/') {
            true => "; a package names no repository: a project that depends on it names the repository it is published in",
            false => "",
        };
        let name = quote(name.as_bytes());
        Err(self.failed(format!("{name} is not a package name: a name is lowercase letters, digits and _, not starting with a digit, such as hello_world{hint}")))
    }

    fn refuse_root(&self, dir: &Path) -> Result<(), String> {
        let settings = Settings::of_command(locale_data);
        let refused = Workspace::refuse_root(dir, &settings, APART, &shown);
        refused.map_err(|why| self.failed(why))
    }

    fn write(&self, path: &Path, text: &str) -> Result<(), String> {
        let why = |x: io::Error| self.failed(format!("open {}: {}", path.display(), words(&x)));
        fs::write(path, text).map_err(why)
    }

    /// Makes the new package in `dir` a member of the workspace that it is
    /// under, when that says nothing of it.
    fn join_workspace(&self, dir: &Path) -> Result<(), String> {
        let settings = Settings::of_command(locale_data);
        let Err(Problem::Unlisted {
            workspace, entry, ..
        }) = Workspace::of(dir, &settings)
        else {
            return Ok(());
        };
        let file = shown(&workspace);
        let added = Workspace::add_member(&workspace, &entry);
        added.map_err(|why| self.failed(format!("{file}: {why}")))?;
        let line = format!("added {entry} to the members of {file}");
        say(Standard::Output, &line);
        Ok(())
    }
}

pub fn new(args: &[String]) -> Ended {
    let command = Command {
        name: "new",
        usage: NEW,
    };
    let (name, dir) = match command.words(args)?[..] {
        [name] => (name, name),
        [name, dir] => (name, dir),
        _ => return Err(NEW.to_string()),
    };
    command.check_name(name)?;
    let at = Path::new(dir);
    if at.join(manifest::FILE).is_file() {
        let why = format!("{dir} already holds a nomi.toml, so it is a project already");
        return Err(command.failed(why));
    }
    command.refuse_root(at)?;
    make_directory(at).map_err(|why| command.failed(why))?;
    let (mut wrote, mut kept) = (Vec::new(), Vec::new());
    for (file, text) in [
        (
            manifest::FILE,
            manifest_text(name, release(), &["main".to_string()]),
        ),
        ("main.nomi", MAIN.to_string()),
        ("AGENTS.md", AGENTS.replace("{name}", name)),
    ] {
        let path = joined(at, file);
        if path.exists() {
            kept.push(file.to_string());
            continue;
        }
        command.write(&path, &text)?;
        wrote.push(path.display().to_string());
    }
    say(Standard::Output, &format!("wrote {}", listed(&wrote)));
    if !kept.is_empty() {
        let line = format!("kept {}, which was already there", listed(&kept));
        say(Standard::Output, &line);
    }
    command.join_workspace(at)?;
    let is_here = at.canonicalize().ok() == Path::new(".").canonicalize().ok();
    let next = match is_here {
        true => "next: nomi run".to_string(),
        false => format!("next: cd {dir} && nomi run"),
    };
    say(Standard::Output, &next);
    Ok(0)
}

pub fn init(args: &[String]) -> Ended {
    let command = Command {
        name: "init",
        usage: INIT,
    };
    let words = command.words(args)?;
    if words.len() > 1 {
        return Err(INIT.to_string());
    }
    let here = Path::new(".");
    let file = Path::new(manifest::FILE);
    if file.is_file() {
        let why = "this directory is already a Nomi project: it holds nomi.toml";
        return Err(command.failed(why));
    }
    command.refuse_root(here)?;
    let [name] = words[..] else {
        let why = "give the package's name, such as `nomi init hello`";
        return Err(command.failed(why));
    };
    command.check_name(name)?;
    let entries = entries(here).map_err(|why| command.failed(why))?;
    command.write(file, &manifest_text(name, release(), &entries))?;
    say(Standard::Output, "wrote nomi.toml");
    command.join_workspace(here)?;
    // A run takes the package's one entry point, and a file where there are
    // more.
    let first = entries.first().map(|x| format!("{x}.nomi"));
    if let Some(first) = first.filter(|x| Path::new(x).is_file()) {
        let next = match entries.len() {
            1 => "next: nomi run".to_string(),
            _ => format!("next: nomi run {first}"),
        };
        say(Standard::Output, &next);
    }
    Ok(0)
}

/// What the entry points of the package at `root` are: each file with a
/// `fn main`, from the root and without `.nomi`, or `main` when there is none
/// and no tool either. A directory of another package, and one that is hidden,
/// is left out.
fn entries(root: &Path) -> Result<Vec<String>, String> {
    let is_other = |dir: &Path| {
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with('.') || name == "node_modules" || dir.join(manifest::FILE).is_file()
    };
    let refused = |at: &Path, x: io::Error| format!("open {}: {}", at.display(), words(&x));
    let files = nomi_files_but(root, &is_other).map_err(|(at, x)| refused(&at, x))?;
    let (mut found, mut has_tools) = (Vec::new(), false);
    for file in files {
        let path = file.strip_prefix(root).unwrap_or(&file);
        let names: Vec<_> = path.iter().map(|x| x.to_string_lossy()).collect();
        let path = names.join("/");
        let path = path.strip_suffix(".nomi").unwrap_or(&path);
        if path.ends_with("_test") {
            continue;
        }
        if is_tool(path) {
            has_tools = true;
            continue;
        }
        if has_main(&fs::read(&file).map_err(|x| refused(&file, x))?) {
            found.push(path.to_string());
        }
    }
    if found.is_empty() && !has_tools {
        return Ok(vec!["main".to_string()]);
    }
    found.sort();
    Ok(found)
}

/// Whether `text` has a `fn main` that is read whole.
fn has_main(text: &[u8]) -> bool {
    let read = parse_resilient(&lex(text));
    let is_damaged = |pos: Pos| {
        let mut damaged = read.damaged.iter();
        damaged.any(|x| x.start <= pos && pos <= x.end)
    };
    { read.nodes.iter() }.any(|x| match &x.kind {
        NodeKind::FuncDef(of) => &*of.name == "main" && !is_damaged(x.head.pos),
        _ => false,
    })
}

/// Makes the directory `dir`, and those above it that are not there.
pub fn make_directory(dir: &Path) -> Result<(), String> {
    let mut above: Vec<&Path> = dir.ancestors().collect();
    above.retain(|x| !x.as_os_str().is_empty() && !x.is_dir());
    for path in above.into_iter().rev() {
        let why = match std::fs::create_dir(path) {
            Ok(()) => continue,
            Err(_) if path.is_dir() => continue,
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => "not a directory".to_string(),
            Err(why) => words(&why),
        };
        return Err(format!("mkdir {}: {why}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_needs_the_release_that_makes_it() {
        let text = |release| manifest_text("kit", release, &["main".to_string()]);
        let source = "[package]\nname = \"kit\"\nentry_points = [\"main\"]\n";
        let released = "[package]\nname = \"kit\"\nnomi = \"v0.0.2\"\nentry_points = [\"main\"]\n";
        assert_eq!(text(None), source);
        assert_eq!(text(Some("v0.0.2")), released);
    }
}
