//! Each recorded run, of an image this crate makes of the record's program,
//! against the transcript the Go engine printed of Go's.
//!
//! `NOMI_IMAGES` names a directory `TestIRImage_Export` (`internal/vm`)
//! wrote, and `NOMI_CHECK_CASES` one `TestCheckExport` (`vmhost`) did;
//! without both the test does nothing. `tests/runs.txt` lists the records
//! that print the same transcript and exit with the same status. The test
//! fails when another does or one of them does not, and `NOMI_BUILD_UPDATE=1`
//! writes the list again.
//!
//! `NOMI_BUILD_SHOW` names a directory for what each of the others did, with
//! what the builder left out of its image. `NOMI_BUILD_ONLY` keeps the
//! records whose id holds it, and leaves the images that were made there, each with its
//! text.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use nomi_build::input::Gap;
use nomi_build::program;
use nomi_vm::{Clock, Outcome, Record};

use super::export::json::parse;
use super::export::source::read;
use super::export::world::World;
use super::export::{each, Export};

/// More steps than any record takes.
const STEPS: u64 = 500_000_000;

/// A record with its images made anew.
struct Remade {
    id: String,
    dir: PathBuf,
    /// Why there is an image less, or what one leaves out.
    left_out: Vec<String>,
    /// Every image was made.
    whole: bool,
}

#[test]
fn records_run_the_same() -> Result<(), String> {
    let images = std::env::var_os("NOMI_IMAGES").map(PathBuf::from);
    let (Some(images), Some(export)) = (images, Export::named()) else {
        return Ok(());
    };
    let index = read(&export.dir.join("index.json"))?;
    let index = parse(&index)?;
    let programs = index.list("programs").iter();
    let programs: HashMap<&str, &str> = programs.map(|p| (p.text("id"), p.text("dir"))).collect();
    let only = std::env::var("NOMI_BUILD_ONLY").unwrap_or_default();
    let shown = std::env::var_os("NOMI_BUILD_SHOW").map(PathBuf::from);
    let made_in = match (&shown, only.is_empty()) {
        (Some(dir), false) => dir.join("images"),
        _ => std::env::temp_dir().join(format!("nomi-build-runs-{}", std::process::id())),
    };
    let records = records_under(&images)?;
    let made = each(&records, |dir| {
        let to = made_in.join(dir.strip_prefix(&images).unwrap_or(dir));
        remake(&export, &programs, dir, &to, &only)
    });
    let mut made: Vec<Remade> = made
        .into_iter()
        .flat_map(Result::transpose)
        .collect::<Result<_, _>>()?;
    made.sort_by(|a, b| a.id.cmp(&b.id));

    // The records come from a Go test binary, which fixes this seed.
    std::env::set_var("NOMI_HASH_SEED", "nomi-test");
    std::panic::set_hook(Box::new(|_| {}));
    let mut passing = BTreeSet::new();
    let (mut report, mut why) = (String::new(), BTreeMap::<String, usize>::new());
    for record in &made {
        let ran = match record.whole {
            true => catch_unwind(AssertUnwindSafe(|| judge(&record.dir)))
                .unwrap_or_else(|_| Err("the engine panicked".into())),
            false => Err("no image".into()),
        };
        match ran {
            Ok(()) => _ = passing.insert(record.id.clone()),
            Err(how) => {
                let short: String = how.chars().take(60).collect();
                *why.entry(short).or_default() += 1;
                let _ = writeln!(
                    report,
                    "=== {}\n{how}\n{}",
                    record.id,
                    record.left_out.join("\n")
                );
            }
        }
    }
    let _ = std::panic::take_hook();
    println!(
        "records that run the same: {} of {}",
        passing.len(),
        made.len()
    );
    if let Some(dir) = &shown {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("runs.txt"), report).map_err(|e| e.to_string())?;
    }
    if !only.is_empty() {
        return Ok(());
    }
    std::fs::remove_dir_all(&made_in).map_err(|e| e.to_string())?;
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/runs.txt");
    if std::env::var_os("NOMI_BUILD_UPDATE").is_some() {
        let lines: String = passing.iter().map(|id| format!("{id}\n")).collect();
        return std::fs::write(&list, lines).map_err(|e| e.to_string());
    }
    let had = read(&list)?;
    let had: BTreeSet<String> = had.lines().map(String::from).collect();
    let mut changed: Vec<String> = had.difference(&passing).map(|l| format!("- {l}")).collect();
    changed.extend(passing.difference(&had).map(|l| format!("+ {l}")));
    match changed.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "tests/runs.txt is not what runs now:\n{}",
            changed.join("\n")
        )),
    }
}

/// The directory of every record under `root`.
fn records_under(root: &Path) -> Result<Vec<PathBuf>, String> {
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

/// Copies the record in `from` to `to`, with each image one this crate makes.
fn remake(
    export: &Export,
    programs: &HashMap<&str, &str>,
    from: &Path,
    to: &Path,
    only: &str,
) -> Result<Option<Remade>, String> {
    let manifest = read(&from.join("manifest.json"))?;
    let manifest = parse(&manifest)?;
    let id = format!("{}/{}", manifest.text("population"), manifest.text("id"));
    let id = match manifest.text("kind") {
        "program" => id,
        kind => format!("{id} {kind}"),
    };
    if !id.contains(only) {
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
        let bytes = match programs.get(program).map(|dir| export.dir.join(dir)) {
            Some(dir) => export.read(&dir, |p| {
                let world = World::new(p, export.std).map_err(|Gap(why)| why)?;
                let made = program::image(&world).map_err(|Gap(why)| why)?;
                if !only.is_empty() {
                    let text = nomi_build::text::image(&made.image);
                    std::fs::write(to.join(format!("{file}.txt")), text)
                        .map_err(|e| e.to_string())?;
                }
                Ok::<_, String>((written(export, &dir, &made, &own)?, made.gaps))
            })?,
            None => None,
        };
        match bytes {
            Some(Ok((bytes, gaps))) => {
                std::fs::write(to.join(file), bytes).map_err(|e| e.to_string())?;
                let gaps = gaps
                    .into_iter()
                    .map(|(of, Gap(why))| format!("{of}: {why}"));
                made.left_out.extend(gaps);
            }
            Some(Err(why)) => {
                made.whole = false;
                made.left_out.push(format!("{program}: {why}"));
            }
            None => {
                made.whole = false;
                made.left_out
                    .push(format!("{program}: not in the checker's export"));
            }
        }
    }
    Ok(Some(made))
}

/// The bytes of an image, with the files it carries after its code. The
/// locales a program lists are the host's to add: they are those of `own`, the
/// image Go made.
fn written(
    export: &Export,
    dir: &Path,
    made: &program::Made,
    own: &[u8],
) -> Result<Vec<u8>, String> {
    let own = nomi_image::decode(own).map_err(|e| e.to_string())?;
    let mut image = made.image.clone();
    image.strings.push(own[own.locales].into());
    image.locales = nomi_image::StrId(image.strings.len() as u32 - 1);
    let mut out = nomi_image::encode(&image);
    for file in &made.files {
        out.extend(export.contents(dir, &file.source)?);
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
            return format!(
                "{at}
{}",
                more.join(
                    "
"
                )
            );
        }
    }
    format!("more than was wanted: {:?}", got.next())
}
