//! The golden files that hold what a program prints, checked and written:
//! each program of theirs is compiled from its source and run, and its record
//! is held to the committed one byte for byte.
//!
//! | File in `testdata/expectations/` | A record for |
//! |---|---|
//! | `corpus.expect` | each Nomi file below `tests/`, by its path |
//! | `stdlib.expect` | each module of std with tests, by its name |
//! | `failure.expect` | each fixture that fails on purpose, by its path |
//! | `tour.expect` | each block that a tour page runs, as `page:L<line>` |
//! | `reference.expect` | each page of std's reference with an editor, by its module |
//!
//! The first three are what `nomi run` and `nomi test` print, so [`commands`]
//! runs the command. A block of the tour runs in memory, and [`tour`] runs it, as
//! [`reference`] does the editors of a page. [`records`] reads and writes the
//! files.
//!
//! `pages` is a directory too, the tour's pages: each page is a record, and has
//! what its blocks show in comments of its own, which [`pages`] holds to the
//! blocks. [`bundle`] holds the module that the site loads to the same blocks.
//!
//! `harvest` is a directory of them, `tests/harvest` beside this one, for the
//! programs that only the tests of the Go compiler and engine had. Its records
//! hold their programs, and [`harvest`] reads and writes it. Its `differ.txt`
//! lists the records that do not come out: the check fails on one that is not
//! there, and on one there that comes out.
//!
//! `NOMI_EXPECT` says which records, and without it nothing is run. `all` is
//! every one. Else it has parts with a space between: a file (`failure`), those
//! of its records whose names start with a text (`corpus:02-testing/`), or so
//! many of them from the whole of the file (`tour:40`).
//!
//! `NOMI_REGENERATE_EXPECTATIONS=1` writes the records that `NOMI_EXPECT` names
//! and leaves the others of the file as they are. `NOMI_EXPECT_DIR` names the
//! directory of the files, when it is not the repository's own.
//!
//! The records of the failing fixtures are the list of them. One is added by
//! its name: `NOMI_EXPECT=failure:new.nomi`, written.
//!
//! A program that the compiler or the engine cannot run has no answer to
//! record. It fails a check, and no file that would hold it is written.
//!
//! The programs of the specification have no file. [`specification`] runs them,
//! whatever `NOMI_EXPECT` says.

mod bundle;
mod commands;
mod harvest;
mod pages;
mod records;
mod reference;
mod specification;
mod tour;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use commands::Commands;
use harvest::Listed;
use records::{Golden, Program, Record};

/// The files, in the order they are checked.
const FILES: [&str; 7] = [
    "corpus",
    "stdlib",
    "failure",
    PAGES,
    "tour",
    "reference",
    HARVEST,
];

/// The ones that are a directory.
const HARVEST: &str = "harvest";
const PAGES: &str = "pages";

/// What a file's record is made from.
pub enum Source {
    /// A file that a command is given.
    File(PathBuf),
    /// A module of std, which a command is given. Its record is without what it
    /// prints to its standard error (rust/go-defects.md, "Test reports").
    Module(PathBuf),
    /// A block of a page.
    Block(String),
    /// The editors of a page.
    Page(reference::Page),
    /// The text of a page.
    Text(String),
    /// A program that its record holds.
    Program(Program),
}

/// Each source of a file's records, by its record's name.
pub type Sources = BTreeMap<String, Source>;

/// Which records of a file are asked for.
enum Part {
    All,
    /// Those whose names start with this.
    Below(String),
    /// So many, at even distances.
    Count(usize),
}

impl Part {
    fn of(text: &str) -> Part {
        match text.parse() {
            Ok(count) => Part::Count(count),
            Err(_) => Part::Below(text.to_string()),
        }
    }

    /// Whether every record with this name is asked for.
    fn covers(&self, name: &str) -> bool {
        match self {
            Part::All => true,
            Part::Below(start) => name.starts_with(start),
            Part::Count(_) => false,
        }
    }

    fn choose<'n>(&self, names: &[&'n String]) -> Vec<&'n String> {
        let Part::Count(count) = self else {
            let own = names.iter().filter(|x| self.covers(x));
            return own.copied().collect();
        };
        let count = (*count).min(names.len());
        let at = |i: usize| names[i * names.len() / count];
        (0..count).map(at).collect()
    }
}

/// The parts of each file that `NOMI_EXPECT` asks for.
fn asked(text: &str) -> Result<BTreeMap<&'static str, Vec<Part>>, String> {
    if text == "all" {
        return Ok(FILES.map(|x| (x, vec![Part::All])).into());
    }
    let mut out = BTreeMap::<_, Vec<_>>::new();
    for word in text.split_whitespace() {
        let (file, part) = match word.split_once(':') {
            Some((file, part)) => (file, Part::of(part)),
            None => (word, Part::All),
        };
        let file = FILES.into_iter().find(|x| *x == file).ok_or_else(|| {
            let files = FILES.join(", ");
            format!("NOMI_EXPECT: {word} names no golden file; there are {files}")
        })?;
        out.entry(file).or_default().push(part);
    }
    Ok(out)
}

fn repository() -> Result<PathBuf, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().map_err(|why| why.to_string())
}

/// Where the golden file `file` is.
fn place(repository: &Path, file: &str) -> PathBuf {
    let dir = std::env::var_os("NOMI_EXPECT_DIR").map(PathBuf::from);
    let own = |own: &str| repository.join(own);
    match file {
        PAGES => dir.map_or_else(|| own(pages::DIR), |x| x.join(file)),
        HARVEST => dir.unwrap_or_else(|| own("rust/nomi-cli/tests")).join(file),
        _ => {
            let dir = dir.unwrap_or_else(|| own("testdata/expectations"));
            dir.join(format!("{file}.expect"))
        }
    }
}

fn read(repository: &Path, file: &str, path: &Path) -> Result<Golden, String> {
    match file {
        PAGES => pages::read(repository, path),
        HARVEST => harvest::read(path),
        _ => Golden::read(path),
    }
}

fn write(repository: &Path, file: &str, path: &Path, golden: Golden) -> Result<(), String> {
    match file {
        PAGES => pages::write(repository, path, golden),
        HARVEST => harvest::write(path, golden),
        _ => golden.write(path),
    }
}

/// A record's transcript that was edited by hand, a count that is not the
/// records' and a record out of its place are all a file that is not what its
/// records are written as.
#[test]
fn the_files_are_what_their_records_are_written_as() -> Result<(), String> {
    let repository = repository()?;
    for file in FILES {
        let path = place(&repository, file);
        let golden = read(&repository, file, &path)?;
        if file == HARVEST {
            Listed::read(&path, &golden)?;
        }
    }
    Ok(())
}

/// Adds the programs that tests of Go's wrote to the directory `NOMI_HARVEST`,
/// with what the Go command `NOMI_GO` answers.
#[test]
fn the_harvest_is_brought_in() -> Result<(), String> {
    let Some(raw) = std::env::var_os("NOMI_HARVEST") else {
        return Ok(());
    };
    let go = std::env::var_os("NOMI_GO").ok_or("NOMI_GO names no Go command")?;
    let repository = repository()?;
    let path = place(&repository, HARVEST);
    let mut golden = harvest::read(&path)?;
    let commands = Commands::new(go.into(), &repository)?.keeping();
    harvest::import(Path::new(&raw), &commands, &repository, &mut golden)?;
    // Written first: an hour of answers is not lost to a directory that stays.
    harvest::write(&path, golden)?;
    commands.end()
}

#[test]
fn programs_print_what_is_recorded() -> Result<(), String> {
    let Ok(text) = std::env::var("NOMI_EXPECT") else {
        println!("nothing is run: NOMI_EXPECT does not say which records");
        return Ok(());
    };
    let is_written = std::env::var("NOMI_REGENERATE_EXPECTATIONS").is_ok_and(|x| x == "1");
    let repository = repository()?;
    let asked = asked(&text)?;
    let run = Run {
        commands: Commands::new(env!("CARGO_BIN_EXE_nomi-rs").into(), &repository)?,
        repository,
        is_written,
    };
    let mut wrong = Vec::new();
    for file in FILES {
        let Some(parts) = asked.get(file) else {
            continue;
        };
        if let Err(why) = run.file(file, parts, &place(&run.repository, file)) {
            wrong.push(format!("{file}: {why}"));
        }
    }
    run.commands.end()?;
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("\n")),
    }
}

#[test]
fn the_programs_of_the_specification_run() -> Result<(), String> {
    let repository = repository()?;
    let commands = Commands::new(env!("CARGO_BIN_EXE_nomi-rs").into(), &repository)?;
    let counts = specification::run(&commands, &repository)?;
    commands.end()?;
    let specification::Counts { all, built, wrong } = counts;
    println!("{all} programs of the specification, {built} of them built");
    match (wrong, all, built) {
        // With fewer, the blocks are not found, or none is built. Most have a
        // `dbg`.
        (0, 100.., 10..) => Ok(()),
        (0, ..) => Err(format!(
            "the specification has {all} programs, and {built} are built"
        )),
        _ => Err(format!("{wrong} programs do not run")),
    }
}

/// How the records of a run are made.
struct Run {
    repository: PathBuf,
    commands: Commands,
    is_written: bool,
}

impl Run {
    /// Every source that the golden file `file` has a record of.
    fn sources(&self, file: &str, parts: &[Part], golden: &Golden) -> Result<Sources, String> {
        match file {
            "corpus" => commands::corpus(&self.repository.join("tests")),
            "stdlib" => commands::modules(&self.repository.join("std")),
            "failure" => {
                let new = parts.iter().filter_map(|x| match x {
                    Part::Below(name) => Some(name),
                    _ => None,
                });
                let names = golden.records.keys().chain(new);
                let dir = self.repository.join("rust/nomi-cli/tests/fixtures/lowering");
                Ok(commands::named(&dir, names))
            }
            HARVEST => Ok(harvest::sources(golden)),
            PAGES => {
                let text = |x: &Record| Source::Text(x.transcript.clone());
                let all = golden.records.iter();
                Ok(all.map(|(name, x)| (name.clone(), text(x))).collect())
            }
            "reference" => reference::pages(),
            _ => tour::blocks(&self.repository.join(pages::DIR)),
        }
    }

    fn record(&self, source: &Source) -> Result<Record, String> {
        let mut record = match source {
            // It is prose too, so its blocks are held to be whole one by one.
            Source::Text(text) => return pages::run(text),
            Source::File(path) | Source::Module(path) => self.commands.run(path)?,
            Source::Block(text) => tour::run(text)?,
            Source::Page(page) => reference::run(page)?,
            Source::Program(program) => self.commands.program(program)?,
        };
        record.mask(&self.repository, "<root>");
        if let Some(why) = record.gap() {
            return Err(why.to_string());
        }
        if let Source::Module(_) = source {
            record.leave_out_stderr();
        }
        Ok(record)
    }

    /// Checks or writes the records of the golden file at `path` that `parts`
    /// ask for.
    fn file(&self, file: &str, parts: &[Part], path: &Path) -> Result<(), String> {
        let began = Instant::now();
        let mut golden = read(&self.repository, file, path)?;
        let listed = match file {
            HARVEST => Some(Listed::read(path, &golden)?),
            _ => None,
        };
        let sources = self.sources(file, parts, &golden)?;
        let names: Vec<&String> = sources.keys().collect();
        let chosen: BTreeSet<&String> = parts.iter().flat_map(|x| x.choose(&names)).collect();
        let is_gone = |x: &&String| {
            let is_covered = parts.iter().any(|part| part.covers(x));
            is_covered && !sources.contains_key(*x)
        };
        let gone: Vec<String> = golden.records.keys().filter(is_gone).cloned().collect();
        if chosen.is_empty() && gone.is_empty() {
            return Err("NOMI_EXPECT asks for no record that there is".to_string());
        }
        let chosen: Vec<&String> = chosen.into_iter().collect();
        let made = each(&chosen, |name| self.record(&sources[*name]));

        let (mut cannot, mut differ, mut behind) = (0, gone.len(), 0);
        for name in &gone {
            println!("{file}: {name}: is recorded, and there is no such program");
        }
        for (name, made) in chosen.iter().zip(made) {
            let why_behind = listed.as_ref().and_then(|x| x.is_behind(name));
            if let Some(why) = why_behind.filter(|_| !self.is_written) {
                let recorded = golden.records.get(*name);
                match made {
                    Ok(made) if made.differs_from(recorded).is_none() => {
                        differ += 1;
                        println!("{file}: {name}: is listed, and comes out: {why}");
                    }
                    _ => behind += 1,
                }
                continue;
            }
            let is_wrong = |x: &Record| file == "failure" && !x.is_failing();
            let made = match made {
                Ok(made) if is_wrong(&made) => Err("it does not fail".to_string()),
                made => made,
            };
            let made = match made {
                Ok(made) => made,
                Err(why) => {
                    cannot += 1;
                    println!("{file}: {name}: has no answer to record: {why}");
                    continue;
                }
            };
            if let Some(how) = made.differs_from(golden.records.get(*name)) {
                differ += 1;
                println!("{file}: {name}: {how}");
            }
            if self.is_written {
                golden.records.insert(name.to_string(), made);
            }
        }
        let count = chosen.len();
        let agree = count - cannot - behind - (differ - gone.len());
        let took = began.elapsed().as_secs_f64();
        println!(
            "{file}: {count} of {} run: {agree} agree, {differ} differ, {behind} differ as listed, \
             {cannot} have no answer ({took:.1}s)",
            sources.len()
        );
        if cannot > 0 {
            return Err(format!("{cannot} have no answer to record"));
        }
        if self.is_written {
            golden.records.retain(|x, _| !gone.contains(x));
            return write(&self.repository, file, path, golden);
        }
        match differ {
            0 => Ok(()),
            _ => Err(format!("{differ} are not what is recorded")),
        }
    }
}

/// What `of` answers for each of `all`, several at a time. The programs run by
/// the machine's clock, so half of its cores are left to them.
fn each<T: Sync, U: Send>(all: &[T], of: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(BTreeMap::new());
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(one) = all.get(i) else { return };
        let answer = of(one);
        let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
        done.insert(i, answer);
    };
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..cores.div_ceil(2) {
            scope.spawn(work);
        }
    });
    let done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.into_values().collect()
}
