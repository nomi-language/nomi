//! The image of the program that starts in a file, or why it has none.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use nomi_build::input::Gap;
use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::token::Pos;

use super::files::{error_lines, shown};
use crate::load::{self, Loaded, Unread};
use crate::{check, lower, Compiled, Errors, Refused};

/// What the refusal of a program with exported functions and no `main` says.
const EXPORTS: &str = "; its exported functions are called by a host, so build it for a page with `nomi build --web`, or as a WASI reactor with `nomi build --target wasip1/wasm`";

/// Why a program has no image.
pub enum Unmade {
    /// What is wrong with its text.
    Errors(Errors),
    /// Anything else that is wrong with it.
    Other(String),
    /// What the Rust compiler does not do.
    Gap(String),
}

impl Unmade {
    /// It on lines of their own, which a tool reads.
    pub fn lines(&self) -> &str {
        match self {
            Unmade::Errors(x) => &x.lines,
            Unmade::Other(text) | Unmade::Gap(text) => text,
        }
    }

    /// It as a command prints it. `NOMI_DIAGNOSTICS=short` asks for the lines
    /// alone.
    pub fn text(&self) -> &str {
        let form = std::env::var("NOMI_DIAGNOSTICS").unwrap_or_default();
        let is_short = ["short", "json"]
            .iter()
            .any(|x| form.eq_ignore_ascii_case(x));
        match self {
            Unmade::Errors(x) if !is_short => x.shown.trim_end_matches('\n'),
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
        Unread::Refused(path, why) => {
            let why = why.at(Pos::default());
            let lines = error_lines(&shown(&path), &why);
            // Nothing renders a syntax error with its source line yet.
            let shown = lines.clone();
            Unmade::Errors(Errors { lines, shown })
        }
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
    names: BTreeMap<FileId, String>,
}

pub fn checked(loaded: Loaded, name: Named) -> Result<Checked, Unmade> {
    let paths = loaded.paths.iter();
    let names = paths.map(|(&file, at)| (file, name(at))).collect();
    let program = check(&loaded.sources, &names)?;
    Ok(Checked {
        loaded,
        program,
        names,
    })
}

impl Checked {
    pub fn image(self) -> Result<Compiled, Unmade> {
        let Loaded {
            sources,
            root,
            manifest,
            ..
        } = self.loaded;
        let root = root.display().to_string();
        let mut made = lower(&sources, self.program, &self.names, &root)?;
        made.carry(crate::std::locales_of(manifest.as_deref()));
        Ok(made)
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
