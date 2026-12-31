//! The records of files: what `nomi test` prints for one that declares tests,
//! and `nomi run` for any other. The record of a program that a record holds is
//! what its own command prints.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use nomi_compile::cases::declares;
use nomi_compile::command::files::parse;

use crate::records::{Program, Record};
use crate::{Source, Sources};

/// How long one file may take.
const LIMIT: Duration = Duration::from_secs(300);

/// How long a program that a record holds may take. Each does a few things, so
/// one that is not done by then never is.
const SHORT: Duration = Duration::from_secs(60);

/// How many [`Commands`] this process has made.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// How often a file that runs is looked at.
const LOOK: Duration = Duration::from_millis(5);

/// What every recorded run finds in its environment: no colors, the seed that
/// the tests of the Go engine hash with (`testHashSeed` in `rt/hashkey.go`), and
/// nothing kept of an earlier run. It finds no other variable of Nomi's.
const SET: [(&str, &str); 3] = [
    ("NOMI_COLOR", "never"),
    ("NOMI_HASH_SEED", "nomi-test"),
    ("NOMI_ARTIFACT_CACHE", "off"),
];

/// Each Nomi file below `root`, by its path from there.
pub fn corpus(root: &Path) -> Result<Sources, String> {
    let all = nomi_files(root)?;
    let all = all
        .into_iter()
        .map(|(name, path)| (name, Source::File(path)));
    Ok(all.collect())
}

/// Each module below `std` that declares tests, by its name.
pub fn modules(std: &Path) -> Result<Sources, String> {
    let all = nomi_files(std)?.into_iter().filter(|x| is_tested(&x.1));
    let all = all.map(|(name, path)| {
        let name = name.trim_end_matches(".nomi");
        (name.to_string(), Source::Module(path))
    });
    Ok(all.collect())
}

/// Each Nomi file below `root`, with its path from there.
fn nomi_files(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let all = below(root)?.into_iter();
    let named = all.filter_map(|path| Some((name_of(root, &path)?, path)));
    Ok(named.filter(|x| x.0.ends_with(".nomi")).collect())
}

/// Each file below `root` that `names` has.
pub fn named<'n>(root: &Path, names: impl Iterator<Item = &'n String>) -> Sources {
    let all = names.map(|x| (x.clone(), root.join(x)));
    let all = all.filter(|x| x.1.is_file());
    all.map(|(name, path)| (name, Source::File(path))).collect()
}

/// Every file below `dir`.
pub fn below(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |why: std::io::Error| format!("{}: {why}", dir.display());
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        match entry.file_type().map_err(failed)?.is_dir() {
            true => out.extend(below(&entry.path())?),
            false => out.push(entry.path()),
        }
    }
    Ok(out)
}

pub fn name_of(root: &Path, path: &Path) -> Option<String> {
    let name = path.strip_prefix(root).ok()?;
    Some(name.to_str()?.to_string())
}

/// Whether the file at `path` reads and declares tests.
fn is_tested(path: &Path) -> bool {
    let nodes = fs::read(path).ok().and_then(|x| parse(&x).ok());
    nodes.is_some_and(|x| declares(&x))
}

/// Where the commands run: a directory outside the repository, with a home of
/// its own.
pub struct Commands {
    nomi: PathBuf,
    dir: PathBuf,
    count: AtomicUsize,
    /// Where one run keeps what it compiled for the next, when they do.
    kept: Option<PathBuf>,
}

impl Commands {
    /// Those of the binary `nomi`. It also has this process run programs as the
    /// commands do.
    pub fn new(nomi: PathBuf, repository: &Path) -> Result<Commands, String> {
        std::env::remove_var("NOMI_ENV");
        for (name, value) in SET {
            std::env::set_var(name, value);
        }
        let i = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("nomi-expect-{}-{i}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let made = fs::create_dir_all(dir.join("home")).and_then(|()| dir.canonicalize());
        let dir = made.map_err(|why| format!("{}: {why}", dir.display()))?;
        if dir.starts_with(repository) {
            // What it prints would name the files of it another way.
            return Err(format!("{} is in the repository", dir.display()));
        }
        Ok(Commands {
            nomi,
            dir,
            count: AtomicUsize::new(0),
            kept: None,
        })
    }

    /// The same, where a run takes what an earlier one compiled. A Go command
    /// needs that to be done with thousands of programs: it checks the standard
    /// library in seconds, and reads it in a tenth of one.
    pub fn keeping(mut self) -> Commands {
        self.kept = Some(self.dir.join("kept"));
        self
    }

    pub fn end(&self) -> Result<(), String> {
        // A Go command's module cache is read-only, and so cannot be removed
        // as it is.
        writable(&self.dir);
        fs::remove_dir_all(&self.dir).map_err(|why| format!("{}: {why}", self.dir.display()))
    }

    /// The record of the file at `path`.
    pub fn run(&self, path: &Path) -> Result<Record, String> {
        let is_test = is_tested(path);
        // No test is stopped for its time, which says nothing of what it does.
        let words: &[&str] = match is_test {
            true => &["test", "--all", "--timeout", "0"],
            false => &["run"],
        };
        let mut command = self.command(words);
        command.arg(path).current_dir(&self.dir);
        let (exit, [stdout, stderr]) = self.printed(&mut command, LIMIT)?;
        let cases = match is_test {
            true => cases(&String::from_utf8_lossy(&stdout), path),
            false => 0,
        };
        Record::new(exit, cases, &stdout, &stderr)
    }

    /// The record of `program`, which is run in a directory of its own.
    pub fn program(&self, program: &Program) -> Result<Record, String> {
        let i = self.count.fetch_add(1, Ordering::Relaxed);
        let dir = self.dir.join(format!("program-{i}"));
        let place = dir.display().to_string();
        let mut stdin = None;
        fs::create_dir_all(&dir).map_err(|why| why.to_string())?;
        for (name, text) in program.files()? {
            let text = text.replace("<dir>", &place);
            if name == Program::STDIN {
                stdin = Some(text);
                continue;
            }
            let path = dir.join(name);
            let made = path.parent().map_or(Ok(()), fs::create_dir_all);
            let made = made.and_then(|()| fs::write(&path, text));
            made.map_err(|why| format!("{name}: {why}"))?;
        }
        let words: Vec<&str> = program.words.split(' ').collect();
        let mut command = self.command(&words);
        command.current_dir(&dir);
        if let Some(text) = stdin {
            let path = self.dir.join(format!("program-{i}.in"));
            let file = fs::write(&path, text).and_then(|()| File::open(&path));
            command.stdin(file.map_err(|why| why.to_string())?);
        }
        let (exit, [stdout, stderr]) = self.printed(&mut command, SHORT)?;
        let entry = Path::new(words.last().copied().unwrap_or_default());
        let cases = match words.first() {
            Some(&"test") => cases(&String::from_utf8_lossy(&stdout), entry),
            _ => 0,
        };
        let mut record = Record::new(exit, cases, &stdout, &stderr)?;
        record.mask(&dir, "<dir>");
        record.program = Some(program.clone());
        fs::remove_dir_all(&dir).map_err(|why| why.to_string())?;
        Ok(record)
    }

    /// The command with `words`, which finds nothing of the machine's user.
    fn command(&self, words: &[&str]) -> Command {
        let home = self.dir.join("home");
        let mut command = Command::new(&self.nomi);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("NOMI_") {
                command.env_remove(name);
            }
        }
        for name in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "NOMI_PACKAGE_CACHE",
        ] {
            command.env(name, &home);
        }
        command.envs(SET).args(words).stdin(Stdio::null());
        if let Some(kept) = &self.kept {
            command.env("NOMI_ARTIFACT_CACHE", kept);
        }
        command
    }

    /// The status that `command` ends with, and what it prints.
    fn printed(
        &self,
        command: &mut Command,
        limit: Duration,
    ) -> Result<(i32, [Vec<u8>; 2]), String> {
        let ended = self.ended(command, limit).map_err(|why| why.to_string())?;
        let exit = ended.0.ok_or("it did not end by itself")?;
        Ok((exit, ended.1))
    }

    /// The status is there unless something ended the command.
    fn ended(
        &self,
        command: &mut Command,
        limit: Duration,
    ) -> std::io::Result<(Option<i32>, [Vec<u8>; 2])> {
        let i = self.count.fetch_add(1, Ordering::Relaxed);
        let paths = ["out", "err"].map(|x| self.dir.join(format!("{i}.{x}")));
        command.stdout(File::create(&paths[0])?);
        command.stderr(File::create(&paths[1])?);
        let mut child = command.spawn()?;
        let began = Instant::now();
        let ended = loop {
            match child.try_wait()? {
                Some(ended) => break ended,
                None if began.elapsed() > limit => {
                    child.kill()?;
                    break child.wait()?;
                }
                None => std::thread::sleep(LOOK),
            }
        };
        let printed = [fs::read(&paths[0])?, fs::read(&paths[1])?];
        for path in &paths {
            fs::remove_file(path)?;
        }
        Ok((ended.code(), printed))
    }
}

/// How many cases the report of the tests of `path` counts, or 0 when the file
/// does not load, of which the report is one failure.
fn cases(report: &str, path: &Path) -> usize {
    if report.starts_with(&format!("FAIL {}: ", path.display())) {
        return 0;
    }
    let last = report.lines().rev();
    let last = { last }.find_map(|x| x.strip_prefix("test result: "));
    let words: Vec<&str> = last.unwrap_or_default().split([' ', ',', '.']).collect();
    let counts = ["passed", "failed", "blocked"];
    let counted = words.windows(2).filter(|x| counts.contains(&x[1]));
    counted.filter_map(|x| x[0].parse::<usize>().ok()).sum()
}

/// Makes the directory `dir` and all under it writable, where it can.
fn writable(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(data) = fs::symlink_metadata(&path) else {
            continue;
        };
        if data.is_symlink() {
            continue;
        }
        let mut permissions = data.permissions();
        if permissions.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = fs::set_permissions(&path, permissions);
        }
        if data.is_dir() {
            writable(&path);
        }
    }
}
