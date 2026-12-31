//! The files of a runnable block, from its source with its `// FILE:` markers
//! (internal/virtualproject and vmhost/marked.go).
//!
//! They are written below [`ROOT`], and a block is then a project like any
//! other. A block names packages when a `nomi.toml` of it is below its root or
//! has a `[dependencies]` table. Only there is a path that leaves the block, or
//! that two sections have, an error.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use nomi_compile::cases::declares;
use nomi_crypto::base64::{decode, STANDARD};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_all;

use crate::packages;

/// Where the block is while it is compiled. It is the working directory, so
/// what is said of a file names it as the block does.
pub const ROOT: &str = "/tour";

/// The name of the one file of a source with no markers.
pub const ALONE: &str = "main.nomi";

pub struct Block {
    pub files: BTreeMap<String, Vec<u8>>,
    /// The directory of the project it runs, or "" for the block's own root.
    pub dir: String,
    /// The Nomi file that the program starts in.
    pub entry: String,
    /// The other files whose tests a run of the block runs.
    pub tests: Vec<String>,
    /// Why it does not run, though an editor reads its files: a package that
    /// it does not name.
    pub refused: Option<String>,
}

/// A section: the path of its marker, whether that says base64, and its text.
pub struct Section<'s> {
    pub name: &'s str,
    is_base64: bool,
    pub text: &'s str,
}

/// The path that a line marks, and whether what follows is base64.
pub fn marker(line: &str) -> Option<(&str, bool)> {
    let rest = line.trim().strip_prefix("//")?.trim_start();
    let rest = rest.strip_prefix("FILE:")?.trim_start();
    let (name, is_base64) = match rest.strip_suffix("(base64)") {
        Some(name) if name.ends_with(char::is_whitespace) => (name.trim_end(), true),
        _ => (rest, false),
    };
    let is_path = |c: char| c.is_ascii_alphanumeric() || "_.-/".contains(c);
    let (stem, extension) = name.rsplit_once('.')?;
    let is_name = !stem.is_empty() && !extension.is_empty() && name.chars().all(is_path);
    let is_plain = extension.chars().all(|c| c.is_ascii_alphanumeric());
    (is_name && is_plain).then_some((name, is_base64))
}

/// The sections of a source. What is before the first marker is in none.
pub fn sections(source: &str) -> Vec<Section<'_>> {
    let mut out: Vec<Section> = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let start = at;
        at += line.len();
        match (marker(line), out.last_mut()) {
            (Some((name, is_base64)), _) => out.push(Section {
                name,
                is_base64,
                text: &source[at..at],
            }),
            (None, Some(last)) => {
                last.text = &source[start - last.text.len()..at];
            }
            (None, None) => {}
        }
    }
    out
}

/// `path` without what `.` and `..` take away (Go's `path.Clean`).
pub fn clean(path: &str) -> String {
    let is_absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|x| *x != "..") => {
                parts.pop();
            }
            ".." if is_absolute => {}
            _ => parts.push(part),
        }
    }
    let root = if is_absolute { "/" } else { "" };
    root.to_string() + &parts.join("/")
}

pub fn is_nomi(path: &str) -> bool {
    path.ends_with(".nomi")
}

/// The directory a path is in, "" for the block's root.
fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |x| x.0)
}

fn is_manifest(path: &str) -> bool {
    path == "nomi.toml" || path.ends_with("/nomi.toml")
}

/// Whether `text` has a `fn main` at the start of a line.
fn has_main(text: &[u8]) -> bool {
    let is_main = |line: &str| {
        let rest = line.strip_prefix("fn").map(str::trim_start);
        let rest = rest.filter(|x| x.len() < line.len() - 2);
        let after = rest.and_then(|x| x.strip_prefix("main"));
        let is_more = |c: char| c.is_ascii_alphanumeric() || c == '_';
        after.is_some_and(|x| !x.starts_with(is_more))
    };
    String::from_utf8_lossy(text).lines().any(is_main)
}

/// Whether a Nomi file declares tests, or does not parse, which a run is to
/// say.
fn is_tested(text: &[u8]) -> bool {
    parse_all(&lex(text)).map_or(true, |x| declares(&x))
}

/// A data file's text: with one line break at its end, whatever blank lines
/// set its section off.
fn data_text(section: &Section) -> Result<Vec<u8>, String> {
    let name = section.name;
    if !section.is_base64 {
        let text = section.text.trim_end_matches('\n');
        let end = if text.is_empty() { "" } else { "\n" };
        return Ok([text, end].concat().into_bytes());
    }
    if is_nomi(name) || name.ends_with(".toml") {
        return Err(format!(
            "// FILE: {name} is marked (base64), and a Nomi file or a .toml file is text"
        ));
    }
    decode(STANDARD, section.text.trim().as_bytes()).map_err(|at| {
        format!("// FILE: {name} is marked (base64), and its section is not base64: illegal base64 data at input byte {at}")
    })
}

impl Block {
    /// The block of `source`, with the packages it names.
    pub fn read(source: &str) -> Result<Block, String> {
        let sections = sections(source);
        if sections.is_empty() {
            let mut files = BTreeMap::from([(ALONE.to_string(), source.into())]);
            let refused = packages::attach(&mut files).err();
            return Ok(Block {
                refused,
                files,
                dir: String::new(),
                entry: ALONE.to_string(),
                tests: Vec::new(),
            });
        }
        let names_packages = |x: &Section| {
            let name = clean(x.name);
            let has_table = || packages::has_dependencies(x.text.as_bytes());
            is_manifest(&name) && (name.contains('/') || has_table())
        };
        let is_project = sections.iter().any(names_packages);
        let mut files = BTreeMap::new();
        for section in &sections {
            let name = section.name;
            let path = clean(name);
            let data = data_text(section)?;
            if is_project {
                if path.starts_with('/') || path == ".." || path.starts_with("../") {
                    return Err(format!("// FILE: {name} is outside the project"));
                }
                if files.contains_key(&path) {
                    return Err(format!("// FILE: {name} is marked twice"));
                }
            }
            let is_whole = !is_project && (is_nomi(name) || name.ends_with(".toml"));
            files.insert(path, if is_whole { section.text.into() } else { data });
        }
        let order: Vec<String> = sections.iter().map(|x| clean(x.name)).collect();
        let dir = match is_project {
            true => project_dir(&files, &order)?,
            false => String::new(),
        };
        let is_own = |path: &str| is_nomi(path) && is_own(&files, &dir, path);
        let own: Vec<&String> = order.iter().filter(|x| is_own(x)).collect();
        let starts = |x: &&String| is_own(x) && has_main(&files[*x]);
        let first_tested = || { own.iter().copied() }.find(|x| is_tested(&files[*x]));
        let entry = { files.keys() }.find(starts).or_else(first_tested);
        let entry = match entry.or(own.first().copied()) {
            Some(entry) => entry.clone(),
            None if !dir.is_empty() => {
                return Err(format!("no Nomi file is in the block's project {dir}/"));
            }
            None => return Err("no Nomi file is in the block's root package".to_string()),
        };
        let others = own
            .iter()
            .filter(|x| ***x != entry && is_tested(&files[**x]));
        let tests = others.map(|x| x.to_string()).collect();
        let refused = packages::attach(&mut files).err();
        Ok(Block {
            refused,
            files,
            dir,
            entry,
            tests,
        })
    }

    /// The files that a run of its program finds.
    pub fn data(&self) -> BTreeMap<String, Vec<u8>> {
        let manifest = match &*self.dir {
            "" => "nomi.toml".to_string(),
            dir => format!("{dir}/nomi.toml"),
        };
        let is_data = |x: &(&String, &Vec<u8>)| !is_nomi(x.0) && *x.0 != manifest;
        let all = self.files.iter().filter(is_data);
        all.map(|(path, data)| (path.clone(), data.clone()))
            .collect()
    }

    /// Whether the file `path` is in the package it runs, not in another one
    /// below that or beside it.
    pub fn is_own(&self, path: &str) -> bool {
        is_own(&self.files, &self.dir, path)
    }

    /// Writes its files below `root`, and takes away what else is there.
    pub fn write(&self, root: &Path) -> io::Result<()> {
        remove_others(root, root, &self.files)?;
        for (path, data) in &self.files {
            let path = root.join(path);
            if fs::read(&path).is_ok_and(|x| x == *data) {
                continue;
            }
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(&path, data)?;
        }
        Ok(())
    }
}

/// Whether `path` is in the package at `dir`, and in none below it.
fn is_own(files: &BTreeMap<String, Vec<u8>>, dir: &str, path: &str) -> bool {
    let is_in = |dir: &str| dir.is_empty() || path.starts_with(&format!("{dir}/"));
    let manifests = files.keys().filter(|x| is_manifest(x)).map(|x| dir_of(x));
    is_in(dir) && !{ manifests }.any(|x| x.len() > dir.len() && is_in(x))
}

/// `source` with the text of each section that `files` has in the place of its
/// own. A blank line stays before the next marker.
pub fn with_sections(source: &str, files: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut is_replaced = false;
    for line in source.split_inclusive('\n') {
        let Some((name, _)) = marker(line) else {
            if !is_replaced {
                out += line;
            }
            continue;
        };
        if is_replaced {
            out += "\n";
        }
        out += line;
        let text = files.get(&clean(name));
        is_replaced = text.is_some();
        if let Some(text) = text {
            out += text;
            if !text.ends_with('\n') {
                out += "\n";
            }
        }
    }
    out
}

fn remove_others(root: &Path, dir: &Path, kept: &BTreeMap<String, Vec<u8>>) -> io::Result<()> {
    let Ok(entries) = fs::read_dir(dir) else {
        return fs::create_dir_all(dir);
    };
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            remove_others(root, &path, kept)?;
            // One that still has files stays.
            let _ = fs::remove_dir(&path);
            continue;
        }
        let name = path.strip_prefix(root).unwrap_or(&path);
        if !kept.contains_key(&*name.to_string_lossy()) {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// The directory of the project that a block of several runs, the first
/// section's, or "" for one project.
fn project_dir(files: &BTreeMap<String, Vec<u8>>, order: &[String]) -> Result<String, String> {
    if files.contains_key("nomi.toml") {
        return Ok(String::new());
    }
    let is_top = |x: &&String| is_manifest(x) && x.matches('/').count() == 1;
    if files.keys().filter(is_top).count() < 2 {
        return Ok(String::new());
    }
    if let Some(name) = order.iter().find(|x| !x.contains('/')) {
        return Err(format!("// FILE: {name} is in none of the block's projects: in a block of several projects, each file is in a top-level directory"));
    }
    let first = order.first().and_then(|x| x.split('/').next());
    Ok(first.unwrap_or_default().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "\
// FILE: main.nomi
fn main()
end

// FILE: notes.txt
one

// FILE: main_test.nomi
test \"yes\"
    assert True
end
";

    #[test]
    fn a_block_has_the_files_of_its_markers() {
        let block = Block::read(TWO).unwrap();
        assert_eq!(block.entry, "main.nomi");
        assert_eq!(block.tests, ["main_test.nomi"]);
        let data = block.data();
        assert_eq!(data["notes.txt"], b"one\n");
        assert_eq!(data.len(), 1);
    }

    #[test]
    fn a_section_that_a_tool_wrote_takes_the_place_of_its_own() {
        let wrote = BTreeMap::from([("notes.txt".to_string(), "two".to_string())]);
        assert_eq!(with_sections(TWO, &wrote), TWO.replace("one", "two"));
    }

    #[test]
    fn a_nomi_file_in_base64_is_refused() {
        let why = Block::read("// FILE: main.nomi (base64)\nAAAA\n").err();
        assert!(why.is_some_and(|x| x.contains("a Nomi file or a .toml file is text")));
    }
}
