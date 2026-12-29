//! The recorded runs the engine is held to: images, the transcript the Go
//! engine printed from them, and its exit status (`TestIRImage_Export` in
//! internal/vm writes them).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use nomi_host::{Display, FileSystem, Locales};
use nomi_rt::{Halt, Shared};

use crate::json::Json;
use crate::manifest::{Listed, Manifest};
use crate::program::Program;
use crate::run::{run_on, Outcome, Ran};
use crate::schedule::Pace;
use crate::suite::{run_tests, TestFile, Tested};
use crate::world::{since_1970, Host};

pub struct Record {
    /// Its population and its id there, `tour/files.md:L106`.
    pub id: String,
    pub population: String,
    /// `program` runs `main`. `report` runs tests.
    pub kind: String,
    /// The status it exits with.
    pub exit: i32,
    /// What the environment holds for the run.
    env: Vec<(String, String)>,
    /// The images, in the order they run.
    images: Vec<Listed>,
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
        let manifest = Manifest::read(dir)?;
        let json = &manifest.json;
        let population = manifest.text(json, "population")?;
        let env = json.get("env").and_then(Json::members).unwrap_or(&[]);
        let env = env.iter().map(|(name, value)| {
            let value = value.str().ok_or_else(|| manifest.missing(name))?;
            Ok((name.clone(), value.to_owned()))
        });
        let files = match json.get("files") {
            Some(files @ Json::Object(_)) => {
                let root = manifest.text(files, "root")?;
                let names = files.get("names").and_then(Json::items);
                let names = names.ok_or_else(|| manifest.missing("names"))?;
                let held = names.iter().map(|name| {
                    let name = name.str().ok_or_else(|| manifest.missing("names"))?;
                    let path = dir.join("files").join(name);
                    let data = std::fs::read(&path);
                    let data = data.map_err(|e| format!("{}: {e}", path.display()))?;
                    Ok((format!("{root}/{name}"), data))
                });
                Some(Files {
                    cwd: manifest.text(files, "cwd")?,
                    held: held.collect::<Result<_, String>>()?,
                })
            }
            _ => None,
        };
        let ticks = json.get("display").and_then(|d| d.get("ticks"));
        let ticks = ticks.map(|ticks| {
            let ticks = ticks.int().and_then(|ticks| u64::try_from(ticks).ok());
            ticks.ok_or_else(|| manifest.missing("ticks"))
        });
        let exit = json.get("exit").and_then(Json::int);
        Ok(Record {
            files,
            ticks: ticks.transpose()?,
            id: format!("{population}/{}", manifest.text(json, "id")?),
            population,
            kind: manifest.text(json, "kind")?,
            exit: exit.ok_or_else(|| manifest.missing("exit"))?,
            env: env.collect::<Result<_, String>>()?,
            images: manifest.images()?,
            lists_locales: json.get("locales").is_some_and(|l| l.items().is_some()),
            dir: dir.to_owned(),
        })
    }

    /// The transcript it must print.
    pub fn expected(&self) -> Result<Vec<u8>, String> {
        let path = self.dir.join("expected.txt");
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Runs it from the start, each image for at most `steps` instructions.
    /// The process's environment becomes the one the record was made in.
    pub fn run(&self, steps: u64, pace: impl Into<Pace>) -> Result<Ran, String> {
        std::env::remove_var(ENV);
        for (name, value) in &self.env {
            std::env::set_var(name, value);
        }
        let mut units = Vec::new();
        for image in &self.images {
            let lists = self.lists_locales;
            let locales = |program: &mut Program| {
                program.read_locales_with(move || match lists {
                    true => Err(Halt::unsupported("locales a record's image leaves out")),
                    false => every_locale(),
                });
            };
            let mut unit = match image.load(locales)? {
                Ok(unit) => unit,
                Err(halt) => return Ok(Ran::stopped(halt)),
            };
            if let Some(files) = &self.files {
                unit.files = files.file_system();
            }
            unit.display = self.ticks.map(Display::idle);
            units.push(unit);
        }
        match (&*self.kind, units) {
            ("program", units) if units.len() == 1 => {
                let unit = &units[0];
                let host = Host {
                    files: unit.files.clone(),
                    display: unit.display.clone(),
                    ..Host::default()
                };
                Ok(run_on(&unit.program, steps, pace, host))
            }
            ("report", units) => {
                let files: Vec<_> = units.into_iter().map(TestFile::Image).collect();
                let Tested { mut ran, blocked } = run_tests(&files, None, steps, pace);
                // Its report is not the one the Go engine wrote.
                if let Some(what) = blocked {
                    ran.outcome = Outcome::Unsupported(what);
                }
                Ok(ran)
            }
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
