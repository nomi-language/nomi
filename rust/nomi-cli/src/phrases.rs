//! `nomi phrases`: what a translator does to a catalog (cmd/nomi/phrases_cmd.go).

use std::path::Path;

use nomi_compile::command::{say, Ended};
use nomi_compile::std::locale_data;
use nomi_host::words;
use nomi_phrase::set_source;
use nomi_project::files::{joined, nomi_files_but, package_above};
use nomi_project::{Manifest, Settings};
use nomi_syntax::ast::NodeKind;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;
use nomi_vm::Standard;

pub const USAGE: &str = "usage: nomi phrases accept <locale> <phrase>

accept marks a locale's translation of a phrase current: it records the
phrase's text as it is now as the source the translation was made from.
Run it once the translation says what the current text says. <phrase> is
the name of a `phrase` declaration, or path/to/file:name when two
files of the package declare one of that name.";

pub fn phrases(args: &[String]) -> Ended {
    let [command, locale, phrase] = args else {
        return Err(USAGE.to_string());
    };
    if command != "accept" {
        return Err(USAGE.to_string());
    }
    let here = std::env::current_dir().map_err(|why| why.to_string())?;
    say(Standard::Output, &accept(&here, locale, phrase)?);
    Ok(0)
}

/// Writes the text that `phrase` has now as the source of its translation in
/// `locale`, in the package that `here` is in, and answers what it did.
fn accept(here: &Path, locale: &str, phrase: &str) -> Result<String, String> {
    let none = || {
        let here = here.display();
        format!("{here} is in no package: there is no nomi.toml above it")
    };
    let root = package_above(here).ok_or_else(none)?;
    let manifest = Manifest::load(root, &Settings::of_command(locale_data));
    let manifest = manifest.map_err(|why| why.to_string())?.ok_or_else(none)?;
    let whole = manifest.locales.iter().flatten();
    let mut locales = whole.chain(&manifest.partial_locales);
    if !locales.any(|x| x == locale) {
        return Err(format!("[i18n] lists no locale {locale}"));
    }
    let (file, name) = match phrase.split_once(':') {
        Some((file, name)) if !name.is_empty() => (file, name),
        _ => ("", phrase),
    };
    let catalogs = joined(root, &manifest.catalogs);
    let found = declared(root, &catalogs, file, name)?;
    let (key, body) = match &found[..] {
        [] => return Err(format!("no file of the package declares `phrase {name}`")),
        [one] => one,
        [first, ..] => {
            let mut files: Vec<_> = found.iter().map(|x| format!("{}.nomi", x.0)).collect();
            files.sort();
            let (files, first) = (files.join(" and "), &first.0);
            return Err(format!(
                "`phrase {name}` is declared in {files}; name one as {first}:{name}"
            ));
        }
    };
    let Some(body) = body else {
        return Err(format!(
            "`phrase {name}` has no text to accept a translation of"
        ));
    };
    let path = joined(&catalogs, &format!("{locale}/{key}.toml"));
    let shown = path.display();
    let failed = |why: std::io::Error| format!("open {shown}: {}", words(&why));
    let text = std::fs::read_to_string(&path).map_err(failed)?;
    let text = set_source(&text, name, body).map_err(|why| format!("{shown}: {why}"))?;
    std::fs::write(&path, text).map_err(failed)?;
    let below = path.strip_prefix(root).unwrap_or(&path).display();
    Ok(format!(
        "{below}: the {locale} translation of `{name}` is current"
    ))
}

/// Each declaration of the phrase `name` in the package at `root`, or in its
/// `file` alone when that is not empty: the file's path with no `.nomi`, and
/// the phrase's text.
fn declared(
    root: &Path,
    catalogs: &Path,
    file: &str,
    name: &str,
) -> Result<Vec<(String, Option<String>)>, String> {
    let is_hidden = |x: &Path| {
        let name = x.file_name().unwrap_or_default();
        name.to_string_lossy().starts_with('.')
    };
    let skips = |x: &Path| x == catalogs || is_hidden(x);
    let files = nomi_files_but(root, &skips);
    let files = files.map_err(|(x, why)| format!("open {}: {}", x.display(), words(&why)))?;
    let file = file.strip_suffix(".nomi").unwrap_or(file);
    let mut out = Vec::new();
    for path in files {
        let key = path.strip_prefix(root).unwrap_or(&path).with_extension("");
        let key = key.to_string_lossy();
        if !file.is_empty() && key != file {
            continue;
        }
        let Ok(text) = std::fs::read(&path) else {
            continue;
        };
        for node in parse_resilient(&lex(&text)).nodes {
            if let NodeKind::KeywordDecl(x) = &node.kind {
                if &*x.keyword == "phrase" && &*x.name == name {
                    let body = x.body.as_ref().map(|x| x.kind.value.to_string());
                    out.push((key.to_string(), body));
                }
            }
        }
    }
    Ok(out)
}
