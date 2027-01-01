//! What only the lowered program says, for an editor.
//!
//! It is of the program that starts in one file, which is any of a checked
//! program's: its tests, what it exports and what it makes public. The rest of
//! what was checked is no part of it.
//!
//! One image holds it all: the program, and after it each generic function,
//! held at what its type parameters are bound by. What is only of the program
//! reads the first part.

use std::collections::{BTreeMap, BTreeSet};

use nomi_build::program::image_with;
use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::render::Report;
use nomi_effects::{refused, Mark};
use nomi_project::files::slashed;
use nomi_project::Settings;
use nomi_syntax::ast::{Node, NodeKind};
use nomi_syntax::token::Pos;

use super::{report_in, Held};
use crate::command::{missing, Needs};
use crate::load::Loaded;
use crate::world::{Lines, World};
use crate::{cases, literals, Setting};

/// What an editor shows of a lowered program.
#[derive(Debug, Default)]
pub struct Lowered {
    /// What a check finds in what the checker lets through. One of a program
    /// that the checker refuses has none.
    pub reports: Vec<Report>,
    /// Each file is the path it was read from.
    pub marks: Vec<Mark>,
}

/// Lowers the program that starts in the entry of `loaded`, which `program`
/// is the check of. `loaded` can have more files than that reaches. None when
/// it cannot be lowered for what is wrong with it, or was stopped.
pub fn lowered(loaded: &Loaded, program: Program, settings: Settings) -> Option<Lowered> {
    let sources = &loaded.sources;
    let is_stopped = || sources.stop.as_ref().is_some_and(|x| x());
    let entry = sources.entry?;
    let own = loaded.reached(entry);
    let left_out = refused_lines(loaded, &program, &own)?;
    let is_right = left_out.is_empty();
    let paths = loaded.paths.iter();
    let names: BTreeMap<FileId, String> = paths.map(|x| (*x.0, slashed(x.1))).collect();
    let root = slashed(&loaded.root);
    let setting = Setting {
        names: &names,
        paths: &names,
        root: &root,
        manifest: loaded.manifest.as_deref(),
    };
    let held = Held::with(loaded, &names, settings).ok()?;
    let name = |file: FileId| super::name_of(sources, &names, file);
    let own = Some(own.into_iter().collect());
    let world = World::of_part(sources, program, &name, &root, own, left_out).ok()?;
    // A check asks of the public ones alone.
    let is_public = |file: FileId, pos| held.text.has(&name(file), pos);
    let mut functions = world.open(&is_public);
    let public = functions.len();
    functions.extend(world.open(&|file, pos| !is_public(file, pos)));
    functions.extend(world.implementations().ok()?);
    let mut made = image_with(&world, &functions).ok()?;
    if is_stopped() {
        return None;
    }
    let undetermined = held.undetermined(&world, &functions[..public], &made);
    let effects = held.program();
    let has_tests = cases::declares(&sources[entry].tree);
    let walks = effects.every_walk(&made.image, made.own.funcs, has_tests);
    let app_field = |x: &str| literals::app_field(&world.program.borrow(), x);
    let marks = effects.marks(&walks, &app_field);
    let mut reports = Vec::new();
    if is_right && !is_stopped() {
        let of_lists = match walks.split_last() {
            // The last is of what a check does not go through.
            Some((_, checked)) if effects.is_held() => refused(&effects, checked, &undetermined),
            _ => None,
        };
        drop(walks);
        made.literals.truncate(made.own.literals);
        made.gaps.truncate(made.own.gaps);
        let own = made.own.funcs;
        made.functions.retain(|x| (x.1 .0 as usize) < own);
        reports = literals::check(&world, &made, setting);
        let missing = missing(sources, &names, &made.image, &made.gaps, Needs::Whole);
        reports.extend(missing.into_iter().map(|x| x.error));
        let text = |path: &std::path::Path| {
            let file = loaded.paths.iter().find(|x| x.1 == path);
            file.map_or(String::new(), |x| sources[*x.0].text.to_string())
        };
        let of_lists = of_lists.into_iter().flat_map(|x| x.all);
        reports.extend(of_lists.map(|x| report_in(&x, &text)));
        reports.extend(literals::currency_hints(&world, setting));
    }
    (!is_stopped()).then_some(Lowered { reports, marks })
}

/// The lines of each declaration in `own` that the checker refuses. None when
/// an error is in none that the rest can do without: a function or a test.
fn refused_lines(loaded: &Loaded, program: &Program, own: &BTreeSet<FileId>) -> Option<Vec<Lines>> {
    let sources = &loaded.sources;
    if own.iter().any(|x| !sources[*x].errors.is_empty()) {
        return None;
    }
    let mut out = Vec::new();
    for error in program.diagnostics.iter().filter(|x| own.contains(&x.file)) {
        if error.catalog.is_some() {
            return None;
        }
        let lines = sources[error.file].tree.iter().find_map(|x| {
            let items = match &x.kind {
                NodeKind::ImplBlock(x) => &x.items,
                NodeKind::StructDef(x) => &x.items,
                NodeKind::EnumDef(x) => &x.items,
                NodeKind::TypeDef(x) => &x.items,
                NodeKind::ExternType(x) => &x.items,
                _ => return around(x, error.pos),
            };
            items.iter().find_map(|x| around(x, error.pos))
        })?;
        out.push((error.file, lines));
    }
    Some(out)
}

/// The lines of `node`, when it is a function or a test with `pos` in it.
fn around(node: &Node, pos: Pos) -> Option<std::ops::RangeInclusive<u32>> {
    let is_one = match &node.kind {
        NodeKind::FuncDef(_) | NodeKind::TestDecl(_) => true,
        // It stands for a function.
        NodeKind::KeywordDecl(x) => &*x.keyword == "phrase",
        _ => false,
    };
    let span = node.head.span;
    let is_in = span.is_known() && span.start <= pos && pos < span.end;
    (is_one && is_in).then_some(span.start.line..=span.end.line)
}
