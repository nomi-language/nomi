//! The image of the program that starts in a file, or why it has none.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use nomi_build::input::Gap;
use nomi_check::arena::FileId;
use nomi_check::diagnostic::Diagnostic;
use nomi_check::program::Program;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

use super::files::shown;
use super::{say, Standard};
use crate::cases::{listed, Place};
use crate::entries::misplaced;
use crate::load::{self, Loaded, Unread};
use crate::{check, lower, reports, Compiled, Refused};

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
            Unmade::Errors(all) => short(all),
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

fn short(all: &[Report]) -> String {
    let all = all.iter().map(|x| x.short(&shown_name));
    all.collect::<Vec<_>>().join("\n")
}

/// `all` as a command prints them, without the last line's end.
/// `NOMI_DIAGNOSTICS=short` asks for the lines alone.
pub fn text(all: &[Report]) -> String {
    let form = std::env::var(DIAGNOSTICS).unwrap_or_default();
    let is_short = ["short", "json"]
        .iter()
        .any(|x| form.eq_ignore_ascii_case(x));
    if is_short {
        return short(all);
    }
    let all = all.iter().map(|x| x.rendered(&shown_name));
    let all = all.collect::<Vec<_>>().join("\n");
    all.trim_end_matches('\n').to_string()
}

/// Names the form that errors are printed in.
pub const DIAGNOSTICS: &str = "NOMI_DIAGNOSTICS";

fn shown_name(path: &str) -> String {
    shown(Path::new(path))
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
    static STD: LazyLock<Result<Sources, Failure>> = LazyLock::new(crate::std::sources);
    let of_std = |why: &Failure| why.clone().at(Pos::default()).to_string();
    STD.as_ref().map_err(|why| Unmade::Other(of_std(why)))
}

/// Reads the program that starts in the file at `entry`.
pub fn read(entry: &Path) -> Result<Loaded, Unmade> {
    load::program(std_sources()?, entry).map_err(|why| match why {
        Unread::Refused(_, all) => Unmade::Errors(all),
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

pub fn checked(loaded: Loaded) -> Result<Checked, Unmade> {
    let paths = named(&loaded, &|x| x.display().to_string());
    let entry = loaded.sources.entry.and_then(|x| paths.get(&x));
    let misplaced = entry.map(|x| misplaced(&loaded, x)).unwrap_or_default();
    match check(&loaded.sources, &paths) {
        Err(Refused::Checker(all)) => Err(Unmade::Errors([misplaced, all].concat())),
        Err(why) => Err(why.into()),
        Ok(_) if !misplaced.is_empty() => Err(Unmade::Errors(misplaced)),
        Ok(program) => Ok(Checked {
            loaded,
            program,
            paths,
        }),
    }
}

fn named(loaded: &Loaded, name: Named) -> BTreeMap<FileId, String> {
    let paths = loaded.paths.iter();
    paths.map(|(&file, at)| (file, name(at))).collect()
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

    /// Its image, which calls each file as `name` says.
    pub fn image(self, name: Named) -> Result<Compiled, Unmade> {
        let names = named(&self.loaded, name);
        let Loaded {
            sources,
            root,
            manifest,
            ..
        } = self.loaded;
        let root = root.display().to_string();
        let mut made = lower(&sources, self.program, &names, &root)?;
        made.carry(crate::std::locales_of(manifest.as_deref()));
        Ok(made)
    }

    /// The error of each function that the image is made without.
    pub fn gaps(self) -> Result<Vec<Report>, Unmade> {
        let sources = self.loaded.sources.clone();
        let paths = self.paths.clone();
        let made = self.image(&|x| shown(x))?;
        let tests = sources.entry.map(|x| listed(&sources[x].tree));
        let tests = tests.unwrap_or_default();
        let mut out: Vec<Report> = Vec::new();
        for x in &made.gaps {
            let Some(file) = sources.find(&x.module) else {
                continue;
            };
            let path = match paths.get(&file) {
                Some(path) => path.clone(),
                None => format!("{}.nomi", x.module),
            };
            let (what, text) = (&x.what, &sources[file].text);
            let is_it =
                |test: &&(String, Place)| *what == format!("test {}", quote(test.0.as_bytes()));
            let pos = match x.pos.line {
                0 => tests.iter().find(is_it).map_or(Pos::default(), |x| {
                    let line = text.lines().nth(x.1.line as usize - 1);
                    let indent = line.map_or(0, |x| x.len() - x.trim_start().len());
                    Pos::new(x.1.line, indent as u32 + 1)
                }),
                line => Pos::new(line as u32, x.pos.col as u32),
            };
            let message = format!("the body of {what} is not supported yet, so {what} cannot run");
            let mut report = Report::new(&path, text, pos, message);
            report
                .hints
                .push(format!("nomi-rs does not lower it: {}", x.why.0));
            // Two instances of a function are one declaration.
            if !out.contains(&report) {
                out.push(report);
            }
        }
        out.sort_by(|x, y| (&x.path, x.pos).cmp(&(&y.path, y.pos)));
        Ok(out)
    }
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
