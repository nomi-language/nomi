//! The packages that the site links: a block whose `nomi.toml` names one below
//! [`DIR`] gets the files of it, and of those it needs, there
//! (internal/tourpackages).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use nomi_compile::std::locale_data;
use nomi_project::{Manifest, Settings};
use nomi_syntax::ast::{ImportStmt, NodeKind};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;
use nomi_syntax::token::Pos;

use crate::block::clean;

/// Each package by its name, with its files.
type Files = &'static [(&'static str, &'static [u8])];
const PACKAGES: &[(&str, Files)] = &include!(concat!(env!("OUT_DIR"), "/packages.rs"));

pub const DIR: &str = "tour_packages";

const MANIFEST: &str = "nomi.toml";

/// The packages a manifest names, with the directory it gives of each, or
/// none when it is not read.
fn dependencies(path: &str, text: &[u8]) -> Vec<(String, String)> {
    let settings = Settings::of_command(locale_data);
    let text = String::from_utf8_lossy(text);
    let manifest = Manifest::parse(Path::new(path), &text, &settings);
    let all = manifest.map_or(Vec::new(), |x| x.dependencies);
    all.into_iter().map(|x| (x.name, x.dir)).collect()
}

/// Adds to `files`, a block's, those of each package that it names, or says
/// which that it imports it does not name.
pub fn attach(files: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let mut named = BTreeSet::new();
    let mut work = Vec::new();
    for (path, text) in files.iter() {
        let (dir, base) = path.rsplit_once('/').unwrap_or(("", path));
        if base != MANIFEST {
            continue;
        }
        for (name, below) in dependencies(path, text) {
            named.insert(name);
            if below.is_empty() {
                continue;
            }
            let at = clean(&format!("{dir}/{below}"));
            let at = at.trim_start_matches('/');
            let is_held = files.keys().any(|x| x.starts_with(&format!("{at}/")));
            let of_site = at.strip_prefix(DIR).and_then(|x| x.strip_prefix('/'));
            work.extend(of_site.filter(|_| !is_held).map(str::to_string));
        }
    }
    let is_unnamed = |x: &&str| !named.contains(*x) && importer(files, x).is_some();
    let unnamed: Vec<&str> = PACKAGES.iter().map(|x| x.0).filter(is_unnamed).collect();
    if let Some(why) = refused(files, &unnamed) {
        return Err(why);
    }
    while let Some(name) = work.pop() {
        let Some((_, all)) = PACKAGES.iter().find(|x| x.0 == name) else {
            continue;
        };
        for (path, data) in *all {
            if *path == MANIFEST {
                let needs = dependencies(path, data);
                work.extend(needs.into_iter().map(|x| x.0));
            }
            files.insert(format!("{DIR}/{name}/{path}"), data.to_vec());
        }
    }
    Ok(())
}

/// Where a file of the block first imports the package `name`.
fn importer(files: &BTreeMap<String, Vec<u8>>, name: &str) -> Option<String> {
    let nomi = files.iter().filter(|x| x.0.ends_with(".nomi"));
    { nomi }.find_map(|(path, text)| {
        let pos = import_of(&String::from_utf8_lossy(text), name)?;
        Some(format!("{path}:{}:{}", pos.line, pos.col))
    })
}

fn import_of(text: &str, name: &str) -> Option<Pos> {
    if !text.contains(name) {
        return None;
    }
    let nodes = parse_resilient(&lex(text.as_bytes())).nodes;
    let at = |import: &ImportStmt| match &import.module_path.first()?.kind {
        NodeKind::Ident(x) if &*x.name == name => Some(import.module_path.first()?.pos()),
        _ => None,
    };
    nodes.iter().find_map(|x| match &x.kind {
        NodeKind::ImportStmt(x) => at(x),
        NodeKind::ImportBlock(x) => x.entries.iter().find_map(|x| at(&x.kind)),
        _ => None,
    })
}

/// What is said of a block that imports the packages `unnamed`.
fn refused(files: &BTreeMap<String, Vec<u8>>, unnamed: &[&str]) -> Option<String> {
    let at = importer(files, unnamed.first()?)?;
    let mut out = String::new();
    for name in unnamed {
        let at = importer(files, name)?;
        out += &format!(
            "{at}: no {MANIFEST} of this example names the package {name} in its [dependencies]\n"
        );
    }
    out += &format!("{at}: help: ");
    out += &match files.get(MANIFEST) {
        None => format!("add a {MANIFEST} that names it, a section `// FILE: {MANIFEST}` holding:\n[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n"),
        Some(text) if has_dependencies(text) => {
            format!("add to the [dependencies] of {MANIFEST}:\n")
        }
        Some(_) => format!("add to {MANIFEST}:\n[dependencies]\n"),
    };
    let entries = unnamed
        .iter()
        .map(|x| format!("{x} = {{ dir = \"{DIR}/{x}\" }}"));
    Some(out + &entries.collect::<Vec<_>>().join("\n"))
}

/// Whether a manifest has the table.
pub fn has_dependencies(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text);
    let header = |x: &str| x.split('#').next().map(|x| x.replace([' ', '\t'], ""));
    { text.lines() }.any(|x| header(x).as_deref() == Some("[dependencies]"))
}

/// The names of the packages that the project of a file depends on.
pub fn named(file: &Path) -> Vec<String> {
    let settings = Settings::of_command(locale_data);
    nomi_lsp::links::packages(file, Some(Path::new(crate::block::ROOT)), &settings)
}
