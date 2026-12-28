//! The compiler that a running program reaches through `std::compiler`
//! (internal/stdcompiler, and `runNested` in vmhost/compiler.go).
//!
//! It reads the source beside the files of the project that the program came
//! from, and checks and lowers it as a command does. `check` answers what is
//! wrong with the source alone, and `check_project` what is wrong with every
//! file it is given or finds. A program it runs has no arguments and no input,
//! reads and writes the disk from the process's working directory, and has no
//! limit but that of the test that asked. Its standard error is the process's.
//!
//! What the Rust compiler lacks is [`Halt::Unsupported`], so the test that
//! asked is blocked, and never passes or fails for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_check::diagnostic::{Diagnostic as Found, Problem};
use nomi_check::program::Program;
use nomi_host::{Compiler, Diagnostic, Project, Runs, Texts};
use nomi_project::{Manifest, Settings};
use nomi_rt::Halt;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_all;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

use crate::command::{in_go, shown, on_its_own_stack};
use crate::load::{held, Held, Loaded, Unread};
use crate::{lower, Refused};

/// Gives the programs that this process runs the compiler.
pub fn register() {
    nomi_host::compile_with(&Toolchain);
}

struct Toolchain;

/// What the module of a source that is no file is called. No import can name
/// it.
const UNNAMED: &str = "<source>";

/// What the module of a program that runs is called.
const MAIN: &str = "main";

impl Compiler for Toolchain {
    fn check(&self, root: &str, source: &str) -> Result<Vec<Diagnostic>, Halt> {
        let errors = syntax_errors(source);
        if !errors.is_empty() {
            return Ok(errors.iter().map(of_syntax).collect());
        }
        working("compiler.check", || {
            let files = BTreeMap::from([(UNNAMED.to_string(), source.to_string())]);
            let of = Held {
                root: Path::new(root),
                entry: UNNAMED,
                files: &files,
                manifest: None,
            };
            diagnostics("compiler.check", of, false)
        })
    }

    fn check_project(&self, root: &str, project: &Project) -> Result<Vec<Diagnostic>, Halt> {
        let alone = |message: String| {
            Ok(vec![Diagnostic {
                message,
                ..Diagnostic::default()
            }])
        };
        let label = Path::new("<compiler.Project manifest>");
        let settings = Settings::of_command(crate::std::locale_data);
        let manifest = project.manifest.as_ref();
        let manifest = manifest.map(|text| Manifest::parse(label, text, &settings));
        let manifest = match manifest.transpose() {
            Ok(manifest) => manifest,
            Err(why) => return alone(why.to_string()),
        };
        let files = project.files.iter();
        let files: Texts = files.map(|(x, text)| (module(x), text.clone())).collect();
        let entry = module(&project.entry_point);
        let Some(source) = files.get(&entry) else {
            let entry = quote(entry.as_bytes());
            return alone(format!(
                "compiler.check_project entry {entry} is not present in files"
            ));
        };
        let others = files.iter().filter(|x| *x.0 != entry).map(|x| x.1);
        let errors = std::iter::once(source).chain(others);
        let errors: Vec<ParseError> = errors.flat_map(|x| syntax_errors(x)).collect();
        if !errors.is_empty() {
            return Ok(errors.iter().map(of_syntax).collect());
        }
        working("compiler.check_project", || {
            let of = Held {
                root: Path::new(root),
                entry: &entry,
                files: &files,
                manifest,
            };
            diagnostics("compiler.check_project", of, true)
        })
    }

    fn format(&self, source: &str) -> Result<String, String> {
        let done = nomi_format::format(source.as_bytes());
        let done = done.map_err(|why| why.at(Pos::default()).to_string())?;
        String::from_utf8(done).map_err(|why| why.to_string())
    }

    fn run(&self, root: &str, source: Runs, env: &Texts) -> Result<Result<String, String>, Halt> {
        let source = match source {
            Runs::Source(source) => source.to_string(),
            Runs::File(entry) => match file(root, entry) {
                Ok(source) => source,
                Err(why) => return Ok(Err(why)),
            },
        };
        let errors = syntax_errors(&source);
        if !errors.is_empty() {
            return Ok(Err(joined(errors.iter().map(ParseError::to_string))));
        }
        let made = working("compiler.run", || image(root, source))?;
        let program = match made {
            Made::Program(program) => Arc::new(program),
            Made::Nothing => return Ok(Ok(String::new())),
            Made::Errors(why) => return Ok(Err(why)),
        };
        let env = env.iter().map(|(name, text)| (name.clone(), text.clone()));
        let ran = nomi_vm::run_for_another(&program, env.collect()).map_err(|stopped| {
            let why = stopped.end().1.unwrap_or_default();
            let why = why.strip_prefix("unsupported: ").unwrap_or(&why);
            Halt::unsupported(format!(
                "compiler.run: the VM cannot run the nested program: {why}"
            ))
        })?;
        Ok(ran.map(|out| String::from_utf8_lossy(&out).into_owned()))
    }
}

/// Does `work` with the stack that a command has. A compiler that breaks down
/// is one that cannot do it.
fn working<T: Send>(what: &str, work: impl FnOnce() -> Result<T, Halt> + Send) -> Result<T, Halt> {
    let done = on_its_own_stack(work);
    done.unwrap_or_else(|why| Err(Halt::unsupported(format!("{what}: {why}"))))
}

/// The module that a key of a project's files names (`NormalizeModuleName` in
/// internal/virtualproject).
fn module(name: &str) -> String {
    let name = name.strip_prefix("./").unwrap_or(name);
    name.strip_suffix(".nomi").unwrap_or(name).to_string()
}

fn syntax_errors(source: &str) -> Vec<ParseError> {
    parse_all(&lex(source.as_bytes())).err().unwrap_or_default()
}

fn joined(lines: impl Iterator<Item = String>) -> String {
    lines.collect::<Vec<_>>().join("\n")
}

fn of_syntax(error: &ParseError) -> Diagnostic {
    diagnostic(error.pos, error.message.clone(), &error.hints)
}

fn diagnostic(pos: Pos, message: String, hints: &[String]) -> Diagnostic {
    let hints = hints.iter().map(|x| format!("\nhelp: {x}"));
    Diagnostic {
        line: pos.line,
        col: pos.col,
        message: message + &hints.collect::<String>(),
    }
}

/// The program `of`, or what is wrong with the project it is in.
fn read(what: &str, of: Held) -> Result<Result<Loaded, String>, Halt> {
    let std = crate::std::shared();
    let std = std.map_err(|why| Halt::malformed(why.clone().at(Pos::default()).to_string()))?;
    match held(std, of) {
        Ok(loaded) => Ok(Ok(loaded)),
        Err(Unread::Disk(why)) => Ok(Err(why)),
        // Go reads what it can of such a file.
        Err(Unread::Refused(path, _)) => {
            let path = shown(&path);
            let why = format!("{what}: an import of {path}, which has a syntax error");
            Err(Halt::unsupported(why))
        }
    }
}

/// What is wrong with the file that `of` starts in, or with every file of the
/// program.
fn diagnostics(what: &str, of: Held, all: bool) -> Result<Vec<Diagnostic>, Halt> {
    let loaded = match read(what, of)? {
        Ok(loaded) => loaded,
        Err(why) => return Ok(vec![diagnostic(Pos { line: 1, col: 1 }, why, &[])]),
    };
    let sources = &loaded.sources;
    // Std's bodies are not checked: they are this binary's own.
    let is_own = |file| loaded.paths.contains_key(&file);
    let program = nomi_check::check_bodies_of(sources, is_own);
    let found = program.diagnostics.iter();
    let found = found.filter(|x| all || Some(x.file) == sources.entry);
    let shown = |x: &Found| diagnostic(x.pos, x.problem.message(&program), &x.hints(&program));
    Ok(found.map(shown).collect())
}

/// What the compiler made of a source that is to run.
enum Made {
    Program(nomi_vm::Program),
    /// It has no `main`.
    Nothing,
    /// What is wrong with it.
    Errors(String),
}

fn image(root: &str, source: String) -> Result<Made, Halt> {
    let files = BTreeMap::from([(MAIN.to_string(), source)]);
    let of = Held {
        root: Path::new(root),
        entry: MAIN,
        files: &files,
        manifest: None,
    };
    let errors = |lines: String| Ok(Made::Errors(format!("analysis errors:\n  {lines}")));
    let loaded = match read("compiler.run", of)? {
        Ok(loaded) => loaded,
        Err(why) => return errors(format!("line 1, col 1: {why}")),
    };
    let program = nomi_check::check(&loaded.sources);
    let refused = |why: &str| {
        Halt::unsupported(format!(
            "compiler.run: the VM's front end refused a source the shared front end accepted: {why}"
        ))
    };
    if !program.diagnostics.is_empty() {
        let own = program.diagnostics.iter();
        let own = own.filter(|x| Some(x.file) == loaded.sources.entry);
        let own: Vec<&Found> = own.collect();
        let lines = joined(own.iter().map(|x| in_line(x, &program)));
        return match own.first() {
            None => {
                let of_others = program.diagnostics.iter();
                Err(refused(&joined(of_others.map(|x| in_line(x, &program)))))
            }
            Some(x) if matches!(x.problem, Problem::Underivable(_)) => Ok(Made::Errors(lines)),
            Some(_) => errors(lines),
        };
    }
    if loaded.require_main("run").is_err() {
        return Ok(Made::Nothing);
    }
    let names = loaded.paths.iter().map(|(&file, at)| (file, shown(at)));
    let root = loaded.root.display().to_string();
    let made = lower(&loaded.sources, program, &names.collect(), &root);
    let mut made = made.map_err(|why| match why {
        Refused::Checker(errors) => refused(&errors.lines),
        Refused::Builder(gap) => Halt::unsupported(format!(
            "compiler.run: the VM cannot run the nested program: {}",
            gap.0
        )),
    })?;
    made.carry(crate::std::locales_of(loaded.manifest.as_deref()));
    let bytes = made.bytes().map_err(|why| refused(&why))?;
    nomi_vm::Program::load(&bytes).map(Made::Program)
}

fn in_line(x: &Found, program: &Program) -> String {
    let (Pos { line, col }, what) = (x.pos, x.problem.message(program));
    format!("line {line}, col {col}: {what}")
}

/// The text of the file that `compiler.run_file` names (`EntryFileSource` in
/// internal/stdcompiler/run.go).
fn file(root: &str, entry: &str) -> Result<String, String> {
    let refused = |why: &str| Err(format!("compiler.run_file {why}"));
    if entry.is_empty() {
        return refused("entry point must not be empty");
    }
    if entry.ends_with(".nomi") {
        return refused("entry point must omit .nomi");
    }
    let mut names = Vec::new();
    for name in entry.split('/') {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|x| *x != "..") => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    if names.is_empty() || names[0] == ".." || Path::new(entry).is_absolute() {
        return refused("entry point must stay under the current project root");
    }
    if root.is_empty() {
        return refused("requires a project root");
    }
    let path = PathBuf::from(root).join(format!("{}.nomi", names.join("/")));
    let read = std::fs::read(&path);
    let read = read.map_err(|why| format!("open {}: {}", path.display(), in_go(&why)))?;
    Ok(String::from_utf8_lossy(&read).into_owned())
}
