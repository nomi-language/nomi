//! The recorded runs the engine is held to: images, the transcript the Go
//! engine printed from them, and its exit status (`TestIRImage_Export` in
//! internal/vm writes them).

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::output::Output;
use crate::program::Program;
use crate::run::{ended, run, Ran};
use crate::schedule::{Clock, Stop};
use crate::suite::{run_tests, Unit};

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
    dir: PathBuf,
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
        Ok(Record {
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
    pub fn run(&self, steps: u64, clock: Clock) -> Result<Ran, String> {
        std::env::remove_var(ENV);
        for (name, value) in &self.env {
            std::env::set_var(name, value);
        }
        let mut units = Vec::new();
        for (path, main) in &self.images {
            let image = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            match Program::load(&image) {
                Ok(program) => units.push(Unit {
                    program,
                    main: *main,
                }),
                Err(halt) => {
                    return Ok(Ran {
                        outcome: ended(Stop::Halt(halt)),
                        output: Output::default(),
                    })
                }
            }
        }
        match (&*self.kind, &units[..]) {
            ("program", [unit]) => Ok(run(&unit.program, steps, clock)),
            ("report", units) => Ok(run_tests(units, &self.label, steps, clock)),
            (kind, units) => Err(format!("{}: a {kind} of {} images", self.id, units.len())),
        }
    }
}
