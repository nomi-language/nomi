//! The images a `manifest.json` lists, beside it (internal/rustengine writes
//! it for `nomi test`, and `TestIRImage_Export` for a record).

use std::path::{Path, PathBuf};
use std::time::Duration;

use nomi_host::FileSystem;
use nomi_rt::{Halt, Shared};

use crate::json::Json;
use crate::output::Output;
use crate::program::Program;
use crate::run::Ran;
use crate::schedule::Clock;
use crate::stopper::Stopper;
use crate::suite::{run_tests, TestFile, Unit};

/// A manifest as it is read.
pub(crate) struct Manifest {
    pub(crate) json: Json,
    path: PathBuf,
}

/// One image a manifest lists.
pub(crate) struct Listed {
    path: PathBuf,
    /// It is no image, but what the report says of a file that did not load.
    failed: bool,
    main: bool,
    label: String,
    cwd: Option<String>,
}

impl Manifest {
    pub(crate) fn read(dir: &Path) -> Result<Manifest, String> {
        let path = dir.join("manifest.json");
        let at = |e: String| format!("{}: {e}", path.display());
        let text = std::fs::read_to_string(&path).map_err(|e| at(e.to_string()))?;
        let json = Json::parse(&text).map_err(at)?;
        Ok(Manifest { json, path })
    }

    /// The error of a manifest without a field it needs.
    pub(crate) fn missing(&self, name: &str) -> String {
        format!("{}: no {name}", self.path.display())
    }

    /// The text a part of it holds under a name.
    pub(crate) fn text(&self, of: &Json, name: &str) -> Result<String, String> {
        let field = of.get(name).and_then(Json::str);
        field.map(str::to_owned).ok_or_else(|| self.missing(name))
    }

    /// The images, in the order they run.
    pub(crate) fn images(&self) -> Result<Vec<Listed>, String> {
        let images = self.json.get("images").and_then(Json::items);
        let images = images.ok_or_else(|| self.missing("images"))?.iter();
        let listed = images.map(|image| {
            let main = image.get("run_main").and_then(Json::bool);
            Ok(Listed {
                path: self.path.with_file_name(self.text(image, "file")?),
                failed: image.get("failed").and_then(Json::bool).unwrap_or(false),
                main: main.ok_or_else(|| self.missing("run_main"))?,
                label: self.text(image, "label")?,
                cwd: image.get("cwd").and_then(Json::str).map(str::to_owned),
            })
        });
        listed.collect()
    }
}

impl Listed {
    fn read(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.path).map_err(|e| format!("{}: {e}", self.path.display()))
    }

    /// Loads it, to run over the disk once `change` has seen the program.
    pub(crate) fn load(
        &self,
        change: impl FnOnce(&mut Program),
    ) -> Result<Result<Unit, Halt>, String> {
        Ok(Program::load(&self.read()?).map(|mut program| {
            change(&mut program);
            Unit {
                program: Shared::new(program),
                main: self.main,
                label: self.label.clone(),
                files: FileSystem::disk(self.cwd.clone()),
                display: None,
                stopper: Stopper::default(),
            }
        }))
    }
}

/// Runs the tests of the images that the manifest in `dir` lists, by the
/// machine's clock, and prints one report of them all.
pub fn run_listed_tests(dir: &Path) -> Result<Ran, String> {
    let manifest = Manifest::read(dir)?;
    let limit = manifest.json.get("case_limit_ms");
    let limit = limit.map(|limit| {
        let limit = limit.int().and_then(|limit| u64::try_from(limit).ok());
        limit.ok_or_else(|| manifest.missing("case_limit_ms"))
    });
    let limit = limit.transpose()?.map(Duration::from_millis);
    let mut files = Vec::new();
    for listed in manifest.images()? {
        if listed.failed {
            files.push(TestFile::Failed(listed.read()?));
            continue;
        }
        match listed.load(|_| {})? {
            Ok(unit) => files.push(TestFile::Image(unit)),
            Err(halt) => return Ok(Ran::stopped(halt)),
        }
    }
    Ok(run_tests(&files, limit, u64::MAX, Clock::Real).ran)
}

impl Ran {
    /// A run that did not start.
    pub(crate) fn stopped(halt: Halt) -> Ran {
        Ran {
            outcome: halt.into(),
            output: Output::default(),
        }
    }
}
