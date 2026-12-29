//! From a program's sources to its image, with no Go.
//!
//! [`std::sources`] parses std, which is in the binary. [`load`] reads a
//! program's files beside it. [`compile`] checks them all (`nomi-check`) and
//! lowers what the program reaches (`nomi-build`).
//!
//! Between the two is [`world::World`], which answers the builder's questions
//! (`nomi_build::input::Checker`) from the checker's tables. `world` holds the
//! declarations: `declare` makes each row, and `answers` is the trait. A body
//! is asked for one at a time, and `reader` makes it: it goes through the
//! syntax, and puts in each expression what the checker recorded of it.
//! `cases` finds the program's tests, `sites` the values that are worked out
//! before a run, and `texts` what a failed `check` prints of its operands.
//! `records` words what a run of tests came to, for a tool that reads it.
//!
//! [`effects`] walks the image for the effects that the program can have, and
//! holds it to its `nomi.toml`'s lists.
//!
//! [`command`] is the `nomi` command over these: it finds a program, compiles
//! it, and runs it, tests it or writes it as an executable.
//!
//! The adapter decides nothing. What neither the syntax nor the checker says
//! is a [`Gap`](nomi_build::input::Gap) with its name, and the function that
//! needs it is left out of the image. A run that calls one stops there.

pub mod cases;
pub mod command;
pub mod effects;
pub mod load;
mod reader;
pub mod records;
mod sites;
pub mod std;
mod syntax;
mod texts;
pub mod world;

use ::std::collections::BTreeMap;
use ::std::path::Path;

use nomi_build::body::Embedded;
use nomi_build::input::Gap;
use nomi_build::program::Made;
use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::render::rendered;
use nomi_check::source::Sources;
use nomi_image::{Image, StrId};
use nomi_syntax::token::Pos;

use world::World;

/// A program's image, and what is not in it.
pub struct Compiled {
    pub image: Image,
    /// The files whose contents follow the image's code.
    pub files: Vec<Embedded>,
    /// Each function that is left out, and why.
    pub gaps: Vec<(String, Gap)>,
}

/// What is wrong with a program's text, in the two forms that `nomi` prints.
pub struct Errors {
    /// `file:line:column: message`, and the same for each help and note.
    pub lines: String,
    /// Each with its source line, and an empty line between two.
    pub shown: String,
}

impl Errors {
    /// Them as a command prints them. `NOMI_DIAGNOSTICS=short` asks for the
    /// lines alone.
    pub fn text(&self) -> &str {
        let form = ::std::env::var("NOMI_DIAGNOSTICS").unwrap_or_default();
        let is_short = |x: &&str| form.eq_ignore_ascii_case(x);
        match ["short", "json"].iter().any(is_short) {
            true => &self.lines,
            false => self.shown.trim_end_matches('\n'),
        }
    }
}

/// Why there is no image.
pub enum Refused {
    Checker(Errors),
    /// What no part of the program can do without.
    Builder(Gap),
}

/// Compiles the program that starts in the entry of `sources`. `names` is
/// what a position calls each file of its own, and `root` the directory of
/// its package.
pub fn compile(
    sources: &Sources,
    names: &BTreeMap<FileId, String>,
    root: &str,
) -> Result<Compiled, Refused> {
    let program = check(sources, names)?;
    lower(sources, program, names, root)
}

/// The checker's tables of a program that has no error.
pub fn check(sources: &Sources, names: &BTreeMap<FileId, String>) -> Result<Program, Refused> {
    let program = nomi_check::check(sources);
    if program.diagnostics.is_empty() {
        return Ok(program);
    }
    let name = |file: FileId| name_of(sources, names, file);
    let (mut lines, mut shown) = (Vec::new(), Vec::new());
    for x in &program.diagnostics {
        shown.push(rendered(sources, &program, x, &name));
        // The path that the rendering gives is a catalog's for an error in one.
        let at = match &x.catalog {
            None => name(x.file),
            Some(locale) => {
                let file = name(x.file);
                let inside = format!("{}.nomi", sources[x.file].module);
                let root = file.strip_suffix(&*inside).unwrap_or_default();
                root.to_string() + &sources.catalog_path(x.file, locale)
            }
        };
        let what = x.problem.message(&program);
        lines.push(in_lines(&at, x.pos, &what, &x.hints(&program)));
        for x in &x.related {
            let (at, what) = (name(x.file), x.what.message(&program));
            lines.push(format!("{at}:{}:{}: note: {what}", x.pos.line, x.pos.col));
        }
    }
    Err(Refused::Checker(Errors {
        lines: lines.join("\n"),
        shown: shown.join("\n"),
    }))
}

/// The image of the program that `program` has the checker's tables of.
pub fn lower(
    sources: &Sources,
    program: Program,
    names: &BTreeMap<FileId, String>,
    root: &str,
) -> Result<Compiled, Refused> {
    let name = |file: FileId| name_of(sources, names, file);
    let world = World::new(sources, program, &name, root).map_err(Refused::Builder)?;
    let made = nomi_build::program::image(&world).map_err(Refused::Builder)?;
    Ok(made.into())
}

/// `what`, at `pos` of the file called `name`, and each of its hints, on lines
/// that say where it is.
fn in_lines(name: &str, pos: Pos, what: &str, hints: &[String]) -> String {
    let at = format!("{name}:{}:{}", pos.line, pos.col);
    let hints = hints.iter();
    let hints = hints.map(|x| format!("\n{at}: help: {}", one_line(x)));
    format!("{at}: {what}{}", hints.collect::<String>())
}

/// `hint` with its lines joined (`OneLineHint` in internal/frontend).
fn one_line(hint: &str) -> String {
    let mut out = String::new();
    for line in hint.lines().map(str::trim).filter(|x| !x.is_empty()) {
        if !out.is_empty() {
            let opens = out.ends_with([':', '{']) || line == "}";
            out.push_str(if opens { " " } else { "; " });
        }
        out.push_str(line);
    }
    out
}

fn name_of(sources: &Sources, names: &BTreeMap<FileId, String>, file: FileId) -> String {
    match names.get(&file) {
        Some(name) => name.clone(),
        None => format!("{}.nomi", sources[file].module),
    }
}

impl From<Made> for Compiled {
    fn from(made: Made) -> Compiled {
        Compiled {
            image: made.image,
            files: made.files,
            gaps: made.gaps,
        }
    }
}

impl Compiled {
    /// Has the image carry `locales`, the data its locale functions read.
    pub fn carry(&mut self, locales: Vec<u8>) {
        self.image.strings.push(locales.into());
        self.image.locales = StrId(self.image.strings.len() as u32 - 1);
    }

    /// The image, with the files it carries after its code.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = nomi_image::encode(&self.image);
        for file in &self.files {
            let path = Path::new(&*file.source);
            let held = ::std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            out.extend(held);
        }
        Ok(out)
    }
}
