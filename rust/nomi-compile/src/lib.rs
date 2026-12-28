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
//!
//! [`command`] is the `nomi` command over these: it finds a program, compiles
//! it, and runs it, tests it or writes it as an executable.
//!
//! The adapter decides nothing. What neither the syntax nor the checker says
//! is a [`Gap`](nomi_build::input::Gap) with its name, and the function that
//! needs it is left out of the image. A run that calls one stops there.

pub mod cases;
pub mod command;
pub mod load;
mod reader;
mod sites;
pub mod std;
mod syntax;
mod texts;
pub mod world;

use ::std::collections::BTreeMap;
use ::std::path::Path;

use nomi_build::body::Embedded;
use nomi_build::input::Gap;
use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_image::{Image, StrId};

use world::World;

/// A program's image, and what is not in it.
pub struct Compiled {
    pub image: Image,
    /// The files whose contents follow the image's code.
    pub files: Vec<Embedded>,
    /// Each function that is left out, and why.
    pub gaps: Vec<(String, Gap)>,
}

/// Why there is no image.
pub enum Refused {
    /// The checker's errors, each with where it is.
    Checker(Vec<String>),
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
    if !program.diagnostics.is_empty() {
        let line = |x: &nomi_check::diagnostic::Diagnostic| {
            let what = x.problem.message(&program);
            let name = name_of(sources, names, x.file);
            format!("{name}:{}:{}: {what}", x.pos.line, x.pos.col)
        };
        return Err(Refused::Checker(
            program.diagnostics.iter().map(line).collect(),
        ));
    }
    Ok(program)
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
    Ok(Compiled {
        image: made.image,
        files: made.files,
        gaps: made.gaps,
    })
}

fn name_of(sources: &Sources, names: &BTreeMap<FileId, String>, file: FileId) -> String {
    match names.get(&file) {
        Some(name) => name.clone(),
        None => format!("{}.nomi", sources[file].module),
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
