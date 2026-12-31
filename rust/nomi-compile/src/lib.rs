//! From a program's sources to its image, with no Go.
//!
//! [`std::sources`] parses and declares std, which is in the binary. [`load`]
//! reads a program's files beside it. [`compile`] checks them all (`nomi-check`)
//! and lowers what the program reaches (`nomi-build`).
//!
//! Between the two is [`world::World`], which answers the builder's questions
//! (`nomi_build::input::Checker`) from the checker's tables. `world` holds the
//! declarations: `declare` makes each row, and `answers` is the trait. A body
//! is asked for one at a time, and `reader` makes it: it goes through the
//! syntax, and puts in each expression what the checker recorded of it.
//! `cases` finds the program's tests, `sites` the values that are worked out
//! before a run, and `texts` what a failed `check` prints of its operands.
//!
//! After it, `literals` tries each literal that a function of its type reads
//! or a rule is for, by a run of that function, and the wrong ones are errors
//! as the checker's are ([`Refused::Checker`]).
//!
//! `records` words what a run of tests came to, for a tool that reads it.
//!
//! [`expression`] compiles what a debugger evaluates where a program stands.
//!
//! [`repl`] is a session of inputs, each compiled beside the ones before it.
//!
//! [`effects`] walks the image for the effects that the program can have, and
//! holds it to its `nomi.toml`'s lists.
//!
//! [`command`] has the commands of `nomi` over these: they find a program,
//! compile it, and run it, test it or write it as an executable. [`compiler`] is
//! what a program that runs reaches through `std::compiler`.
//!
//! The adapter decides nothing. What neither the syntax nor the checker says
//! is a [`Gap`](nomi_build::input::Gap) with its name, and the function that
//! needs it is left out of the image. A command refuses the program when what it
//! runs reaches one, and blocks a test that does.

pub mod cases;
pub mod command;
pub mod compiler;
pub mod effects;
pub mod entries;
pub mod expression;
pub mod hosts;
mod literals;
pub mod load;
mod reader;
pub mod records;
pub mod release;
pub mod repl;
mod sites;
pub mod std;
mod syntax;
mod texts;
pub mod typescript;
pub mod world;

use ::std::collections::BTreeMap;
use ::std::path::Path;

use nomi_build::body::Embedded;
use nomi_build::input::Gap;
use nomi_build::program::{Made, Missing};
use nomi_check::arena::FileId;
use nomi_check::diagnostic::Diagnostic;
use nomi_check::program::Program;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_image::{Image, StrId};

pub use literals::Setting;

use world::World;

/// A program's image, and what is not in it.
pub struct Compiled {
    pub image: Image,
    /// The files whose contents follow the image's code.
    pub files: Vec<Embedded>,
    /// Each function that is left out.
    pub gaps: Vec<Missing>,
}

/// Names the form that errors are printed in.
pub const DIAGNOSTICS: &str = "NOMI_DIAGNOSTICS";

/// `all` as a command prints them, in color when `color` says so, without the
/// last line's end.
/// `NOMI_DIAGNOSTICS=short` asks for the lines alone.
pub fn text(all: &[Report], color: bool) -> String {
    let form = ::std::env::var(DIAGNOSTICS).unwrap_or_default();
    let is_short = |x: &&str| form.eq_ignore_ascii_case(x);
    if ["short", "json"].iter().any(is_short) {
        return lines(all);
    }
    let all = all.iter().map(|x| x.drawn(&shown_name, color));
    let all = all.collect::<Vec<_>>().join("\n");
    all.trim_end_matches('\n').to_string()
}

/// `all` on lines that say where each is, which a tool reads.
pub fn lines(all: &[Report]) -> String {
    let all = all.iter().map(|x| x.short(&shown_name));
    all.collect::<Vec<_>>().join("\n")
}

fn shown_name(path: &str) -> String {
    load::shown(Path::new(path))
}

/// Why there is no image.
pub enum Refused {
    /// What is wrong with its text.
    Checker(Vec<Report>),
    /// What no part of the program can do without.
    Builder(Gap),
}

/// Compiles the program that starts in the entry of `sources`.
pub fn compile(sources: &Sources, setting: Setting) -> Result<Compiled, Refused> {
    let program = check(sources, setting.paths)?;
    lower(sources, program, setting)
}

/// The checker's tables of a program that has no error.
pub fn check(sources: &Sources, names: &BTreeMap<FileId, String>) -> Result<Program, Refused> {
    let program = nomi_check::check_to_lower(sources, |x| world::own_files(sources, x));
    if program.diagnostics.is_empty() {
        return Ok(program);
    }
    let all = reports(sources, &program, &program.diagnostics, names);
    Err(Refused::Checker(all))
}

/// What is printed of `all`, which the checker says of `program`.
pub fn reports<'d>(
    sources: &Sources,
    program: &Program,
    all: impl IntoIterator<Item = &'d Diagnostic>,
    names: &BTreeMap<FileId, String>,
) -> Vec<Report> {
    let name = |file: FileId| name_of(sources, names, file);
    let all = all.into_iter();
    all.map(|x| Report::of(sources, program, x, &name))
        .collect()
}

/// The image of the program that `program` has the checker's tables of, each
/// of whose literals is right.
pub fn lower(sources: &Sources, program: Program, setting: Setting) -> Result<Compiled, Refused> {
    let (_, made) = made(sources, program, setting)?;
    Ok(made.into())
}

/// What the builder reads of such a program too, for one that asks it for more
/// than the image.
fn made<'a>(
    sources: &'a Sources,
    program: Program,
    setting: Setting,
) -> Result<(World<'a>, Made), Refused> {
    let name = |file: FileId| name_of(sources, setting.names, file);
    let world = World::new(sources, program, &name, setting.root).map_err(Refused::Builder)?;
    let made = nomi_build::program::image(&world).map_err(Refused::Builder)?;
    let wrong = literals::check(&world, &made, setting);
    match wrong.is_empty() {
        true => Ok((world, made)),
        false => Err(Refused::Checker(wrong)),
    }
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
        out.extend(self.region()?);
        Ok(out)
    }

    /// What the files that it carries hold, one after another.
    pub fn region(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        for file in &self.files {
            let path = Path::new(&*file.source);
            let held = ::std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            out.extend(held);
        }
        Ok(out)
    }
}
