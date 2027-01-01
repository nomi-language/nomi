//! Helix, which gets the queries, the source of the grammar and a block in its
//! `languages.toml`. Its own command `hx` builds the grammar.

use std::fs;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};

use nomi_project::files::joined;

use super::files::{below, GRAMMAR, HELIX};
use super::places::{self, marker, read_if_there, Found, HELIX_PARSER};
use super::plan::{command, failed, Plan, Planned};
use crate::system::{self, link_directory, ANYONE_LINKS};

/// The lines around what an install writes in `languages.toml`. It changes
/// nothing else in the file.
const BEGIN: &str = "# BEGIN NOMI HELIX SUPPORT";
const END: &str = "# END NOMI HELIX SUPPORT";

/// Where the queries are in [`HELIX`], in a directory for each language.
const QUERIES: &str = "runtime/queries";

struct Places {
    config: PathBuf,
    languages: PathBuf,
    queries: PathBuf,
    /// Where `hx --grammar build` writes the parser.
    grammars: PathBuf,
    /// The source of the grammar, with the marker.
    grammar: PathBuf,
}

fn places() -> Result<Places, String> {
    let config = places::helix()?;
    let grammars = joined(&config, "runtime/grammars");
    Ok(Places {
        languages: config.join("languages.toml"),
        queries: joined(&config, QUERIES),
        grammar: joined(&grammars, "sources/nomi"),
        grammars,
        config,
    })
}

pub fn find() -> Result<Found, String> {
    let at = places()?;
    let holds = marker(&at.grammar);
    let dir = at.config;
    Ok(Found { dir, holds })
}

pub fn install(plan: &mut Plan) -> Planned {
    let at = places()?;
    let of_file = |why: String| format!("{}: {why}", at.languages.display());
    let languages = read_if_there(&at.languages)?;
    let languages = with_block(&languages, &at.grammar).map_err(of_file)?;
    remove_own(plan, &at);
    plan.write_all(below(HELIX, QUERIES), &at.queries);
    plan.write_all(below(GRAMMAR, "src"), &at.grammar.join("src"));
    plan.mark(&at.grammar);
    plan.write(at.languages.clone(), languages.into_bytes());
    let Some(hx) = system::command("hx") else {
        plan.undone = Some(
            "hx is not on PATH, so Nomi's grammar is not built; the rest is installed.\nInstall \
             Helix, then run `nomi editor install helix` again."
                .to_string(),
        );
        return Ok(());
    };
    build(plan, hx.clone(), at);
    plan.run(hx, ["--health", "nomi"].map(String::from).to_vec());
    Ok(())
}

/// Removes the queries and the source of the grammar.
fn remove_own(plan: &mut Plan, at: &Places) {
    let mut languages: Vec<&str> = below(HELIX, QUERIES)
        .filter_map(|x| Some(x.0.split_once('/')?.0))
        .collect();
    languages.dedup();
    for language in languages {
        plan.remove_if_there(at.queries.join(language));
    }
    plan.remove_if_there(at.grammar.clone());
}

/// Has `hx` build Nomi's grammar alone. With the user's configuration it would
/// build every grammar that Helix knows, and fail when one does. So it gets
/// one of its own, whose `use-grammars` names Nomi and whose directories are
/// links to the user's, where the parser lands.
///
/// Helix reads no `XDG_CONFIG_HOME` on Windows, and not every user can make a
/// link there, so there it does build every grammar.
fn build(plan: &mut Plan, hx: PathBuf, at: Places) {
    let args = ["--grammar", "build"].map(String::from);
    if !ANYONE_LINKS {
        return plan.run(hx, args.to_vec());
    }
    let shown = "hx --grammar build, building only Nomi's grammar".to_string();
    plan.run_as(shown, move || build_alone(&hx, &args, &at));
}

fn build_alone(hx: &Path, args: &[String], at: &Places) -> Planned {
    let dir = std::env::temp_dir().join(format!("nomi-helix-{}", std::process::id()));
    fs::create_dir(&dir).map_err(|x| failed("mkdir", &dir, &x))?;
    let built = configure(&dir, at).and_then(|()| command(hx, args, Some(&dir)));
    // What is left is in the system's directory for such files.
    _ = fs::remove_dir_all(&dir);
    built
}

fn configure(dir: &Path, at: &Places) -> Planned {
    let runtime = dir.join("helix/runtime");
    fs::create_dir_all(&runtime).map_err(|x| failed("mkdir", &runtime, &x))?;
    for (to, name) in [(&at.grammars, "grammars"), (&at.queries, "queries")] {
        let link = runtime.join(name);
        link_directory(to, &link).map_err(|x| failed("symlink", &link, &x))?;
    }
    let languages = read_if_there(&at.languages)?;
    let other = |x: &&str| {
        let rest = x
            .trim_start_matches([' ', '\t'])
            .strip_prefix("use-grammars");
        !rest.is_some_and(|x| x.trim_start_matches([' ', '\t']).starts_with('='))
    };
    let languages: String = languages.split_inclusive('\n').filter(other).collect();
    let languages = format!("use-grammars = {{ only = [\"nomi\"] }}\n\n{languages}");
    let path = dir.join("helix/languages.toml");
    fs::write(&path, languages).map_err(|x| failed("open", &path, &x))
}

pub fn uninstall(plan: &mut Plan) -> Planned {
    let at = places()?;
    plan.nothing = format!("Helix has no Nomi support in {}", at.config.display());
    remove_own(plan, &at);
    plan.remove_if_there(at.grammars.join(HELIX_PARSER));
    let languages = read_if_there(&at.languages)?;
    let without = without_block(&languages);
    let without = without.map_err(|why| format!("{}: {why}", at.languages.display()))?;
    if let Some(without) = without {
        plan.write(at.languages, without.into_bytes());
    }
    Ok(())
}

/// `text` with the block in the place of the one it has, or at its end after a
/// blank line.
fn with_block(text: &str, grammar: &Path) -> Result<String, String> {
    let block = format!("{BEGIN}\n{}{END}\n", entry(grammar)?);
    Ok(match (find_block(text)?, text) {
        (Some((start, end)), _) => format!("{}{block}{}", &text[..start], &text[end..]),
        (None, "") => block,
        (None, _) if text.ends_with('\n') => format!("{text}\n{block}"),
        (None, _) => format!("{text}\n\n{block}"),
    })
}

/// `text` without the block and the blank line before it, or None when it has
/// none.
fn without_block(text: &str) -> Result<Option<String>, String> {
    let found = find_block(text)?;
    Ok(found.map(|(start, end)| {
        let before = &text[..start];
        let before = match before.ends_with("\n\n") {
            true => &before[..start - 1],
            false => before,
        };
        format!("{before}{}", &text[end..])
    }))
}

/// Where the block starts and ends in `text`, with the end of its last line.
fn find_block(text: &str) -> Result<Option<(usize, usize)>, String> {
    let begin = line_at(text, BEGIN, 0);
    let end = line_at(text, END, begin.unwrap_or(0));
    match (begin, end) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(format!(
            "it has a `{END}` line and no `{BEGIN}` line before it; fix the block by hand"
        )),
        (Some(_), None) => Err(format!(
            "it has a `{BEGIN}` line and no `{END}` line after it; fix the block by hand"
        )),
        (Some(begin), Some(end)) => {
            let after = text[end..].find('\n').map_or(text.len(), |x| end + x + 1);
            Ok(Some((begin, after)))
        }
    }
}

/// Where the first line from `from` on is that has `marker` and no more but
/// spaces after it.
fn line_at(text: &str, marker: &str, from: usize) -> Option<usize> {
    let mut at = from;
    text[from..].split_inclusive('\n').find_map(|line| {
        let start = at;
        at += line.len();
        let rest = line.strip_prefix(marker)?;
        rest.trim_end_matches([' ', '\t', '\r', '\n'])
            .is_empty()
            .then_some(start)
    })
}

/// What the block has: the entries of `editors/helix/languages.toml`, with the
/// grammar's source the copy at `grammar`.
fn entry(grammar: &Path) -> Result<String, String> {
    let own = HELIX.iter().find(|x| x.path == "languages.toml");
    let text = String::from_utf8_lossy(own.map_or(&[][..], |x| x.held));
    let path = grammar.display().to_string();
    let path = path.replace(MAIN_SEPARATOR, "/");
    let path = path.replace('\\', "\\\\").replace('"', "\\\"");
    let source = format!("source = {{ path = \"{path}\" }}");
    let is_source = |x: &str| x.starts_with("source = { ");
    if !text.lines().any(is_source) {
        let why = "editors/helix/languages.toml has no `source = { ` line for the grammar";
        return Err(why.to_string());
    }
    let lines = text.trim().lines();
    let lines = lines.map(|x| if is_source(x) { &source } else { x });
    Ok(lines.fold(String::new(), |out, x| out + x + "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_comes_and_goes() {
        let grammar = Path::new("/a/\"b\"/nomi");
        let block = with_block("", grammar).unwrap();
        assert!(block.starts_with(BEGIN) && block.ends_with(&format!("{END}\n")));
        assert!(block.contains("source = { path = \"/a/\\\"b\\\"/nomi\" }\n"));
        for text in ["", "a = 1\n", "a = 1\n\nb = 2\n"] {
            let with = with_block(text, grammar).unwrap();
            assert_eq!(with_block(&with, grammar), Ok(with.clone()), "{text:?}");
            let without = without_block(&with).unwrap();
            assert_eq!(without.as_deref(), Some(text), "{text:?}");
            assert_eq!(without_block(text), Ok(None), "{text:?}");
        }
        // A line with more in it is no marker.
        assert_eq!(find_block(&format!("{BEGIN} x\n # {END}\n")), Ok(None));
        for half in [BEGIN, END] {
            assert!(with_block(half, grammar).is_err(), "{half}");
        }
    }
}
