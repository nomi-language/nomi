//! The files that a command's path names (cmd/nomi/main.go,
//! internal/frontend/programfiles.go).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use nomi_check::render::Report;
use nomi_host::words;
pub use nomi_project::files::{starts_with, whole};
use nomi_project::{files, Manifest, Settings, Workspace};
use nomi_syntax::ast::Node;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::token::Pos;

use super::program::Unmade;
use crate::cases;
pub use crate::load::{module_at, shown};
use crate::std::locale_data;

/// The directories that no test, and no program to check, is looked for in.
const NO_TESTS: &[&str] = &[".git", "node_modules", "dist", ".astro"];

/// Why the system did not do `what` to `path`, in Go's words.
pub fn refusal(what: &str, path: &Path, why: &io::Error) -> String {
    let (path, said) = (path.display(), words(why));
    match why.kind() {
        ErrorKind::NotFound => format!("{path}: {said}"),
        _ => format!("{what} {path}: {said}"),
    }
}

/// A syntax error in the file called `name`, on lines that say where it is.
pub fn error_lines(name: &str, why: &ParseError) -> String {
    Report::of_syntax(name, "", why).short(&|x| x.to_string())
}

/// The members of the workspace whose root is `dir`, when it is one's, each as
/// the path that leads to it by `dir`.
pub fn members(dir: &Path) -> Result<Option<Vec<PathBuf>>, String> {
    Ok(workspace(dir)?.map(|x| x.members_by(dir)))
}

fn workspace(dir: &Path) -> Result<Option<Workspace>, String> {
    let settings = Settings::of_command(locale_data);
    Workspace::at(dir, &settings).map_err(|x| x.to_string())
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
    if module_at(&entry).is_some() {
        return Err(of_cmd(format!(
            "{file} is a stdlib module, not a program; to run its tests, use `nomi test {file}`"
        )));
    }
    Ok(entry)
}

/// Whether the first word of a command line is a program to run: a name that
/// ends in `.nomi`, whether or not there is such a file, or a script.
pub fn is_program(word: &str) -> bool {
    is_nomi(Path::new(word))
}

/// Whether `path` is the name of a Nomi file or a script.
fn is_nomi(path: &Path) -> bool {
    is_named_nomi(path) || files::is_script(path)
}

/// Whether `path` is the name of a Nomi file, which `.nomi` alone is too.
pub fn is_named_nomi(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().ends_with(b".nomi")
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
    if let Some(members) = members(dir)? {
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
    in_order(&mut out);
    Ok(out)
}

/// Puts `files` in Go's order, which is that of the whole paths' texts:
/// `a-b/x.nomi` comes before `a/x.nomi`. A `PathBuf` compares name by name.
pub fn in_order(files: &mut [PathBuf]) {
    files.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
}

/// The files that the program in `entry` is made from: that file, those it
/// loads that are not of std, and the `nomi.toml` of its project, which need not
/// be there.
pub fn of_a_program(entry: &Path) -> Vec<PathBuf> {
    let root = files::root_of(entry, None);
    let own = [entry.to_path_buf(), root.join(nomi_project::manifest::FILE)];
    own.into_iter().chain(crate::load::beside(entry)).collect()
}

/// `path` when it is a file, and otherwise each `.nomi` file below it that is
/// not in a directory where no test is looked for.
pub fn below(path: &Path) -> Vec<PathBuf> {
    let found = match path.is_dir() {
        true => nomi_files(path, NO_TESTS).unwrap_or_default(),
        false => vec![path.to_path_buf()],
    };
    found.iter().map(|x| whole(x)).collect()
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
    /// are there in their order. Text is in the order of [`in_order`].
    pub through: BTreeMap<OsString, Vec<PathBuf>>,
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
    let mut through = BTreeMap::<OsString, Vec<PathBuf>>::new();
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
        return Ok(programs_of(all.iter().map(|x| whole(x)).collect()));
    }
    // A package's tests are checked as they are loaded for a run of them.
    let entries = entries.iter().map(|x| files::entry_file(path, x));
    let mut programs: Vec<PathBuf> = entries.collect();
    for test in tests(path)? {
        if !programs.contains(&test) {
            programs.push(test);
        }
    }
    in_order(&mut programs);
    Ok(Checks {
        programs,
        ..Checks::default()
    })
}

/// The programs among `all`. A file that another one loads is checked through
/// that, as a run has it: what it reads of an application is there only under
/// the entry that boots one. Where files load each other and no other does,
/// the first is a program.
pub fn programs_of(mut all: Vec<PathBuf>) -> Checks {
    in_order(&mut all);
    let among: HashSet<&PathBuf> = all.iter().collect();
    let mut loads = HashMap::new();
    let mut loaded = HashSet::new();
    for file in all.iter().filter(|x| module_at(x).is_none()) {
        let mut beside = crate::load::beside(file);
        beside.retain(|x| among.contains(x) && x != file);
        loaded.extend(beside.iter().cloned());
        loads.insert(file.clone(), beside);
    }
    let of = |file: &PathBuf| loads.get(file).into_iter().flatten();
    let (mut programs, mut reached) = (Vec::new(), HashSet::new());
    let alone = all.iter().filter(|x| !loaded.contains(*x));
    for file in alone.chain(&all) {
        if !reached.contains(file) {
            programs.push(file.clone());
            reached.insert(file);
            reached.extend(of(file));
        }
    }
    in_order(&mut programs);
    let roots: HashSet<&PathBuf> = programs.iter().collect();
    let mut through = BTreeMap::<OsString, Vec<PathBuf>>::new();
    for program in &programs {
        for helper in of(program).filter(|x| !roots.contains(x)) {
            let by = through.entry(helper.into()).or_default();
            by.push(program.clone());
        }
    }
    Checks {
        programs,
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
    let Some(workspace) = workspace(dir)? else {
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
