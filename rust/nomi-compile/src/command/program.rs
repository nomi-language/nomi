//! The image of the program that starts in a file, or why it has none.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use nomi_build::input::Gap;
use nomi_check::arena::FileId;
use nomi_check::diagnostic::Diagnostic;
use nomi_check::program::Program;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_effects::Reach;
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

use super::files::shown;
use super::{say, Standard};
use crate::cases::{listed, Place};
use crate::effects::{names, Held};
use crate::entries::misplaced;
use crate::hosts::unmet;
use crate::load::{self, Loaded, Unread};
use crate::{check, lines, lower, reports, text, Compiled, Refused, Setting};

/// What the refusal of a program with exported functions and no `main` says.
const EXPORTS: &str = "; its exported functions are called by a host, so build it for a page with `nomi build --web`, or as a WASI reactor with `nomi build --target wasip1/wasm`";

/// Why a program has no image.
pub enum Unmade {
    /// What is wrong with its text.
    Errors(Vec<Report>),
    /// Anything else that is wrong with it.
    Other(String),
    /// What the Rust compiler does not do.
    Gap(String),
}

impl Unmade {
    /// It on lines of their own, which a tool reads.
    pub fn lines(&self) -> String {
        match self {
            Unmade::Errors(all) => lines(all),
            Unmade::Other(text) | Unmade::Gap(text) => text.clone(),
        }
    }

    /// It as a command prints it.
    pub fn text(&self) -> String {
        match self {
            Unmade::Errors(all) => text(all),
            _ => self.lines(),
        }
    }

    /// The status of a command that needs the image.
    pub fn status(&self) -> u8 {
        match self {
            Unmade::Gap(_) => 3,
            _ => 1,
        }
    }
}

/// Writes warnings to standard error, when there are any.
pub fn warn(all: &[Report]) {
    if !all.is_empty() {
        say(Standard::Error, &text(all));
    }
}

impl From<String> for Unmade {
    fn from(why: String) -> Unmade {
        Unmade::Other(why)
    }
}

impl From<Refused> for Unmade {
    fn from(why: Refused) -> Unmade {
        match why {
            Refused::Checker(errors) => Unmade::Errors(errors),
            Refused::Builder(Gap(why)) => Unmade::Gap(format!("unsupported: {why}")),
        }
    }
}

fn std_sources() -> Result<&'static Sources, Unmade> {
    let of_std = |why: &Failure| why.clone().at(Pos::default()).to_string();
    crate::std::shared().map_err(|why| Unmade::Other(of_std(why)))
}

/// Reads the program that starts in the file at `entry`.
pub fn read(entry: &Path) -> Result<Loaded, Unmade> {
    load::program(std_sources()?, entry).map_err(|why| match why {
        Unread::Refused(_, all) => Unmade::Errors(all),
        Unread::Project(_, of) => Unmade::Errors(vec![*of]),
        Unread::Disk(why) => Unmade::Other(why),
    })
}

/// The module of std that is `module`, whose tests are run.
pub fn read_std(module: &str) -> Result<Loaded, Unmade> {
    Ok(load::std_module(std_sources()?, module))
}

/// What the image calls each file, from the path it was read from.
pub type Named<'a> = &'a dyn Fn(&Path) -> String;

/// A program that has no error.
pub struct Checked {
    pub loaded: Loaded,
    pub program: Program,
    /// The path of each file, which what is said of one names.
    paths: BTreeMap<FileId, String>,
}

static CHECKED: AtomicUsize = AtomicUsize::new(0);

/// How many programs this process has checked.
pub fn programs_checked() -> usize {
    CHECKED.load(Ordering::Relaxed)
}

pub fn checked(loaded: Loaded) -> Result<Checked, Unmade> {
    CHECKED.fetch_add(1, Ordering::Relaxed);
    let paths = names(&loaded, &|x| x.display().to_string());
    let entry = loaded.sources.entry.and_then(|x| paths.get(&x));
    let misplaced = entry.map(|x| misplaced(&loaded, x)).unwrap_or_default();
    match check(&loaded.sources, &paths) {
        Err(Refused::Checker(all)) => Err(Unmade::Errors([misplaced, all].concat())),
        Err(why) => Err(why.into()),
        Ok(_) if !misplaced.is_empty() => Err(Unmade::Errors(misplaced)),
        Ok(program) => match unmet(&loaded) {
            Some(why) => Err(Unmade::Other(why)),
            None => Ok(Checked {
                loaded,
                program,
                paths,
            }),
        },
    }
}

/// What a command makes an image for, which says what of the program the lists
/// in the project's `nomi.toml` are to allow.
pub enum For<'a> {
    Check,
    Run,
    /// The tests that it takes, by their names.
    Tests(&'a dyn Fn(&str) -> bool),
    Build,
    /// What `nomi effects` tells of. The lists stop nothing, and what the
    /// program reaches is added to this.
    Effects(&'a mut Reach),
}

impl Checked {
    /// The warnings that `which` keeps.
    pub fn warnings(&self, which: impl Fn(&Diagnostic) -> bool) -> Vec<Report> {
        let all = self.program.warnings.iter().filter(|x| which(x));
        reports(&self.loaded.sources, &self.program, all, &self.paths)
    }

    /// The errors of a build in what a run only warns of.
    pub fn refused_by_a_build(&self) -> Vec<Report> {
        let all = self.program.warnings.iter();
        let all: Vec<Diagnostic> = all.filter_map(Diagnostic::of_a_build).collect();
        reports(&self.loaded.sources, &self.program, &all, &self.paths)
    }

    /// Its image, which calls each file as `name` says, and what the image is
    /// made without. There is none of a program that its lists do not allow.
    pub fn image(self, name: Named, what: For) -> Result<(Compiled, Vec<Missing>), Unmade> {
        let Checked {
            loaded,
            program,
            paths,
        } = self;
        let names = names(&loaded, name);
        let manifest = loaded.manifest.as_deref();
        let root = loaded.root.display().to_string();
        let setting = Setting {
            names: &names,
            paths: &paths,
            root: &root,
            manifest,
        };
        // A program that no list holds is not walked.
        let has_lists = manifest.is_some_and(|x| x.effects.is_some());
        let held = match has_lists || matches!(what, For::Effects(_)) {
            true => Some(Held::new(&loaded, &names)?),
            false => None,
        };
        let whole = match (&held, &what) {
            (Some(held), For::Check | For::Effects(_)) => held.lower(program, setting)?,
            _ => lower(&loaded.sources, program, setting)?.into(),
        };
        let image = &whole.made.image;
        let refused = match (&held, what) {
            (None, _) => Vec::new(),
            (Some(held), For::Check) => held.refused_by_check(&whole),
            (Some(held), For::Run) => held.refused_by_run(image),
            (Some(held), For::Tests(is_taken)) => held.refused_by_tests(image, is_taken),
            (Some(held), For::Build) => held.refused_by_build(image),
            (Some(held), For::Effects(reach)) => {
                held.add_to(reach, &whole);
                Vec::new()
            }
        };
        if !refused.is_empty() {
            return Err(Unmade::Errors(refused));
        }
        let mut made = whole.made;
        made.carry(crate::std::locales_of(manifest));
        let missing = missing(&loaded.sources, &paths, &made);
        Ok((made, missing))
    }
}

/// A function that an image is made without.
#[derive(PartialEq)]
pub struct Missing {
    /// What it is, `test "adds"`.
    pub what: String,
    pub error: Report,
}

/// What the builder calls the body of the test `name`.
pub fn test_called(name: &str) -> String {
    format!("test {}", quote(name.as_bytes()))
}

fn missing(sources: &Sources, paths: &BTreeMap<FileId, String>, made: &Compiled) -> Vec<Missing> {
    missing_of(sources, paths, &made.gaps)
}

/// What a command says of `gaps`, by the names in `paths`.
pub(crate) fn missing_of(
    sources: &Sources,
    paths: &BTreeMap<FileId, String>,
    gaps: &[nomi_build::program::Missing],
) -> Vec<Missing> {
    if gaps.is_empty() {
        return Vec::new();
    }
    let tests = sources.entry.map(|x| listed(&sources[x].tree));
    let tests = tests.unwrap_or_default();
    let mut out: Vec<Missing> = Vec::new();
    for x in gaps {
        let Some(file) = sources.find(&x.module) else {
            continue;
        };
        let path = match paths.get(&file) {
            Some(path) => path.clone(),
            None => format!("{}.nomi", x.module),
        };
        let (what, text) = (&x.what, &sources[file].text);
        let is_it = |test: &&(String, Place)| *what == test_called(&test.0);
        let pos = match x.pos.line {
            0 => tests.iter().find(is_it).map_or(Pos::default(), |x| {
                let line = text.lines().nth(x.1.line as usize - 1);
                let indent = line.map_or(0, |x| x.len() - x.trim_start().len());
                Pos::new(x.1.line, indent as u32 + 1)
            }),
            line => Pos::new(line as u32, x.pos.col as u32),
        };
        let whole = || format!("the body of {what}");
        let part = x.part.clone().unwrap_or_else(whole);
        let message = format!("{part} is not supported yet, so {what} cannot run");
        let mut error = Report::new(&path, text, pos, message);
        error
            .hints
            .push(format!("nomi-rs does not lower it: {}", x.why.0));
        let what = what.clone();
        let it = Missing { what, error };
        // Two instances of a function are one declaration.
        if !out.contains(&it) {
            out.push(it);
        }
    }
    out.sort_by(|x, y| (&x.error.path, x.error.pos).cmp(&(&y.error.path, y.error.pos)));
    out
}

impl Loaded {
    /// The error of a program with no `fn main`, of which there is none to
    /// `verb`.
    pub fn require_main(&self, verb: &str) -> Result<(), String> {
        use nomi_syntax::ast::NodeKind;
        let Some(entry) = self.sources.entry else {
            return Ok(());
        };
        let tree = &self.sources[entry].tree;
        let has = |is: &dyn Fn(&nomi_syntax::ast::FuncDef) -> bool| {
            tree.iter()
                .any(|x| matches!(&x.kind, NodeKind::FuncDef(x) if is(x)))
        };
        if has(&|x| &*x.name == "main") {
            return Ok(());
        }
        let path = self.paths.get(&entry).map(|x| shown(x)).unwrap_or_default();
        let mut why = format!("{path} declares no `fn main`, so there is no program to {verb}");
        if has(&|x| x.export) {
            why += EXPORTS;
        }
        if crate::cases::declares(tree) {
            why += &format!("; to run its tests, use `nomi test {path}`");
        }
        Err(why)
    }
}
