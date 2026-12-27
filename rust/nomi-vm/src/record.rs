//! The recorded programs the engine is held to: an image, the transcript the
//! Go engine printed from it, and its exit status (`TestIRImage_Export` in
//! internal/vm writes them).

use std::path::{Path, PathBuf};

use nomi_rt::Halt;

use crate::json::Json;
use crate::output::Output;
use crate::program::Program;
use crate::run::{run, Outcome, Run};

pub struct Record {
    /// Its population and its id there, `tour/files.md:L106`.
    pub id: String,
    pub population: String,
    /// `program` runs `main`. `report` runs tests.
    pub kind: String,
    /// The status it exits with.
    pub exit: i32,
    dir: PathBuf,
}

impl Record {
    /// Reads the record a directory holds.
    pub fn read(dir: &Path) -> Result<Record, String> {
        let path = dir.join("manifest.json");
        let at = |e: String| format!("{}: {e}", path.display());
        let text = std::fs::read_to_string(&path).map_err(|e| at(e.to_string()))?;
        let manifest = Json::parse(&text).map_err(at)?;
        let text = |name: &str| {
            let field = manifest.get(name).and_then(Json::str);
            field
                .map(str::to_owned)
                .ok_or_else(|| at(format!("no {name}")))
        };
        let population = text("population")?;
        Ok(Record {
            id: format!("{population}/{}", text("id")?),
            population,
            kind: text("kind")?,
            exit: manifest
                .get("exit")
                .and_then(Json::int)
                .ok_or_else(|| at("no exit".to_owned()))?,
            dir: dir.to_owned(),
        })
    }

    /// The transcript it must print.
    pub fn expected(&self) -> Result<String, String> {
        let path = self.dir.join("expected.txt");
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Runs it from the start for at most `steps` instructions.
    pub fn run(&self, steps: u64) -> Result<Run, String> {
        let ended = |outcome| Run {
            outcome,
            output: Output::default(),
        };
        if self.kind != "program" {
            let what = format!("record kind {}", self.kind);
            return Ok(ended(Outcome::Unsupported(what)));
        }
        let path = self.dir.join("image.bin");
        let image = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(match Program::load(&image) {
            Ok(program) => run(&program, steps),
            Err(Halt::Unsupported(what)) => ended(Outcome::Unsupported(what)),
            Err(Halt::Malformed(what)) => ended(Outcome::MachineError(what)),
            Err(Halt::Fault(fault)) => ended(Outcome::MachineError(fault.to_string())),
        })
    }
}
