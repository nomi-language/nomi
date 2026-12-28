//! The files that a command's path names (cmd/nomi/main.go,
//! internal/frontend/programfiles.go).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use nomi_check::render::Report;
pub use nomi_project::files::{starts_with, whole};
use nomi_project::{files, Manifest, Settings, Workspace};
use nomi_syntax::ast::Node;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::token::Pos;

use super::program::Unmade;
use crate::cases;
use crate::std::locale_data;

/// The directories that no test, and no program to check, is looked for in.
const NO_TESTS: &[&str] = &[".git", "node_modules", "dist", ".astro"];

/// `path` as a message spells it: from the working directory when it is below
/// that, and else as it is.
pub fn shown(path: &Path) -> String {
    let here = std::env::current_dir().unwrap_or_default();
    let path = match path.strip_prefix(here) {
        Ok(below) if below.as_os_str().is_empty() => Path::new("."),
        Ok(below) => below,
        Err(_) => path,
    };
    path.display().to_string()
}

/// Why the system did not do `what` to `path`, in Go's words.
pub fn refusal(what: &str, path: &Path, why: &io::Error) -> String {
    let (path, said) = (path.display(), in_go(why));
    match why.kind() {
        ErrorKind::NotFound => format!("{path}: {said}"),
        _ => format!("{what} {path}: {said}"),
    }
}

/// What Go calls an error of the system.
pub fn in_go(why: &io::Error) -> String {
    match why.kind() {
        ErrorKind::NotFound => "no such file or directory".into(),
        ErrorKind::PermissionDenied => "permission denied".into(),
        ErrorKind::IsADirectory => "is a directory".into(),
        _ => why.to_string(),
    }
}

/// A syntax error in the file called `name`, on lines that say where it is.
pub fn error_lines(name: &str, why: &ParseError) -> String {
    Report::of_syntax(name, "", why).short(&|x| x.to_string())
}

/// Whether `dir` is the root of a workspace.
pub fn is_workspace(dir: &Path) -> bool {
    dir.join(nomi_project::workspace::FILE).is_file()
}

/// `a, b and c`.
fn listed(names: &[String]) -> String {
    match names {
        [] => "nothing".to_string(),
        [one] => one.clone(),
        [more @ .., last] => format!("{} and {last}", more.join(", ")),
    }
}

/// The path of the program that a command works on when none is named: the
/// package that the working directory is in, or else that directory.
pub fn here() -> String {
    let here = std::env::current_dir().unwrap_or_default();
    let up = here
        .ancestors()
        .position(|x| x.join(nomi_project::manifest::FILE).is_file());
    match up {
        None | Some(0) => ".".to_string(),
        Some(up) => vec![".."; up].join("/"),
    }
}

/// The file of the program that `nomi <cmd> <path>` starts: the file itself,
/// or the one entry point of the package in the directory.
pub fn program(cmd: &str, usage: &str, path: &str) -> Result<PathBuf, String> {
    let of_cmd = |why: String| format!("nomi {cmd}: {why}");
    let named = Path::new(path);
    let entry = match named.is_dir() {
        true => entry_point(cmd, usage, named).map_err(of_cmd)?,
        false => named.to_path_buf(),
    };
    let shown_entry = shown(&entry);
    if let Err(why) = entry.metadata() {
        return Err(of_cmd(refusal("stat", Path::new(&shown_entry), &why)));
    }
    if entry.is_dir() {
        return Err(of_cmd(format!(
            "{shown_entry} is a directory; name the program's .nomi file"
        )));
    }
    if !is_nomi(&entry) {
        return Err(of_cmd(no_nomi(&shown_entry)));
    }
    let entry = whole(&entry);
    let file = shown(&entry);
    if file.ends_with("_test.nomi") {
        return Err(of_cmd(format!(
            "{file} is a test file; use `nomi test {file}`"
        )));
    }
    if std_module(&entry).is_some() {
        return Err(of_cmd(format!(
            "{file} is a stdlib module, not a program; to run its tests, use `nomi test {file}`"
        )));
    }
    Ok(entry)
}

/// Whether the first word of a command line is a program to run: a name that
/// ends in `.nomi`, whether or not there is such a file, or a script.
pub fn is_program(word: &str) -> bool {
    word.ends_with(".nomi") || files::is_script(Path::new(word))
}

fn is_nomi(path: &Path) -> bool {
    path.extension().is_some_and(|x| x == "nomi") || files::is_script(path)
}

fn no_nomi(path: &str) -> String {
    format!("{path} is not a .nomi file and does not start with a #! line")
}

fn entry_point(cmd: &str, usage: &str, dir: &Path) -> Result<PathBuf, String> {
    let settings = Settings::of_command(locale_data);
    let said = |x: nomi_project::Problem| x.to_string();
    let shown_dir = dir.display();
    // A message names what is in `.` without it.
    let dir = dir.strip_prefix(".").unwrap_or(dir);
    if let Some(workspace) = Workspace::at(dir, &settings).map_err(said)? {
        let members = workspace.members_by(dir);
        let members: Vec<String> = members.iter().map(|x| shown(x)).collect();
        let members = listed(&members);
        return Err(format!("{shown_dir} is a workspace's root, which is not a package; name a member's directory or program: {members}"));
    }
    let Some(manifest) = Manifest::load(dir, &settings).map_err(said)? else {
        return Err(format!("{shown_dir} is not a package (it has no nomi.toml), so it has no entry point to {cmd}\n{usage}"));
    };
    let entries = manifest.entry_points.iter();
    let entries: Vec<PathBuf> = entries.map(|x| files::entry_file(dir, x)).collect();
    match &entries[..] {
        [one] => Ok(one.clone()),
        [] => Err(format!("{shown_dir} lists no entry point in its nomi.toml; add the file with the program's fn main to entry_points")),
        all => {
            let names: Vec<String> = all.iter().map(|x| shown(x)).collect();
            let (count, all, first) = (names.len(), listed(&names), &names[0]);
            Err(format!("{shown_dir}'s nomi.toml lists {count} entry points, {all}; name the one to {cmd}, such as `nomi {cmd} {first}`"))
        }
    }
}

/// The module of std that the file at `path` is, when it is in the sources
/// that this binary was built from or in the directory `NOMI_STD_PATH` names.
/// Its text is the one in the binary.
pub fn std_module(path: &Path) -> Option<String> {
    let path = path.canonicalize().ok()?;
    let named = std::env::var_os("NOMI_STD_PATH").map(PathBuf::from);
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let std = named.filter(|x| x.is_dir()).unwrap_or(own);
    let below = path.strip_prefix(std.canonicalize().ok()?).ok()?;
    let below = below.to_str()?.strip_suffix(".nomi")?;
    Some(format!("std/{below}"))
}

/// The files that `nomi test <path>` runs: the file itself, or each test file
/// below the directory and each other file that has a test.
pub fn tests(path: &Path) -> Result<Vec<PathBuf>, Unmade> {
    let kind = path.metadata().map_err(|e| refusal("stat", path, &e))?;
    if !kind.is_dir() {
        return match is_nomi(path) {
            true => Ok(vec![whole(path)]),
            false => Err(no_nomi(&path.display().to_string()).into()),
        };
    }
    if let Some(found) = in_workspace(path, &mut tests)? {
        return Ok(found);
    }
    let mut out = Vec::new();
    for file in nomi_files(path, NO_TESTS)? {
        let is_test = file.to_string_lossy().ends_with("_test.nomi");
        if is_test || declares_tests(&file)? {
            out.push(whole(&file));
        }
    }
    out.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
    Ok(out)
}

fn declares_tests(file: &Path) -> Result<bool, Unmade> {
    let text = std::fs::read(file).map_err(|e| refusal("open", file, &e))?;
    let tree = parse(&text).map_err(|why| {
        let (file, text) = (shown(&whole(file)), String::from_utf8_lossy(&text));
        Unmade::Errors(vec![Report::of_syntax(&file, &text, &why)])
    })?;
    Ok(cases::declares(&tree))
}

/// The syntax of `text`, or its first error.
pub fn parse(text: &[u8]) -> Result<Vec<Node>, ParseError> {
    let parsed = parse_file(&lex(text)).map_err(|why| why.at(Pos::default()))?;
    Ok(parsed.nodes)
}

/// What `nomi check <path>` checks.
#[derive(Default)]
pub struct Checks {
    /// Each file that is checked as a program, in the order they are.
    pub programs: Vec<PathBuf>,
    /// Each file that is checked only through programs that load it, which
    /// are there in their order.
    pub through: BTreeMap<PathBuf, Vec<PathBuf>>,
    /// The path names a file.
    pub is_file: bool,
}

pub fn checks(path: &Path) -> Result<Checks, Unmade> {
    let kind = path.metadata().map_err(|e| refusal("stat", path, &e))?;
    if !kind.is_dir() {
        return match is_nomi(path) {
            true => Ok(Checks {
                programs: vec![whole(path)],
                is_file: true,
                ..Checks::default()
            }),
            false => Err(no_nomi(&path.display().to_string()).into()),
        };
    }
    let mut through = BTreeMap::<PathBuf, Vec<PathBuf>>::new();
    let of_members = in_workspace(path, &mut |member| -> Result<_, Unmade> {
        let of_one = checks(member)?;
        for (helper, by) in of_one.through {
            through.entry(helper).or_default().extend(by);
        }
        Ok(of_one.programs)
    })?;
    if let Some(programs) = of_members {
        return Ok(Checks {
            programs,
            through,
            is_file: false,
        });
    }
    let settings = Settings::of_command(locale_data);
    let manifest = Manifest::load(path, &settings).map_err(|x| x.to_string())?;
    let entries = manifest.map(|x| x.entries(path)).unwrap_or_default();
    if entries.is_empty() {
        let all = nomi_files(path, NO_TESTS)?;
        let all: BTreeSet<PathBuf> = all.iter().map(|x| whole(x)).collect();
        return Ok(programs_of(all));
    }
    // A package's tests are checked as they are loaded for a run of them.
    let entries = entries.iter().map(|x| files::entry_file(path, x));
    let mut programs: Vec<PathBuf> = entries.collect();
    for test in tests(path)? {
        if !programs.contains(&test) {
            programs.push(test);
        }
    }
    programs.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
    Ok(Checks {
        programs,
        ..Checks::default()
    })
}

/// The programs among `all`. A file that another one loads is checked through
/// that, as a run has it: what it reads of an application is there only under
/// the entry that boots one. Where files load each other and no other does,
/// the first is a program.
fn programs_of(all: BTreeSet<PathBuf>) -> Checks {
    let mut loads = HashMap::new();
    let mut loaded = HashSet::new();
    for file in all.iter().filter(|x| std_module(x).is_none()) {
        let mut beside = crate::load::beside(file);
        beside.retain(|x| all.contains(x) && x != file);
        loaded.extend(beside.iter().cloned());
        loads.insert(file.clone(), beside);
    }
    let of = |file: &PathBuf| loads.get(file).into_iter().flatten();
    let (mut programs, mut reached) = (BTreeSet::new(), HashSet::new());
    let alone = all.iter().filter(|x| !loaded.contains(*x));
    for file in alone.chain(&all) {
        if !reached.contains(file) {
            programs.insert(file.clone());
            reached.insert(file);
            reached.extend(of(file));
        }
    }
    let mut through = BTreeMap::<PathBuf, Vec<PathBuf>>::new();
    for program in &programs {
        for helper in of(program).filter(|x| !programs.contains(*x)) {
            let by = through.entry(helper.clone()).or_default();
            by.push(program.clone());
        }
    }
    Checks {
        programs: programs.into_iter().collect(),
        through,
        is_file: false,
    }
}

/// The files that `nomi fmt <path>` formats.
pub fn formatted(path: &Path) -> Result<Vec<PathBuf>, String> {
    let kind = path.metadata().map_err(|e| refusal("stat", path, &e))?;
    if !kind.is_dir() {
        return Ok(vec![path.to_path_buf()]);
    }
    match in_workspace(path, &mut formatted)? {
        Some(found) => Ok(found),
        None => nomi_files(path, &[]),
    }
}

fn nomi_files(dir: &Path, skipped: &[&str]) -> Result<Vec<PathBuf>, String> {
    files::nomi_files(dir, skipped).map_err(|e| refusal("open", dir, &e))
}

/// What a command's files in a directory are.
type Find<'a, E> = &'a mut dyn FnMut(&Path) -> Result<Vec<PathBuf>, E>;

/// The files that `find` answers for each member of the workspace whose root
/// is `dir`, each once and none of a package that is on its own.
fn in_workspace<E: From<String>>(dir: &Path, find: Find<E>) -> Result<Option<Vec<PathBuf>>, E> {
    let settings = Settings::of_command(locale_data);
    let workspace = Workspace::at(dir, &settings).map_err(|x| x.to_string())?;
    let Some(workspace) = workspace else {
        return Ok(None);
    };
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for member in workspace.members_by(dir) {
        for file in find(&member)? {
            let whole = whole(&file);
            let excluded = whole.parent().is_some_and(|x| workspace.excludes(x));
            if !excluded && seen.insert(whole) {
                out.push(file);
            }
        }
    }
    Ok(Some(out))
}
