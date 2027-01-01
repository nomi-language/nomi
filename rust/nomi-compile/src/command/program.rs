//! The image of the program that starts in a file, or why it has none.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use nomi_build::program::{Missing as Gap, Root};
use nomi_check::arena::FileId;
use nomi_check::diagnostic::Diagnostic;
use nomi_check::program::Program;
use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_effects::{host_roots, main_roots, Cases, Edge, Reach, Roots, Walk};
use nomi_host::is_colored;
use nomi_image::{FuncId, Image, StrId, SymbolId};
use nomi_locale::Selection;
use nomi_project::files::slashed;
use nomi_syntax::ast::{FuncDef, NodeKind};
use nomi_syntax::token::Pos;

use super::files::shown;
use super::locales::split;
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

    /// It as a command prints it, in color when `color` says so.
    pub fn text(&self, color: bool) -> String {
        match self {
            Unmade::Errors(all) => text(all, color),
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
        say(Standard::Error, &text(all, is_colored(Standard::Error)));
    }
}

impl From<String> for Unmade {
    fn from(why: String) -> Unmade {
        Unmade::Other(why)
    }
}

impl From<Unread> for Unmade {
    fn from(why: Unread) -> Unmade {
        match why {
            Unread::Refused(_, all) => Unmade::Errors(all),
            Unread::Project(_, of) => Unmade::Errors(vec![*of]),
            Unread::Disk(why) => Unmade::Other(why),
        }
    }
}

impl From<Refused> for Unmade {
    fn from(why: Refused) -> Unmade {
        match why {
            Refused::Checker(errors) => Unmade::Errors(errors),
            Refused::Builder(why) => Unmade::Gap(format!("unsupported: {}", why.0)),
        }
    }
}

/// Reads the program that starts in the file at `entry`.
pub fn read(entry: &Path) -> Result<Loaded, Unmade> {
    Ok(load::program(crate::std::shared(), entry)?)
}

/// The module of std that is `module`, whose tests are run.
pub fn read_std(module: &str) -> Loaded {
    load::std_module(crate::std::shared(), module)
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

/// `loaded`, whose `host fn`s nothing answers.
pub fn checked(loaded: Loaded) -> Result<Checked, Unmade> {
    let checked = checked_for_a_host(loaded)?;
    match unmet(&checked.loaded) {
        Some(why) => Err(Unmade::Other(why)),
        None => Ok(checked),
    }
}

/// `loaded`, whose `host fn`s the host that loads it is to answer.
pub fn checked_for_a_host(loaded: Loaded) -> Result<Checked, Unmade> {
    CHECKED.fetch_add(1, Ordering::Relaxed);
    let paths = names(&loaded, &|x| slashed(x));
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

/// What a command makes an image for, which says what of the program the lists
/// in the project's `nomi.toml` are to allow.
pub enum For<'a> {
    Check,
    Run,
    /// The tests that it takes, by their names.
    Tests(&'a dyn Fn(&str) -> bool),
    Build,
    /// A build for a host that calls what the program exports.
    Calls,
    /// One for a page, which fetches locales too.
    Page,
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
    /// made without that a check or a test needs. There is none of a program
    /// that its lists do not allow, nor for a run that reaches what is not
    /// lowered.
    pub fn image(self, name: Named, what: For) -> Result<(Compiled, Vec<Missing>), Unmade> {
        let Checked {
            loaded,
            program,
            paths,
        } = self;
        let names = names(&loaded, name);
        let manifest = loaded.manifest.as_deref();
        let root = slashed(&loaded.root);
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
        let is_built = matches!(what, For::Build | For::Calls | For::Page);
        let is_for_a_page = matches!(what, For::Page);
        let image = &whole.made.image;
        let is_run = matches!(what, For::Run | For::Tests(_));
        let loads = is_run && super::locales::loads_catalogs(image);
        let needs = match &what {
            For::Run | For::Build => Needs::Main,
            For::Calls | For::Page => Needs::Calls,
            For::Tests(_) => Needs::Tests,
            For::Check | For::Effects(_) => Needs::Whole,
        };
        let refused = match (&held, what) {
            (None, _) => Vec::new(),
            (Some(held), For::Check) => held.refused_by_check(&whole),
            (Some(held), For::Run) => held.refused_by_run(image),
            (Some(held), For::Tests(is_taken)) => held.refused_by_tests(image, is_taken),
            (Some(held), For::Build | For::Calls | For::Page) => held.refused_by_build(image),
            (Some(held), For::Effects(reach)) => {
                held.add_to(reach, &whole);
                Vec::new()
            }
        };
        if !refused.is_empty() {
            return Err(Unmade::Errors(refused));
        }
        let mut made = whole.made;
        let missing = missing(&loaded.sources, &paths, &made.image, &made.gaps, needs);
        if matches!(needs, Needs::Main | Needs::Calls) && !missing.is_empty() {
            return Err(unlowered(missing));
        }
        let is_cut = is_built || loads;
        let read = is_cut.then(|| cut(&mut made, needs)).transpose()?;
        let locales = match read.filter(|_| is_built) {
            Some(read) if is_for_a_page => split(&mut made, manifest, &read),
            Some(read) => crate::std::locales_read(manifest, &[], &read),
            None => crate::std::locales_of(manifest),
        };
        if !locales.is_empty() {
            made.carry(locales);
        }
        Ok((made, missing))
    }
}

/// Leaves in `made` only what `needs` reaches, its `main`, the exports that a
/// host is to call or its tests. Answers what of the locale data that reads.
///
/// The tests of a file run in one image, so it has what any of them reaches,
/// whichever of them are to run.
///
/// Whatever is not left is not reached: a program that the walk is wrong of is
/// not built.
fn cut(made: &mut Compiled, needs: Needs) -> Result<Selection, Unmade> {
    let are_tests = needs == Needs::Tests;
    if needs != Needs::Calls {
        made.image.exports.clear();
        made.image.host_fns.clear();
    }
    let without = |name: &str| {
        Unmade::Gap(format!(
            "internal error: the built program is without {name}, which it reaches"
        ))
    };
    let walk = match are_tests {
        true => nomi_effects::tested(&made.image),
        false => nomi_effects::built(&made.image),
    };
    // A test that reaches what is not lowered is not run.
    let lacks = walk.lacks().next().filter(|_| !are_tests);
    if let Some((sym, _)) = lacks {
        let name = String::from_utf8_lossy(&made.image[made.image[sym].name]);
        return Err(without(&format!("`{name}`")));
    }
    let called = walk.host_functions();
    let compiles = called.iter().any(|x| x.starts_with("compiler."));
    let image = made.image.pruned(&|x| walk.reached(x));
    let mut image = image.map_err(|name| without(&name))?;
    let read = super::locales::read_by(&image, &called);
    if !compiles {
        // Only std::compiler reads files from it.
        image.root = StrId(0);
    }
    let sums: BTreeSet<&[u8]> = image.files.iter().map(|x| &image[x.sum]).collect();
    made.files.retain(|x| sums.contains(x.sum.as_bytes()));
    made.image = image;
    Ok(read)
}

/// The parts of a program that are to have all they reach.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Needs {
    /// `main` and the boot.
    Main,
    /// Those and the exports.
    Calls,
    /// Each test, on its own.
    Tests,
    /// `main`, the exports and the tests.
    Whole,
}

/// A function that an image is made without, and that something needs.
pub struct Missing {
    /// The test that reaches it, or whose body it is, when each is asked about.
    pub test: Option<String>,
    pub error: Report,
}

/// The refusal of a program for what is not lowered.
pub(super) fn unlowered(missing: Vec<Missing>) -> Unmade {
    Unmade::Errors(missing.into_iter().map(|x| x.error).collect())
}

/// Each of `gaps` that `needs` reaches in `image`, and what a message says of
/// how.
fn reached<'g>(
    image: &Image,
    gaps: &'g [Gap],
    needs: Needs,
) -> Vec<(Option<String>, &'g Gap, Option<String>)> {
    let mut out = Vec::new();
    let mut add = |test: Option<&str>, lacks: Vec<(SymbolId, Option<String>)>| {
        let test = test.map(str::to_string);
        for (sym, way) in lacks {
            let gap = gaps.iter().find(|x| x.sym == Some(sym));
            out.extend(gap.map(|x| (test.clone(), x, way)));
        }
    };
    let from = |funcs: &[FuncId], boots: &[SymbolId]| {
        let roots = Roots {
            funcs,
            kind: Edge::Root,
            boots,
            late: &[],
        };
        Walk::new(image, roots).lacks().collect()
    };
    if needs != Needs::Tests {
        let (funcs, boots) = match needs {
            Needs::Main => main_roots(image),
            _ => host_roots(image),
        };
        add(None, from(&funcs, &boots));
    }
    if matches!(needs, Needs::Tests | Needs::Whole) {
        let whole = |x: &str| x.into();
        let cases = Cases::new(image, &whole);
        for (name, case) in cases.listed() {
            let test = (needs == Needs::Tests).then_some(name);
            add(test, cases.reach(case).lacks().collect());
        }
    }
    // A root that is not there is in no walk.
    for x in gaps {
        let test = match (&x.root, needs) {
            (Some(Root::Test(name)), Needs::Tests) => Some(name.clone()),
            (Some(_), Needs::Whole) | (Some(Root::Main), Needs::Main) => None,
            (Some(Root::Main | Root::Export), Needs::Calls) => None,
            _ => continue,
        };
        out.push((test, x, None));
    }
    out
}

/// What closes each error of what is not lowered, so that nobody takes it for a
/// mistake of the program's.
const GAP: &str = "this is a gap in Nomi, not a mistake in your code; please report it at https://github.com/nomi-language/nomi/issues";

/// Asks for the builder's own reason too.
const DEBUG: &str = "NOMI_DEBUG_LOWERING";

/// What a command says of those of `gaps`, which `image` is made without, that
/// `needs` reaches, by the names in `paths`.
pub(crate) fn missing(
    sources: &Sources,
    paths: &BTreeMap<FileId, String>,
    image: &Image,
    gaps: &[Gap],
    needs: Needs,
) -> Vec<Missing> {
    if gaps.is_empty() {
        return Vec::new();
    }
    let tests = sources.entry.map(|x| listed(&sources[x].tree));
    let tests = tests.unwrap_or_default();
    let is_debugged = std::env::var(DEBUG).is_ok_and(|x| !x.is_empty() && x != "0");
    let mut out: Vec<Missing> = Vec::new();
    for (test, x, way) in reached(image, gaps, needs) {
        let Some(file) = sources.find(&x.module) else {
            continue;
        };
        let path = match paths.get(&file) {
            Some(path) => path.clone(),
            None => format!("{}.nomi", x.module),
        };
        let (what, text) = (&x.what, &sources[file].text);
        let is_it =
            |test: &&(String, Place)| matches!(&x.root, Some(Root::Test(name)) if *name == test.0);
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
        let way = way.map(|x| format!("the program reaches it through {x}"));
        error.hints.extend(way);
        error.hints.push(GAP.into());
        if is_debugged {
            let why = format!("the lowering's reason: [{}] {}", x.name, x.why.0);
            error.hints.push(why);
        }
        // Two instances of a function are one declaration, and what two tests
        // reach is said once of the whole.
        let is_said = |of: &Missing| {
            let (of, at) = (&of.error, &of.test);
            (&of.path, of.pos, &of.message, at) == (&error.path, pos, &error.message, &test)
        };
        if !out.iter().any(is_said) {
            out.push(Missing { test, error });
        }
    }
    out.sort_by(|x, y| (&x.error.path, x.error.pos).cmp(&(&y.error.path, y.error.pos)));
    out
}

impl Loaded {
    /// Whether the program's own file has a function that `is` says.
    fn declares(&self, is: impl Fn(&FuncDef) -> bool) -> bool {
        let tree = self.sources.entry.map(|x| self.sources[x].tree.iter());
        let mut nodes = tree.into_iter().flatten();
        nodes.any(|x| matches!(&x.kind, NodeKind::FuncDef(x) if is(x)))
    }

    /// Whether the program has functions for a host to call.
    pub fn has_exports(&self) -> bool {
        self.declares(|x| x.export)
    }

    /// Whether it has those and no `fn main`.
    pub fn is_exports_alone(&self) -> bool {
        self.has_exports() && !self.declares(|x| &*x.name == "main")
    }

    /// The error of a program with no `fn main`, of which there is none to
    /// `verb`.
    pub fn require_main(&self, verb: &str) -> Result<(), String> {
        let Some(entry) = self.sources.entry else {
            return Ok(());
        };
        if self.declares(|x| &*x.name == "main") {
            return Ok(());
        }
        let path = self.paths.get(&entry).map(|x| shown(x)).unwrap_or_default();
        let mut why = format!("{path} declares no `fn main`, so there is no program to {verb}");
        if self.declares(|x| x.export) {
            why += EXPORTS;
        }
        if crate::cases::declares(&self.sources[entry].tree) {
            why += &format!("; to run its tests, use `nomi test {path}`");
        }
        Err(why)
    }
}
