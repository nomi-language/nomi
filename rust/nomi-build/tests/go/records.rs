//! Each run `TestIRImage_Export` (`internal/vm`) recorded, of images that
//! were made anew, against the transcript the Go engine printed of Go's. Each
//! crate that makes images has a test that gives [`run`] its own way to, and
//! keeps what comes of it in a list ([`hold`]).
//!
//! `NOMI_IMAGES` names the directory with the records, and `NOMI_CHECK_CASES`
//! one that `TestCheckExport` (`vmhost`) wrote, which has their programs.
//!
//! `NOMI_BUILD_SHOW` names a directory for what each record did that did not
//! run the same (`runs.txt`), with what was left out of its image.
//! `NOMI_BUILD_ONLY` keeps the records whose id holds it, and leaves the
//! images that were made there, each with its text. `NOMI_BUILD_UPDATE=1`
//! writes a list again.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use nomi_build::program::Missing;
use nomi_vm::{Clock, Outcome, Record};

use crate::json::parse;

/// More steps than any record takes.
const STEPS: u64 = 500_000_000;

/// The bytes of an image, and each function that is not in it, with why.
pub type Made = (Vec<u8>, Vec<Missing>);

/// The two exports.
pub struct Exports {
    images: PathBuf,
    /// The one of the programs.
    pub programs: PathBuf,
    /// Keeps the records whose id holds it.
    only: String,
}

/// How a record came out.
pub struct Came {
    pub id: String,
    /// Why there is an image less, or what one leaves out.
    pub left_out: Vec<String>,
    /// How what it did is not what it must.
    pub ran: Result<(), String>,
}

/// A record with its images made anew.
struct Remade {
    id: String,
    dir: PathBuf,
    left_out: Vec<String>,
    /// Every image was made.
    whole: bool,
}

impl Exports {
    /// The ones the environment names.
    pub fn named() -> Option<Exports> {
        Some(Exports {
            images: std::env::var_os("NOMI_IMAGES")?.into(),
            programs: std::env::var_os("NOMI_CHECK_CASES")?.into(),
            only: std::env::var("NOMI_BUILD_ONLY").unwrap_or_default(),
        })
    }

    /// Whether the lists do not say what comes of these records.
    pub fn some(&self) -> bool {
        !self.only.is_empty()
    }

    /// Runs each record with the images `make` makes, in the order of their
    /// ids. It is given a program's directory and the image that Go made.
    pub fn run(
        &self,
        make: impl Fn(&Path, &[u8]) -> Result<Made, String> + Sync,
    ) -> Result<Vec<Came>, String> {
        fix_seed();
        let index = read(&self.programs.join("index.json"))?;
        let index = parse(&index)?;
        let programs = index.list("programs").iter();
        let programs: HashMap<&str, &str> =
            programs.map(|p| (p.text("id"), p.text("dir"))).collect();
        let shown = std::env::var_os("NOMI_BUILD_SHOW").map(PathBuf::from);
        let made_in = match (&shown, self.some()) {
            (Some(dir), true) => dir.join("images"),
            _ => std::env::temp_dir().join(format!("nomi-records-{}", std::process::id())),
        };
        let records = under(&self.images)?;
        let made = each(&records, |from| {
            let to = made_in.join(from.strip_prefix(&self.images).unwrap_or(from));
            self.remake(&programs, from, &to, &make)
        });
        let made = made.into_iter().flat_map(Result::transpose);
        let mut made: Vec<Remade> = made.collect::<Result<_, _>>()?;
        made.sort_by(|a, b| a.id.cmp(&b.id));

        std::panic::set_hook(Box::new(|_| {}));
        let judged = made.into_iter().map(|record| {
            let ran = match record.whole {
                true => catch_unwind(AssertUnwindSafe(|| judge(&record.dir)))
                    .unwrap_or_else(|_| Err("the engine panicked".into())),
                false => Err("no image".into()),
            };
            Came {
                id: record.id,
                left_out: record.left_out,
                ran,
            }
        });
        let came: Vec<Came> = judged.collect();
        let _ = std::panic::take_hook();
        let same = came.iter().filter(|x| x.ran.is_ok()).count();
        println!("records that run the same: {same} of {}", came.len());
        if let Some(dir) = &shown {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let mut report = String::new();
            for x in &came {
                if let Err(how) = &x.ran {
                    let _ = writeln!(report, "=== {}\n{how}\n{}", x.id, x.left_out.join("\n"));
                }
            }
            std::fs::write(dir.join("runs.txt"), report).map_err(|e| e.to_string())?;
        }
        if !self.some() {
            std::fs::remove_dir_all(&made_in).map_err(|e| e.to_string())?;
        }
        Ok(came)
    }

    /// Copies the record in `from` to `to`, with each image one that `make`
    /// makes.
    fn remake(
        &self,
        programs: &HashMap<&str, &str>,
        from: &Path,
        to: &Path,
        make: &impl Fn(&Path, &[u8]) -> Result<Made, String>,
    ) -> Result<Option<Remade>, String> {
        let manifest = read(&from.join("manifest.json"))?;
        let manifest = parse(&manifest)?;
        let id = format!("{}/{}", manifest.text("population"), manifest.text("id"));
        let id = match manifest.text("kind") {
            "program" => id,
            kind => format!("{id} {kind}"),
        };
        if !id.contains(&self.only) {
            return Ok(None);
        }
        copy(from, to)?;
        let mut made = Remade {
            id,
            dir: to.to_path_buf(),
            left_out: Vec::new(),
            whole: true,
        };
        for image in manifest.list("images") {
            let file = image.text("file");
            let own = std::fs::read(from.join(file)).map_err(|e| e.to_string())?;
            let program = image.text("program");
            let built = match programs.get(program) {
                Some(dir) => {
                    let dir = self.programs.join(dir);
                    let built = catch_unwind(AssertUnwindSafe(|| make(&dir, &own)));
                    built.unwrap_or_else(|_| Err("the compiler panicked".into()))
                }
                None => Err("not in the checker's export".into()),
            };
            match built {
                Ok((bytes, gaps)) => {
                    if self.some() {
                        let image = nomi_image::decode(&bytes).map_err(|e| e.to_string())?;
                        let text = nomi_build::text::image(&image);
                        std::fs::write(to.join(format!("{file}.txt")), text)
                            .map_err(|e| e.to_string())?;
                    }
                    std::fs::write(to.join(file), bytes).map_err(|e| e.to_string())?;
                    let gaps = gaps.into_iter();
                    let gaps = gaps.map(|x| format!("{}: {}", x.name, x.why.0));
                    made.left_out.extend(gaps);
                }
                Err(why) => {
                    made.whole = false;
                    made.left_out.push(format!("{program}: {why}"));
                }
            }
        }
        Ok(Some(made))
    }
}

/// Holds the file `list` to `lines`.
pub fn hold(list: &Path, lines: BTreeSet<String>) -> Result<(), String> {
    if std::env::var_os("NOMI_BUILD_UPDATE").is_some() {
        let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
        return std::fs::write(list, lines).map_err(|e| e.to_string());
    }
    let had = read(list)?;
    let had: BTreeSet<String> = had.lines().map(String::from).collect();
    let mut changed: Vec<String> = had.difference(&lines).map(|l| format!("- {l}")).collect();
    changed.extend(lines.difference(&had).map(|l| format!("+ {l}")));
    changed.sort_by(|a, b| a[2..].cmp(&b[2..]));
    match changed.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "{} is not what comes out now:\n{}",
            list.display(),
            changed.join("\n")
        )),
    }
}

pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The records come from a Go test binary, which fixes this seed. The first
/// hash of the process reads it, and a compiler that tries a program's literals
/// can make that one.
pub fn fix_seed() {
    std::env::set_var("NOMI_HASH_SEED", "nomi-test");
}

/// Runs `work` on each of `items`, on every core, with room for deep code.
pub fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            let run = || {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let made = work(item);
                    let Ok(mut done) = done.lock() else { return };
                    done.push(made);
                }
            };
            let _ = std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(s, run);
        }
    });
    done.into_inner().unwrap_or_default()
}

/// The directory of every record under `root`.
fn under(root: &Path) -> Result<Vec<PathBuf>, String> {
    let (mut out, mut work) = (Vec::new(), vec![root.to_path_buf()]);
    while let Some(dir) = work.pop() {
        if dir.join("manifest.json").exists() {
            out.push(dir);
            continue;
        }
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let paths = entries.flatten().map(|e| e.path());
        work.extend(paths.filter(|p| p.is_dir()));
    }
    Ok(out)
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", from.display());
    std::fs::create_dir_all(to).map_err(fail)?;
    for entry in std::fs::read_dir(from).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        let (path, to) = (entry.path(), to.join(entry.file_name()));
        match path.is_dir() {
            true => copy(&path, &to)?,
            false => _ = std::fs::copy(&path, &to).map_err(fail)?,
        }
    }
    Ok(())
}

/// Runs the record in `dir`, and says how what it did is not what it must.
fn judge(dir: &Path) -> Result<(), String> {
    let record = Record::read(dir)?;
    let run = record.run(STEPS, Clock::Virtual)?;
    let status = match run.outcome {
        Outcome::Exited(status) => status,
        Outcome::Unsupported(what) => return Err(format!("unsupported: {what}")),
        Outcome::MachineError(what) => return Err(format!("machine error: {what}")),
        Outcome::OverBudget => return Err(format!("over {STEPS} steps")),
        Outcome::Stopped => return Err("nothing stops it".to_owned()),
    };
    let (want, got) = (record.expected()?, run.output.transcript());
    if want != got {
        return Err(first_difference(&want, &got));
    }
    match status == record.exit {
        true => Ok(()),
        false => Err(format!("exits {status}, want {}", record.exit)),
    }
}

fn first_difference(want: &[u8], got: &[u8]) -> String {
    let [want, got] = [want, got].map(String::from_utf8_lossy);
    let mut got = got.split('\n');
    for (i, want) in want.split('\n').enumerate() {
        let at = got.next();
        if at != Some(want) {
            let more: Vec<&str> = got.take(12).collect();
            let at = format!("line {}: got {at:?}, want {want:?}", i + 1);
            return format!("{at}\n{}", more.join("\n"));
        }
    }
    format!("more than was wanted: {:?}", got.next())
}
