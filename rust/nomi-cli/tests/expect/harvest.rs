//! Programs that this repository holds with what each one prints:
//! `tests/harvest/<subject>/<file>.expect`, and `differ.txt` beside them.
//!
//! A record is one of any golden file ([`records`](crate::records)) with two
//! kinds of line more: `A` is the command that runs the program, and the `S`
//! lines are its files, each after a line with its path and how many bytes it
//! has. The file `<stdin>` is its standard input. `<dir>` in a file or in what
//! is printed is the directory that the program is written to and runs in.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::commands::{below, name_of};
use crate::records::Golden;
use crate::{Source, Sources};

/// The first lines of each file.
const HEAD: &str = "\
# Programs that tests of the Go compiler and engine ran, and what each prints.
# rust/nomi-cli/tests/expect checks and writes this file.
#
# C <test>@<hash> / A <command> / E <exit> / N <cases> / H <sha256 of T>
# S <a line of the program's files> / T <a line of what it prints>";

/// Every record below `dir`, each named by its file and its own name.
pub fn read(dir: &Path) -> Result<Golden, String> {
    let mut all = Golden {
        head: HEAD.to_string(),
        records: BTreeMap::new(),
    };
    for path in below(dir)? {
        let Some(file) = name_of(dir, &path) else {
            continue;
        };
        let Some(file) = file.strip_suffix(".expect") else {
            continue;
        };
        for (name, record) in Golden::read(&path)?.records {
            if record.program.is_none() {
                return Err(format!("{file}: {name} has no program"));
            }
            all.records.insert(format!("{file}/{name}"), record);
        }
    }
    Ok(all)
}

/// Writes `all`, and takes away a file that has no record left.
pub fn write(dir: &Path, all: Golden) -> Result<(), String> {
    let failed = |path: &Path, why: std::io::Error| format!("{}: {why}", path.display());
    let mut files = BTreeMap::new();
    for (name, record) in all.records {
        let (file, name) = name.rsplit_once('/').ok_or("a record is of no file")?;
        let golden = files.entry(file.to_string()).or_insert_with(|| Golden {
            head: HEAD.to_string(),
            records: BTreeMap::new(),
        });
        golden.records.insert(name.to_string(), record);
    }
    for path in below(dir)? {
        let name = name_of(dir, &path).unwrap_or_default();
        let is_kept = |file: &str| files.contains_key(file);
        if name.strip_suffix(".expect").is_some_and(|x| !is_kept(x)) {
            fs::remove_file(&path).map_err(|why| failed(&path, why))?;
        }
    }
    for (file, golden) in files {
        let path = dir.join(format!("{file}.expect"));
        let parent = path.parent().unwrap_or(dir);
        fs::create_dir_all(parent).map_err(|why| failed(parent, why))?;
        golden.write(&path)?;
    }
    Ok(())
}

pub fn sources(all: &Golden) -> Sources {
    let programs = all.records.iter();
    let named =
        programs.filter_map(|(x, y)| Some((x.clone(), Source::Program(y.program.clone()?))));
    named.collect()
}

/// `differ.txt`: a record and the reason it is there, with ` :: ` between.
///
/// A reason that starts with [`GO_IS_WRONG`] is of a record whose answer is the
/// right one, which the engine gives. Any other is of a record whose answer the
/// engine does not give yet.
pub struct Listed(BTreeMap<String, String>);

const GO_IS_WRONG: &str = "Go is wrong: ";

impl Listed {
    pub fn read(dir: &Path, all: &Golden) -> Result<Listed, String> {
        let path = dir.join("differ.txt");
        let text = fs::read_to_string(&path).map_err(|why| format!("differ.txt: {why}"))?;
        let mut listed = BTreeMap::new();
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, why) = line.split_once(" :: ").unwrap_or((line, ""));
            if why.is_empty() {
                return Err(format!("differ.txt: no reason: {line}"));
            }
            if !all.records.contains_key(name) {
                return Err(format!("differ.txt: there is no record {name}"));
            }
            if listed.insert(name.to_string(), why.to_string()).is_some() {
                return Err(format!("differ.txt: twice: {name}"));
            }
        }
        Ok(Listed(listed))
    }

    /// Why the engine does not give the answer that is recorded.
    pub fn is_behind(&self, name: &str) -> Option<&str> {
        let why = self.0.get(name)?;
        (!why.starts_with(GO_IS_WRONG)).then_some(why)
    }
}
