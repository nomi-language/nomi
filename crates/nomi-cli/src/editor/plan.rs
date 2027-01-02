//! The steps of one install or uninstall.

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nomi_compile::command::say;
use nomi_host::words;
use nomi_project::files::{joined, slashed};
use nomi_vm::Standard;

use super::places::{is_there, MARKER};
use crate::version::name;

#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Says the steps and takes none.
    pub is_dry: bool,
    /// Replaces an extension of Zed that `nomi` did not write.
    pub is_forced: bool,
}

/// An error is why there are no steps.
pub type Planned = Result<(), String>;

#[derive(Default)]
pub struct Plan {
    pub options: Options,
    steps: Vec<Step>,
    /// What the steps leave undone, which is said after them.
    pub undone: Option<String>,
    /// What is said when there are no steps.
    pub nothing: String,
    /// What is said after the steps, once they are taken.
    pub note: &'static str,
}

enum Step {
    Write(PathBuf, Cow<'static, [u8]>),
    Remove(PathBuf),
    /// A command, as it is shown, and what runs it.
    Run(String, Box<dyn FnOnce() -> Planned>),
}

impl Plan {
    pub fn write(&mut self, path: PathBuf, text: impl Into<Cow<'static, [u8]>>) {
        self.steps.push(Step::Write(path, text.into()));
    }

    /// Writes each file below `dir`.
    pub fn write_all(
        &mut self,
        files: impl Iterator<Item = (&'static str, &'static [u8])>,
        dir: &Path,
    ) {
        files.for_each(|x| self.write(joined(dir, x.0), x.1));
    }

    /// Writes the version into the marker in `dir`.
    pub fn mark(&mut self, dir: &Path) {
        self.write(dir.join(MARKER), format!("{}\n", name()).into_bytes());
    }

    /// Removes what is at `path` now, a directory with all that is in it.
    pub fn remove_if_there(&mut self, path: PathBuf) {
        if is_there(&path) {
            self.remove(path);
        }
    }

    pub fn remove(&mut self, path: PathBuf) {
        self.steps.push(Step::Remove(path));
    }

    pub fn run(&mut self, program: PathBuf, args: Vec<String>) {
        let line = shown(&program, &args);
        self.run_as(line, move || command(&program, &args, None));
    }

    /// Runs `run`, which is a command that is shown as `line`.
    pub fn run_as(&mut self, line: String, run: impl FnOnce() -> Planned + 'static) {
        self.steps.push(Step::Run(line, Box::new(run)));
    }
}

/// Takes the steps that `plan` adds.
pub fn carry_out(plan: fn(&mut Plan) -> Planned, options: Options) -> Planned {
    let mut all = Plan {
        options,
        ..Plan::default()
    };
    plan(&mut all)?;
    all.take()
}

impl Plan {
    /// Takes the steps, and says each.
    pub fn take(self) -> Planned {
        let all = self;
        let options = all.options;
        let tell = |text: &str| say(Standard::Output, text);
        if all.steps.is_empty() && all.undone.is_none() {
            tell(&all.nothing);
            return Ok(());
        }
        for step in all.steps {
            match step {
                Step::Write(path, _) if options.is_dry => {
                    tell(&format!("would write {}", slashed(&path)));
                }
                Step::Remove(path) if options.is_dry => {
                    tell(&format!("would remove {}", slashed(&path)));
                }
                Step::Run(line, _) if options.is_dry => tell(&format!("would run {line}")),
                Step::Write(path, text) => {
                    let dir = path.parent().unwrap_or(&path);
                    fs::create_dir_all(dir).map_err(|x| failed("mkdir", dir, &x))?;
                    fs::write(&path, text).map_err(|x| failed("open", &path, &x))?;
                    tell(&format!("wrote {}", slashed(&path)));
                }
                Step::Remove(path) => {
                    let is_dir = path.symlink_metadata().is_ok_and(|x| x.is_dir());
                    let removed = match is_dir {
                        true => fs::remove_dir_all(&path),
                        // Windows removes a link to a directory as a directory.
                        false => fs::remove_file(&path)
                            .or_else(|why| fs::remove_dir(&path).map_err(|_| why)),
                    };
                    removed.map_err(|x| failed("remove", &path, &x))?;
                    tell(&format!("removed {}", slashed(&path)));
                }
                Step::Run(line, run) => {
                    tell(&format!("run {line}"));
                    run()?;
                }
            }
        }
        if !all.note.is_empty() && !options.is_dry {
            tell(all.note);
        }
        all.undone.map_or(Ok(()), Err)
    }
}

pub fn failed(what: &str, path: &Path, why: &io::Error) -> String {
    format!("{what} {}: {}", slashed(path), words(why))
}

fn shown(program: &Path, args: &[String]) -> String {
    let name = program.file_name().unwrap_or_default();
    format!("{} {}", name.display(), args.join(" "))
}

/// Runs `program` with all that it prints on the standard output, and with
/// `config` as the directory of configurations when it is given.
pub fn command(program: &Path, args: &[String], config: Option<&Path>) -> Planned {
    let failed = |why: String| format!("{}: {why}", shown(program, args));
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stderr(io::stdout());
    command.envs(config.map(|x| ("XDG_CONFIG_HOME", x)));
    // A `nomi` started by `cargo run` carries cargo's variables, and `hx` looks
    // for its runtime directory under `CARGO_MANIFEST_DIR` when that is set.
    command.env_remove("CARGO_MANIFEST_DIR");
    let status = command.status().map_err(|why| failed(words(&why)))?;
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(failed(format!("exit status {code}"))),
        None => Err(failed(status.to_string())),
    }
}
