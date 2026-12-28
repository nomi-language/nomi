//! The recorded runs the engine is held to: images, the transcript the Go
//! engine printed from them, and its exit status (`TestIRImage_Export` in
//! internal/vm writes them).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use nomi_host::{Display, FileSystem, Locales};
use nomi_rt::{Halt, Shared};

use crate::json::Json;
use crate::output::Output;
use crate::program::Program;
use crate::run::{ended, run_on, Ran};
use crate::schedule::{Pace, Stop};
use crate::suite::{run_tests, Unit};
use crate::world::{since_1970, Host};

pub struct Record {
    /// Its population and its id there, `tour/files.md:L106`.
    pub id: String,
    pub population: String,
    /// `program` runs `main`. `report` runs tests.
    pub kind: String,
    /// The status it exits with.
    pub exit: i32,
    /// The path a report names before each test, or "".
    label: String,
    /// What the environment holds for the run.
    env: Vec<(String, String)>,
    /// The images, in the order they run, and whether the `main` of each does.
    images: Vec<(PathBuf, bool)>,
    /// Whether the program lists the locales it is in. One that does not is
    /// in all of them.
    lists_locales: bool,
    /// The files in memory that each image starts from, or `None` when it
    /// runs over the disk.
    files: Option<Files>,
    /// How many ticks the display it draws on is open for, when it has one.
    ticks: Option<u64>,
    dir: PathBuf,
}

struct Files {
    cwd: String,
    /// Each by its path.
    held: Vec<(String, Vec<u8>)>,
}

impl Files {
    fn file_system(&self) -> Shared<FileSystem> {
        FileSystem::memory(&self.cwd, since_1970(), &self.held)
    }
}

/// The variable that says which environment a program runs in.
const ENV: &str = "NOMI_ENV";

impl Record {
    /// Reads the record a directory holds.
    pub fn read(dir: &Path) -> Result<Record, String> {
        let path = dir.join("manifest.json");
        let at = |e: String| format!("{}: {e}", path.display());
        let text = std::fs::read_to_string(&path).map_err(|e| at(e.to_string()))?;
        let manifest = Json::parse(&text).map_err(at)?;
        let missing = |name: &str| at(format!("no {name}"));
        let text = |of: &Json, name: &str| {
            let field = of.get(name).and_then(Json::str);
            field.map(str::to_owned).ok_or_else(|| missing(name))
        };
        let population = text(&manifest, "population")?;
        let env = manifest.get("env").and_then(Json::members).unwrap_or(&[]);
        let env = env.iter().map(|(name, value)| {
            let value = value.str().ok_or_else(|| missing(name))?;
            Ok((name.clone(), value.to_owned()))
        });
        let images = manifest.get("images").and_then(Json::items);
        let images = images
            .ok_or_else(|| missing("images"))?
            .iter()
            .map(|image| {
                let main = image.get("run_main").and_then(Json::bool);
                let main = main.ok_or_else(|| missing("run_main"))?;
                Ok((dir.join(text(image, "file")?), main))
            });
        let files = match manifest.get("files") {
            Some(files @ Json::Object(_)) => {
                let (root, names) = (text(files, "root")?, files.get("names"));
                let names = names
                    .and_then(Json::items)
                    .ok_or_else(|| missing("names"))?;
                let held = names.iter().map(|name| {
                    let name = name.str().ok_or_else(|| missing("names"))?;
                    let path = dir.join("files").join(name);
                    let data = std::fs::read(&path);
                    let data = data.map_err(|e| format!("{}: {e}", path.display()))?;
                    Ok((format!("{root}/{name}"), data))
                });
                Some(Files {
                    cwd: text(files, "cwd")?,
                    held: held.collect::<Result<_, String>>()?,
                })
            }
            _ => None,
        };
        let ticks = manifest.get("display").and_then(|d| d.get("ticks"));
        let ticks = ticks.map(|ticks| {
            let ticks = ticks.int().and_then(|ticks| u64::try_from(ticks).ok());
            ticks.ok_or_else(|| missing("ticks"))
        });
        Ok(Record {
            files,
            ticks: ticks.transpose()?,
            id: format!("{population}/{}", text(&manifest, "id")?),
            population,
            kind: text(&manifest, "kind")?,
            exit: manifest
                .get("exit")
                .and_then(Json::int)
                .ok_or_else(|| missing("exit"))?,
            label: text(&manifest, "label")?,
            env: env.collect::<Result<_, String>>()?,
            images: images.collect::<Result<_, String>>()?,
            lists_locales: manifest.get("locales").is_some_and(|l| l.items().is_some()),
            dir: dir.to_owned(),
        })
    }

    /// The transcript it must print.
    pub fn expected(&self) -> Result<String, String> {
        let path = self.dir.join("expected.txt");
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Runs it from the start, each image for at most `steps` instructions.
    /// The process's environment becomes the one the record was made in.
    pub fn run(&self, steps: u64, pace: impl Into<Pace>) -> Result<Ran, String> {
        std::env::remove_var(ENV);
        for (name, value) in &self.env {
            std::env::set_var(name, value);
        }
        let mut units = Vec::new();
        for (path, main) in &self.images {
            let image = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            match Program::load(&image) {
                Ok(mut program) => {
                    program.read_locales_with(match self.lists_locales {
                        true => |_| Err(Halt::unsupported("locales a record's image leaves out")),
                        false => |_| every_locale(),
                    });
                    units.push(Unit {
                        program: Shared::new(program),
                        main: *main,
                        files: match &self.files {
                            Some(files) => files.file_system(),
                            None => FileSystem::disk(None),
                        },
                        display: self.ticks.map(Display::idle),
                    })
                }
                Err(halt) => {
                    return Ok(Ran {
                        outcome: ended(Stop::Halt(halt)),
                        output: Output::default(),
                    })
                }
            }
        }
        match (&*self.kind, &units[..]) {
            ("program", [unit]) => {
                let host = Host {
                    files: unit.files.clone(),
                    display: unit.display.clone(),
                    ..Host::default()
                };
                Ok(run_on(&unit.program, steps, pace, host))
            }
            ("report", units) => Ok(run_tests(units, &self.label, steps, pace)),
            (kind, units) => Err(format!("{}: a {kind} of {} images", self.id, units.len())),
        }
    }
}

/// Every locale's data (`cldrfull.Full`), which an image that is in all of
/// them does not repeat.
fn every_locale() -> Result<Arc<Locales>, Halt> {
    static EVERY: OnceLock<Result<Arc<Locales>, String>> = OnceLock::new();
    let read = || {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../internal/cldrfull");
        let mut locales = Locales::default();
        for name in ["root.cldr", "locales.cldr"] {
            let path = dir.join(name);
            let bundle = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            locales.read(&bundle)?;
        }
        Ok(Arc::new(locales))
    };
    EVERY.get_or_init(read).clone().map_err(Halt::malformed)
}
