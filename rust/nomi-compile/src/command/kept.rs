//! The programs that a command finds nothing wrong with, kept so that no
//! command checks and lowers one again while it is the same (vmhost/cache.go).
//!
//! A program is read on every run. A record of the artifact cache is named by
//! all that was read ([`key`]) and by this build of the command, so a change to
//! a file, to a manifest or to a catalog, and a file that an import leads to for
//! the first time, each name another record. The record holds what the checker
//! asked of the packages' directories besides, for an `embed` or to see whose a
//! directory is, and it is good while each answer is the same.
//!
//! A program with an error, a warning or a part that is not lowered has no
//! record, so what is said of it is said on every run. The image is not kept: a
//! command that runs a program compiles it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_crypto::sha256;
use nomi_project::artifacts::{build, root, Record};
use nomi_project::cache::hex;
use nomi_project::files::nomi_files;

use crate::load::{Basis, Loaded, Question};

/// What was found of a program, each with what comes before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Found {
    /// It has a program for its tests, and a run warns of nothing.
    Tests,
    /// It passes `nomi check` with no warning. A hint is not one.
    Check,
}

/// A program that was read, and what is known of it.
pub struct Known {
    record: Record,
    /// Of what the record is named by.
    key: Vec<u8>,
    basis: Arc<Basis>,
    /// Or why nothing is known.
    was: Result<(Found, String), String>,
}

/// The directory of the records in the artifact cache.
const KIND: &str = "programs-rs";
/// The first line of a record, which says how the rest is written.
const HEAD: &str = "nomi-rs program 1";

/// Why a record that is not as this command writes one is of no use.
pub const UNREADABLE: &str = "the record cannot be read";

impl Known {
    /// What is known of the program that is `loaded`. None when nothing is to
    /// be kept of it.
    pub fn of(loaded: &Loaded) -> Option<Known> {
        root()?;
        let key = key(&build()?, loaded)?;
        let entry = &loaded.paths[&loaded.sources.entry?];
        let record = Record::of(KIND, &key, entry.display().to_string())?;
        let was = record.read().and_then(|x| read(&x));
        Some(Known {
            record,
            key: sha256(&key),
            basis: loaded.basis.clone(),
            was,
        })
    }

    /// The program's sum, when `found` is known of it.
    pub fn is(&self, found: Found) -> Option<String> {
        let sum = self.sum_of(found);
        self.record.log(&match &sum {
            Ok(_) => "hit".to_string(),
            Err(why) => format!("miss: {why}"),
        });
        sum.ok()
    }

    fn sum_of(&self, found: Found) -> Result<String, String> {
        match self.was.as_ref()? {
            (was, asked) if *was >= found => Ok(self.sum(asked)),
            // The record is of less.
            _ => Err("no record".to_string()),
        }
    }

    /// Keeps that `found` is so of the program, which is checked and lowered
    /// now. Answers its sum.
    pub fn keep(&self, found: Found) -> Option<String> {
        let asked = lines(&self.basis.asked.all())?;
        if self.sum_of(found).is_err() {
            self.record.store(written(found, &asked).as_bytes());
        }
        Some(self.sum(&asked))
    }

    /// A sum that no other program has, nor this one once what it embeds is
    /// other.
    fn sum(&self, asked: &str) -> String {
        hex(&sha256(&[&self.key[..], asked.as_bytes()].concat()))
    }
}

/// All that the program `loaded` was read from, for the build `build` of the
/// command. None when a path in it is not text.
fn key(build: &str, loaded: &Loaded) -> Option<Vec<u8>> {
    let mut key = Vec::new();
    // Each part has its length before it, so that none runs into the next.
    let mut add = |part: &str| {
        key.extend(format!("{} ", part.len()).bytes());
        key.extend(part.bytes());
    };
    add(HEAD);
    add(build);
    for package in &loaded.basis.packages {
        add(&format!("{package:?}"));
    }
    for (&file, path) in &loaded.paths {
        let source = &loaded.sources[file];
        add(path.to_str()?);
        add(&source.package);
        add(&source.module);
        add(&source.text);
        let package = loaded.sources.package(file);
        for locale in package.iter().flat_map(|x| &x.locales.listed) {
            if let Some(text) = loaded.sources.catalog_text(file, &locale.tag) {
                add(&locale.tag);
                add(text);
            }
        }
    }
    // The lists of effects can name any module of the package.
    let manifest = loaded.manifest.as_ref();
    if manifest.is_some_and(|x| x.effects.is_some()) {
        for file in nomi_files(&loaded.root, &[".git", "node_modules"]).ok()? {
            add(file.to_str()?);
        }
    }
    Some(key)
}

impl Found {
    const ALL: [Found; 2] = [Found::Tests, Found::Check];

    fn text(self) -> &'static str {
        match self {
            Found::Tests => "tests",
            Found::Check => "check",
        }
    }
}

impl Question {
    const ALL: [Question; 2] = [Question::Entries, Question::Stamp];

    fn text(self) -> &'static str {
        match self {
            Question::Entries => "entries",
            Question::Stamp => "stamp",
        }
    }
}

fn written(found: Found, asked: &str) -> String {
    format!("{HEAD}\n{}\n{asked}end\n", found.text())
}

/// Each question, with the sum of its answer, on a line. None when a path is
/// not one that a line can hold.
fn lines(asked: &[(Question, PathBuf, String)]) -> Option<String> {
    let mut out = String::new();
    for (of, path, sum) in asked {
        let path = path.to_str().filter(|x| !x.contains(['\n', '\r']))?;
        out.push_str(&format!("{} {sum} {path}\n", of.text()));
    }
    Some(out)
}

/// What [`written`] wrote, when the disk still answers as it did, or why it is
/// of no use.
fn read(record: &[u8]) -> Result<(Found, String), String> {
    let (found, asked) = parts(record).ok_or(UNREADABLE)?;
    for line in asked.lines() {
        let mut words = line.splitn(3, ' ');
        let (Some(of), Some(sum), Some(path)) = (words.next(), words.next(), words.next()) else {
            return Err(UNREADABLE.to_string());
        };
        let of = Question::ALL.into_iter().find(|x| x.text() == of);
        if of.ok_or(UNREADABLE)?.answer(Path::new(path)) != sum {
            return Err(format!("{path} changed"));
        }
    }
    Ok((found, asked.to_string()))
}

fn parts(record: &[u8]) -> Option<(Found, &str)> {
    let text = std::str::from_utf8(record).ok()?.strip_prefix(HEAD)?;
    let text = text.strip_prefix('\n')?.strip_suffix("end\n")?;
    let (found, asked) = text.split_once('\n')?;
    let found = Found::ALL.into_iter().find(|x| x.text() == found)?;
    Some((found, asked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::program;

    #[test]
    fn a_record_reads_as_it_was_written() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let ask = |of: Question, path: &str| {
            let path = here.join(path);
            let sum = of.answer(&path);
            (of, path, sum)
        };
        let mut all = vec![
            ask(Question::Entries, "src"),
            ask(Question::Entries, "no such directory"),
            ask(Question::Stamp, "Cargo.toml"),
        ];
        let asked = lines(&all).unwrap_or_default();
        let text = written(Found::Check, &asked);
        assert_eq!(read(text.as_bytes()), Ok((Found::Check, asked)));
        let of_tests = written(Found::Tests, "");
        let was = Ok((Found::Tests, String::new()));
        assert_eq!(read(of_tests.as_bytes()), was);
        // Cut short, of another form, or none.
        let unreadable = Err(UNREADABLE.to_string());
        assert_eq!(read(&text.as_bytes()[..text.len() - 5]), unreadable);
        let other = text.replace("program 1", "program 0");
        assert_eq!(read(other.as_bytes()), unreadable);
        assert_eq!(read(b""), unreadable);
        // The disk's answer is another.
        all[2].2 = all[0].2.clone();
        let text = written(Found::Check, &lines(&all).unwrap_or_default());
        let changed = format!("{} changed", all[2].1.display());
        assert_eq!(read(text.as_bytes()), Err(changed));
        // A path that a line cannot hold.
        all[0].1 = PathBuf::from("a\nb");
        assert_eq!(lines(&all), None);
    }

    #[test]
    fn another_build_of_the_command_has_its_own_records() -> Result<(), String> {
        let std = crate::std::shared().map_err(|_| "std does not parse")?;
        let file = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = file.join("../../tests/exercism/leap/leap_test.nomi");
        let read = || program(std, &file).map_err(|x| x.lines());
        let (one, two) = (read()?, read()?);
        let of_one = key("one", &one);
        assert!(of_one.is_some());
        assert_eq!(of_one, key("one", &two));
        assert_ne!(of_one, key("two", &one));
        Ok(())
    }
}
