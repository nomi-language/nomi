//! The literals of a program, each tried before the program runs
//! (`checkLiterals` in vmhost/literals.go).
//!
//! `Date"2026-02-30"` is text that a function of `Date`'s reads, and
//! `Port(70000)` is a value that `Port`'s rule refuses. Both functions are
//! Nomi code, so nothing but a run of them says whether the literal is right.
//! [`check`] lowers what tries each literal of the program's own files into
//! an image that holds nothing else ([`nomi_build::program::checks`]), calls
//! each function in it on this crate's engine ([`nomi_vm::Evaluator`]), and
//! answers a report for each literal that is refused.
//!
//! The program's image is as if none of this had been done. A run calls the
//! same functions again, once for each literal, and comes to the same values.
//!
//! No function is called that has effects, reads an app field or a hash, or
//! calls one whose cost grows with its argument. Those are found first, in all
//! that it can reach ([`nomi_effects::Evaluation`]), and its literal is
//! refused, or its rule where that is declared. Any other may take [`STEPS`]
//! instructions.

mod currencies;
mod position;
mod subtypes;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use nomi_build::body;
use nomi_build::input::{Checker, Point, Ty, Type};
use nomi_build::program::{checks, Checks, Literal, Made, Missing};
use nomi_check::arena::{DeclId, FileId, Id};
use nomi_check::program::{Program, Shape};
use nomi_check::render::Report;
use nomi_effects::{lacks, Evaluation};
use nomi_image::{FuncId, Image};
use nomi_locale::Data;
use nomi_project::Manifest;
use nomi_rt::{RecordKind, Value};
use nomi_syntax::token::Pos;
use nomi_vm::{held, Evaluator, Stopped};

use crate::world::World;

/// How many instructions one function may take. Go counts calls and turns of
/// a loop, a million of them, and that is what a message says. A turn takes
/// up to some tens of instructions.
const STEPS: u64 = 50_000_000;
const SAID_STEPS: &str = "1000000 steps";

const INVALID: &str = "invalid-literal";
const SEEDED: &str = "seeded-hash";

const SEEDED_HINT: &str =
    "the compiler runs it once, and a hash (`Hashable.hash`, `String.hash`) is keyed by a seed \
     each run draws, so its answer could differ when the program runs; compare the values \
     themselves, or build a Map or Set, whose answers do not depend on the seed";

const WITHOUT_APP: &str = "a literal is built when the program is checked, and an app field \
                           exists only while the program runs";

const NOT_CARRIED: &str =
    "a locale the program does not carry formats as its source locale; to name one it only \
     compares or negotiates, parse it while the program runs with `Locale.parse`";

const PURE_CHECK: &str =
    "a checked literal's check runs when the program is checked, so it may not print, read files \
     or the clock, start tasks, read an application field, read a hash or call a function whose \
     cost grows with its argument";

/// What a program is besides its sources.
#[derive(Clone, Copy)]
pub struct Setting<'s> {
    /// What a position in the image calls each file of its own.
    pub names: &'s BTreeMap<FileId, String>,
    /// What an error calls each.
    pub paths: &'s BTreeMap<FileId, String>,
    /// The directory of its package.
    pub root: &'s str,
    /// The manifest of its package.
    pub manifest: Option<&'s Manifest>,
}

/// The errors of the literals of the program that `world` is, and `made` its
/// image.
pub(crate) fn check(world: &World<'_>, made: &Made, setting: Setting<'_>) -> Vec<Report> {
    let files: Vec<FileId> = world.sources.ids().filter(|&x| world.is_own(x)).collect();
    let files: Vec<FileId> = files
        .into_iter()
        .filter(|&x| &*world.sources[x].package != "std")
        .collect();
    let mut own: Vec<(FileId, &Literal)> = Vec::new();
    for x in &made.literals {
        let file = files.iter().find(|&&file| world.file_id(file) == x.file);
        own.extend(file.map(|&file| (file, x)));
    }
    let entry = world.entry_file();
    own.sort_by_key(|(file, x)| (*file != entry, file.index(), x.of.whole.start));
    let sites = world.sites.held.iter();
    let sites = sites.filter(|x| files.contains(&x.file));
    let sites = sites.flat_map(|x| x.made.into_iter().chain(x.rules.iter().map(|x| x.1)));
    let rules = {
        let p = world.program.borrow();
        let own = |x: &&(DeclId, _)| files.contains(&p.decls[x.0].file);
        let rules = world.sites.ruled.iter().filter(own);
        rules.flat_map(|x| x.1.iter().copied()).collect::<Vec<_>>()
    };
    let sites: Vec<u32> = sites.chain(rules).collect();
    let mut pass = Pass::new(world, setting);
    let mut out = Vec::new();
    if !own.is_empty() || !sites.is_empty() {
        let list: Vec<Literal> = own.iter().map(|x| x.1.clone()).collect();
        let Checks {
            image,
            literals,
            sites,
            gaps,
        } = checks(world, &list, &sites);
        let called = literals.iter().filter_map(|x| x.0);
        let called: Vec<FuncId> = called.chain(sites.values().copied()).collect();
        let clean = Evaluation::of(&image, &called) == Evaluation::default();
        if !clean {
            pass.barred = pass.barred_of(&image, &called, &gaps);
        }
        let tries = (!clean).then_some((&image, &sites));
        pass.rules = pass.barred_rules(&files, tries, made);
        pass.run = Evaluator::new(image, STEPS, locales(setting.manifest)).ok();
        let mut refused = HashSet::new();
        for ((file, x), funcs) in own.iter().zip(literals) {
            out.extend(pass.literal(*file, x, funcs, &mut refused));
        }
        let within = own.iter().map(|(file, x)| (*file, pos(x.of.whole.start)));
        out.extend(pass.subtypes(&files, &sites, &within.collect::<Vec<_>>()));
    }
    out.extend(pass.currency_calls(&files));
    out
}

/// The app field `name` after the type that declares it.
pub(crate) fn app_field(p: &Program, name: &str) -> String {
    let has = |decl: &&DeclId| match p.type_decl(**decl).map(|x| &x.shape) {
        Some(Shape::Struct { fields, .. }) => fields.iter().any(|x| p.text(x.name) == name),
        _ => false,
    };
    match p.apps.iter().filter(has).min_by_key(|x| x.index()) {
        Some(&app) => format!("{}.{name}", p.text(p.decls[app].name)),
        None => name.to_string(),
    }
}

/// The hints of the calls of `Currency.custom` in the program's first file
/// that name a currency its package lists.
pub(crate) fn currency_hints(world: &World<'_>, setting: Setting<'_>) -> Vec<Report> {
    Pass::new(world, setting).currency_hints(world.entry_file())
}

/// Reads the locale data that the program carries.
pub(crate) fn locales(
    manifest: Option<&Manifest>,
) -> impl Fn() -> Result<Arc<Data>, String> + Send + Sync + 'static {
    let listed = manifest.filter(|x| x.locales.is_some()).cloned();
    move || match &listed {
        Some(_) => {
            let data = crate::std::locales_of(listed.as_ref());
            let data = Data::decode(&data).map_err(|why| why.to_string());
            data.map(Arc::new)
        }
        None => Ok(crate::std::shared_locale_data()),
    }
}

struct Pass<'p, 'a> {
    world: &'p World<'a>,
    setting: Setting<'p>,
    run: Option<Evaluator>,
    /// The functions that are not to be called.
    barred: HashMap<FuncId, Unvalued>,
    /// The types whose rule is not to be, whether or not a literal needs it.
    rules: Vec<(DeclId, Barred)>,
}

/// Why a function gives no value.
#[derive(Clone)]
enum Unvalued {
    Barred(Barred),
    /// It failed, as this says.
    Failed(String),
    OverSteps,
    /// It reaches what is not lowered, or what the engine cannot do.
    Lacks(String),
}

/// What a function does that one called for its value may not.
#[derive(Clone)]
struct Barred {
    by: By,
    /// Each time it does.
    list: String,
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Effects,
    AppFields,
    Cost,
    Seed,
}

impl Barred {
    fn says(&self) -> String {
        let list = &self.list;
        match self.by {
            By::Effects => format!("has effects ({list})"),
            By::AppFields => format!("reads {list}"),
            By::Cost => format!("calls a function whose cost grows with its argument ({list})"),
            By::Seed => format!("reads a hash, which differs between runs ({list})"),
        }
    }

    /// The code of an error for this, and its hint, which are `code` and
    /// `hint` when it is no hash.
    fn told(&self, code: &'static str, hint: Option<String>) -> (&'static str, Option<String>) {
        match self.by {
            By::Seed => (SEEDED, Some(SEEDED_HINT.into())),
            _ => (code, hint),
        }
    }
}

impl<'p, 'a> Pass<'p, 'a> {
    fn new(world: &'p World<'a>, setting: Setting<'p>) -> Pass<'p, 'a> {
        Pass {
            world,
            setting,
            run: None,
            barred: HashMap::new(),
            rules: Vec::new(),
        }
    }
}

impl Pass<'_, '_> {
    /// Those of `called` that are not to be called.
    fn barred_of(
        &self,
        image: &Image,
        called: &[FuncId],
        gaps: &[Missing],
    ) -> HashMap<FuncId, Unvalued> {
        let why = |func: FuncId| {
            if let Some(name) = lacks(image, func) {
                let why = gaps.iter().find(|x| x.name == name);
                let why = why.map_or("it has no body", |x| &x.why.0);
                return Some(Unvalued::Lacks(format!("{name}: {why}")));
            }
            Some(Unvalued::Barred(
                self.barred_by(&Evaluation::of(image, &[func]))?,
            ))
        };
        let all = called.iter().filter_map(|&x| Some((x, why(x)?)));
        all.collect()
    }

    /// The first kind of thing that `found` has.
    fn barred_by(&self, found: &Evaluation) -> Option<Barred> {
        let joined = |all: &BTreeSet<String>| {
            let all: Vec<&str> = all.iter().map(String::as_str).collect();
            all.join("; ")
        };
        let (by, list) = match found {
            x if !x.effects.is_empty() => (By::Effects, joined(&x.effects)),
            x if !x.app_fields.is_empty() => {
                let all: BTreeSet<String> =
                    x.app_fields.iter().map(|x| self.app_field(x)).collect();
                let all: Vec<String> = all.iter().map(|x| format!("`{x}`")).collect();
                (By::AppFields, all.join(", "))
            }
            x if !x.unbounded.is_empty() => (By::Cost, joined(&x.unbounded)),
            x if !x.seeded.is_empty() => (By::Seed, joined(&x.seeded)),
            _ => return None,
        };
        Some(Barred { by, list })
    }

    /// What `func` answers, when it may be called.
    fn value(&self, func: FuncId) -> Result<Value, Unvalued> {
        match self.barred.get(&func) {
            Some(why) => Err(why.clone()),
            None => self.call(func, Vec::new()),
        }
    }

    fn call(&self, func: FuncId, args: Vec<Value>) -> Result<Value, Unvalued> {
        let Some(run) = &self.run else {
            return Err(Unvalued::Lacks("the engine does not load it".into()));
        };
        run.call(func, args).map_err(|why| match why {
            Stopped::Failed(why) => Unvalued::Failed(why),
            Stopped::OverBudget => Unvalued::OverSteps,
            Stopped::Unable(why) => Unvalued::Lacks(why.end().1.unwrap_or_default()),
        })
    }

    fn path(&self, file: FileId) -> String {
        crate::name_of(self.world.sources, self.setting.paths, file)
    }

    /// The error `message` at `start` of `file`, up to `end` when that is
    /// known.
    fn report(
        &self,
        (file, start, end): (FileId, Pos, Pos),
        code: &'static str,
        message: String,
        hints: impl IntoIterator<Item = String>,
    ) -> Report {
        let text = &self.world.sources[file].text;
        let mut out = Report::new(&self.path(file), text, start, message);
        if end.is_known() {
            out.end = end;
        }
        out.code = code;
        out.hints.extend(hints);
        out
    }

    /// An app field after the type that declares it.
    fn app_field(&self, name: &str) -> String {
        app_field(&self.world.program.borrow(), name)
    }

    /// What reads the text of `x`, called.
    fn literal(
        &self,
        file: FileId,
        x: &Literal,
        (func, failure): (Option<FuncId>, Option<FuncId>),
        refused: &mut HashSet<DeclId>,
    ) -> Option<Report> {
        let of = &*x.of;
        // One that is not lowered is reported where the program reaches it.
        let answer = self.value(func?);
        if of.checked.is_some() {
            return self.checked_literal(file, of, answer, failure, refused);
        }
        let label = format!("typed literal {}", label(of, false));
        let place = (file, pos(of.whole.start), pos(of.whole.end));
        let invalid = |message, hint| Some(self.report(place, INVALID, message, hint));
        let not_run = |code, why: String, hint: Option<String>| {
            let message = format!("{label} cannot be checked at compile time: its handler {why}");
            Some(self.report(place, code, message, hint))
        };
        let instead = format!(
            "a typed literal without `${{...}}` slots is checked at compile time; to build the \
             value when the program runs, call one of `{}`'s functions instead, such as its \
             `parse`, and handle its result",
            tag(of)
        );
        let instead = Some(instead);
        let answer = match answer {
            Ok(answer) => answer,
            Err(Unvalued::Barred(what)) => {
                let mut why = what.says();
                if what.by == By::AppFields {
                    why = format!("{why}: {WITHOUT_APP}");
                }
                let (code, hint) = what.told(INVALID, instead);
                return not_run(code, why, hint);
            }
            Err(Unvalued::OverSteps) => {
                let why = format!("did not finish within {SAID_STEPS}");
                return not_run(INVALID, why, instead);
            }
            Err(Unvalued::Failed(why)) => {
                return not_run(INVALID, format!("failed: {why}"), instead);
            }
            Err(Unvalued::Lacks(_)) => return None,
        };
        let (module, name) = self.succeeds(x.ty)?;
        let (variant, payload) = held(&answer)?;
        let payload = payload?;
        if variant != "Ok" {
            let why = self.message(payload, failure);
            return invalid(format!("{label} is invalid: {why}"), None);
        }
        match (&*module, &*name) {
            ("std/locale", "Locale") => {
                let why = text_of(&payload).and_then(|x| self.not_carried(&x))?;
                invalid(format!("{label}: {why}"), Some(NOT_CARRIED.into()))
            }
            ("std/currency", "Currency") | ("std/money", "Money") => {
                let record = payload.as_record();
                let field = record.and_then(|x| x.field_named("currency"));
                let currency = text_of(field.unwrap_or(&payload));
                let currency = currency.filter(|x| x.contains(':'))?;
                let (why, hint) = self.unlisted(file, &currency)?;
                invalid(format!("{label}: {why}"), hint)
            }
            _ => None,
        }
    }

    /// The type of the value in an `Ok` of `ty`, by its module and name. None
    /// when `ty` is no Result.
    fn succeeds(&self, ty: Ty) -> Option<(String, String)> {
        let t = self.world.tables();
        let of = |ty: Ty| match &*t.kind(ty) {
            Type::Named(id, args) => {
                let decl = t.decl(*id);
                let name = (decl.module.to_string(), decl.name.to_string());
                Some((name, args.first().copied()))
            }
            _ => None,
        };
        let ((module, _), ok) = of(ty)?;
        if module != "std/results" {
            return None;
        }
        Some(ok.and_then(of).map(|x| x.0).unwrap_or_default())
    }

    /// What says why a literal is refused, for the error in its `Err`.
    fn message(&self, error: Value, failure: Option<FuncId>) -> String {
        if let Value::String(text) = &error {
            return text.to_string();
        }
        let shown = failure.and_then(|x| self.call(x, vec![error.clone()]).ok());
        if let Some(Value::String(text)) = shown {
            return text.to_string();
        }
        let row = self.run.as_ref().and_then(|x| x.row(error).ok());
        row.unwrap_or_default()
    }

    /// Why the program never formats in the locale `tag`, when it does not.
    fn not_carried(&self, tag: &str) -> Option<String> {
        let listed = self.setting.manifest?.carried_locales()?;
        let above = nomi_locale::locale_fallbacks(crate::std::locale_data(), tag);
        if tag == "und" || above.iter().any(|x| listed.contains(x)) {
            return None;
        }
        let listed: Vec<String> = listed.iter().map(|x| format!("`{x}`")).collect();
        Some(format!(
            "`{tag}` is not one of this program's locales ({} in nomi.toml's [i18n]): add it \
             there, or format in one of them",
            listed.join(", ")
        ))
    }

    /// What the check of a literal whose type has one answers for its texts.
    fn checked_literal(
        &self,
        file: FileId,
        of: &body::Literal,
        answer: Result<Value, Unvalued>,
        failure: Option<FuncId>,
        refused: &mut HashSet<DeclId>,
    ) -> Option<Report> {
        let text = &self.world.sources[file].text;
        let is_tagged = !position::starts_quoted(text, of.whole.start);
        let label = match is_tagged {
            true => format!("typed literal {}", label(of, false)),
            false => format!("`{}` literal {}", tag(of), label(of, true)),
        };
        let told = |at: Pos, code, message, hint| {
            Some(self.report((file, at, Pos::default()), code, message, hint))
        };
        let at = |at: Pos, message| told(at, INVALID, message, None);
        let start = pos(of.whole.start);
        let not_run = |why: String| {
            let (_, name) = self.check_of(file, of)?;
            at(start, format!("{label} cannot be checked: {name} {why}"))
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(Unvalued::Lacks(_)) => return None,
            Err(Unvalued::Failed(why)) => return not_run(format!("failed: {why}")),
            Err(Unvalued::OverSteps) => {
                return not_run(format!("did not finish within {SAID_STEPS}"));
            }
            Err(Unvalued::Barred(what)) => {
                let (decl, name) = self.check_of(file, of)?;
                // It is wrong of the check, so one literal says it.
                if !refused.insert(decl) {
                    return None;
                }
                const WHEN: &str = "a checked literal's check runs when the program is checked";
                let why = match what.by {
                    By::Effects => format!("; {WHEN}"),
                    By::AppFields => format!(": {WITHOUT_APP}"),
                    By::Cost => format!("; {WHEN}, and must be bounded"),
                    By::Seed => format!("; {WHEN}, and must give the same answer in every run"),
                };
                let message = format!("{name} {}{why}", what.says());
                let place = {
                    let p = self.world.program.borrow();
                    let own = p.decls[decl].file == file;
                    if own {
                        p.decls[decl].pos
                    } else {
                        start
                    }
                };
                let (code, hint) = what.told(INVALID, Some(PURE_CHECK.into()));
                return told(place, code, message, hint);
            }
        };
        let (variant, error) = held(&answer)?;
        let error = error.filter(|_| variant != "Ok")?;
        let place = position::of(text, of, is_tagged, &error);
        let why = self.message(error, failure);
        at(place, format!("{label} is invalid: {why}"))
    }

    /// The function that checks a literal, and its name.
    fn check_of(&self, file: FileId, of: &body::Literal) -> Option<(DeclId, String)> {
        let p: &Program = &self.world.program.borrow();
        let mut all = p.elaboration.tagged.iter();
        let (_, found) = all.find(|((in_file, node), _)| {
            let at = self.world.node((*in_file, *node));
            let at = at.map(|x| crate::syntax::place(x.head).pos);
            // A tagged one is at its quote, and one with no tag starts there.
            *in_file == file && at.is_some_and(|x| [of.at, of.whole.start].contains(&x))
        })?;
        let items = p.impls[found.by].items.iter();
        let mut items = items.map(|&x| (x, p.text(p.decls[x].name)));
        let (decl, name) = items.find(|x| ["check", "check_type"].contains(&x.1))?;
        Some((decl, format!("{}.{name}", tag(of))))
    }
}

fn pos(at: Point) -> Pos {
    Pos::new(at.line.max(0) as u32, at.col.max(0) as u32)
}

/// The text of a String, or of a `type` over one.
fn text_of(value: &Value) -> Option<String> {
    let record = value.as_record();
    let wrapped = record.filter(|x| x.desc().kind == RecordKind::Distinct);
    match wrapped.map_or(Some(value), |x| x.fields().first())? {
        Value::String(text) => Some(text.to_string()),
        _ => None,
    }
}

/// The literal as its function's name has it, which is one line.
fn shown(of: &body::Literal) -> &str {
    of.name.rsplit_once(" at ").map_or(&*of.name, |x| x.0)
}

fn tag(of: &body::Literal) -> &str {
    let shown = shown(of);
    let quote = shown.find(['"', '`']).unwrap_or(shown.len());
    &shown[..quote]
}

/// The literal as an error names it: its text, or its quotes when that is
/// long. `bare` leaves out its tag.
fn label(of: &body::Literal, bare: bool) -> String {
    let (tag, text) = shown(of).split_at(tag(of).len());
    let tag = if bare { "" } else { tag };
    if tag.len() + text.len() <= 60 {
        return format!("{tag}{text}");
    }
    let elided = match text {
        x if x.starts_with("\"\"\"") => "\"\"\"…\"\"\"",
        x if x.starts_with('"') => "\"…\"",
        _ => "`…`",
    };
    format!("{tag}{elided}")
}
