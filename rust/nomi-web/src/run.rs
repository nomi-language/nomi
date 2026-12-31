//! Compiles a block and runs it (`runSource`, `finish` and `tool` in
//! cmd/nomi-wasm).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use nomi_check::render::Report;
use nomi_compile::cases::declares;
use nomi_compile::command::program::{checked, For, Unmade};
use nomi_compile::load::{self, Loaded, Question, Reading, Unread};
use nomi_compile::std::{locale_data, shared};
use nomi_host::{Display, FileSystem, Standard};
use nomi_project::Settings;
use nomi_report::{Case, Reporter};
use nomi_syntax::ast::NodeKind;
use nomi_syntax::token::Pos;
use nomi_vm::{run_on, run_unit, Cases, Clock, Host, Outcome, Program, Unit};
use serde_json::{json, Value};

use crate::block::{sections, with_sections, Block, ROOT};
use crate::input;
use crate::reference::{loaded, TEST};
use crate::screen::Recorder;

/// The root of the file system that a block's program finds
/// (`BlockRoot` in vmhost).
const WORK: &str = "/work";

/// The host function that is given a sound alone.
const PLAY: &str = "canvas/host.play";

/// What a run is called on the page when it did not go well: the part of it
/// that failed.
#[derive(Clone, Copy)]
pub enum Stage {
    Compile,
    Run,
    Tests,
}

/// What the page shows of a run.
pub fn answer(output: &[u8], error: &str, stage: Option<Stage>) -> Value {
    let mut out = json!({"output": String::from_utf8_lossy(output), "error": error});
    if let Some(stage) = stage {
        out["stage"] = match stage {
            Stage::Compile => "compile",
            Stage::Run => "run",
            Stage::Tests => "tests",
        }
        .into();
    }
    out
}

/// The answer for a block that has no program.
pub fn refused(why: &str) -> Value {
    answer(b"", why, Some(Stage::Compile))
}

/// How the site's program reads the files of a block that is below `root`.
pub fn reading(root: &Path, takes_broken: bool) -> Reading<'_> {
    Reading {
        settings: Settings::of_command(locale_data),
        bound: Some(root),
        text: &|path| std::fs::read_to_string(path),
        takes_broken,
        kept: None,
    }
}

/// A file of the block that is below `root`, as what is said of it names it.
pub fn named(root: &Path, path: &Path) -> String {
    let below = path.strip_prefix(root).unwrap_or(path);
    below.display().to_string()
}

/// One program of a block: the one it runs, or a test file's.
pub struct Made {
    pub program: Arc<Program>,
    pub has_main: bool,
    pub has_tests: bool,
    /// Whether it reads what is held at a tick, as a game does.
    pub reads_input: bool,
    /// What of it the compiler does not lower. It fails where a run comes to
    /// it.
    pub missing: Vec<Report>,
    /// The files that its `embed` declarations name. The compiler read them.
    embedded: BTreeSet<String>,
    /// Whether what its `main` or its boot fails with says the status.
    exits: bool,
    /// The host functions of std's `canvas/host` and `compiler` that it calls.
    crossings: BTreeSet<String>,
}

fn load_entry(root: &Path, path: &Path, is_alone: bool) -> Result<Loaded, Unmade> {
    let loaded = load::starting_in(shared(), &[path.to_path_buf()], &reading(root, false));
    let loaded = loaded.map(|mut loaded| {
        loaded.sources.is_loose = is_alone;
        loaded
    });
    loaded.map_err(|why| match why {
        // A text that is no file is said to be wrong at a line of it, the first.
        Unread::Refused(_, all) if is_alone => {
            let first = all.first().map(|x| {
                let Pos { line, col } = x.pos;
                format!("line {line}, col {col}: {}", x.message)
            });
            Unmade::Other(first.unwrap_or_default())
        }
        Unread::Refused(_, all) => Unmade::Errors(all),
        Unread::Project(_, of) => Unmade::Errors(vec![*of]),
        Unread::Disk(why) => Unmade::Other(why),
    })
}

/// The program that starts in the file at `path`. It is held to the lists of
/// its `nomi.toml` as `nomi check` holds it. `is_alone` is for the text of a
/// block with no files.
fn made(root: &Path, path: &Path, is_alone: bool) -> Result<Made, String> {
    let made = load_entry(root, path, is_alone).and_then(|x| Made::of(x, root));
    made.map_err(|x| x.lines().replace(&format!("{}/", root.display()), ""))
}

impl Made {
    /// The program that was read, where each file is named from `root`.
    pub fn of(loaded: Loaded, root: &Path) -> Result<Made, Unmade> {
        let checked = checked(loaded)?;
        let asked = checked.loaded.basis.asked.all().into_iter();
        let embedded = asked.filter(|x| x.0 == Question::Stamp);
        let sources = &checked.loaded.sources;
        let tree = sources.entry.map(|x| &sources[x].tree);
        let is_main = |x: &NodeKind| matches!(x, NodeKind::FuncDef(x) if &*x.name == "main");
        let has_main = tree.is_some_and(|x| x.iter().any(|x| is_main(&x.kind)));
        let has_tests = tree.is_some_and(|x| declares(x));
        let reads_input = input::is_read(&checked.program, sources);
        let (image, missing) = checked.image(&|x| named(root, x), For::Check)?;
        let names = image.image.strings.iter();
        let is_kept = |x: &&str| x.starts_with("canvas/host.") || x.starts_with("compiler.");
        let crossings = names.filter_map(|x| str::from_utf8(x).ok()).filter(is_kept);
        let crossings = crossings.map(str::to_string).collect();
        let entry = image.image.entry.map(|x| &image.image[x]);
        let exits = entry.is_some_and(|x| x.main_exit || x.boot_decl.exit);
        let region = image.region()?;
        let program = Program::of(image.image, &region);
        let program = program.map_err(|halt| Outcome::from(halt).end().1.unwrap_or_default())?;
        Ok(Made {
            program: Arc::new(program),
            has_main,
            has_tests,
            reads_input,
            missing: missing.into_iter().map(|x| x.error).collect(),
            embedded: embedded.map(|x| named(root, &x.1)).collect(),
            exits,
            crossings,
        })
    }
}

/// A block with each of its programs, the one it runs first.
pub struct Ready {
    pub block: Block,
    programs: Vec<Made>,
    /// Each file system that a run of it was given.
    given: RefCell<Vec<Arc<FileSystem>>>,
}

impl Ready {
    /// The block of `source`, whose files are written below `root`.
    pub fn of(root: &Path, source: &str) -> Result<Ready, String> {
        let is_alone = sections(source).is_empty();
        Ready::of_block(root, Block::read(source)?, is_alone)
    }

    /// `block`, which `is_alone` when its source names no files.
    pub fn of_block(root: &Path, block: Block, is_alone: bool) -> Result<Ready, String> {
        if let Some(why) = &block.refused {
            return Err(why.clone());
        }
        let failed = |why: std::io::Error| format!("the block's files are not written: {why}");
        block.write(root).map_err(failed)?;
        let entries = std::iter::once(&block.entry).chain(&block.tests);
        let programs = entries.map(|x| made(root, &root.join(x), is_alone));
        let programs = programs.collect::<Result<_, _>>()?;
        Ok(Ready::with(block, programs))
    }

    fn with(block: Block, programs: Vec<Made>) -> Ready {
        let given = RefCell::default();
        Ready {
            block,
            programs,
            given,
        }
    }

    pub fn main(&self) -> &Made {
        &self.programs[0]
    }

    pub fn programs(&self) -> &[Made] {
        &self.programs
    }

    pub fn has_main(&self) -> bool {
        self.main().has_main
    }

    pub fn has_tests(&self) -> bool {
        self.programs.iter().any(|x| x.has_tests)
    }

    /// Whether its program calls a host function that `is` says.
    pub fn calls(&self, is: impl Fn(&str) -> bool) -> bool {
        self.main().crossings.iter().any(|x| is(x))
    }

    /// Whether a run of its program draws, and whether it hands over a sound
    /// alone (`Presents` in vmhost/display.go).
    pub fn presents(&self) -> (bool, bool) {
        let draws = self.calls(|x| x.starts_with("canvas/") && x != PLAY);
        (draws, self.calls(|x| x == PLAY))
    }

    /// Runs its `main`, and answers what that wrote, why it failed when it
    /// did, and what it showed.
    pub fn run(&self) -> (Vec<u8>, Option<String>, Recorder) {
        let written = Written::default();
        let recorder = Recorder::of(written.clone());
        if !self.has_main() {
            return (Vec::new(), None, recorder);
        }
        let host = written.host(self.files(), Display::on(recorder.clone()));
        let ran = run_on(&self.main().program, u64::MAX, Clock::Real, host);
        let (output, stopped) = written.ended(self.main(), &ran.outcome);
        (output, stopped, recorder)
    }

    /// The file system that a run starts from.
    pub fn files(&self) -> Arc<FileSystem> {
        self.files_with(&self.block.data())
    }

    fn files_with(&self, files: &BTreeMap<String, Vec<u8>>) -> Arc<FileSystem> {
        let cwd = format!("{WORK}/{}", self.block.dir);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |x| x.as_nanos() as i64);
        let files = files.iter();
        let files: Vec<_> = files
            .map(|(path, data)| (format!("{WORK}/{path}"), data.clone()))
            .collect();
        let files = FileSystem::memory(cwd.trim_end_matches('/'), now, &files);
        self.given.borrow_mut().push(files.clone());
        files
    }

    /// The files whose contents were read so far, by the compiler for an
    /// `embed` and by the runs of its programs. Those of the block are named as
    /// it names them.
    pub fn read(&self) -> BTreeSet<String> {
        let embedded = self.programs.iter().flat_map(|x| x.embedded.clone());
        let given = self.given.borrow();
        let opened = given.iter().flat_map(|x| x.read());
        let opened = opened.map(|x| named(Path::new(WORK), Path::new(&x)));
        embedded.chain(opened).collect()
    }

    /// What its tests say when all of them pass, or what they say, with
    /// whether they do. What they print outside a test goes to `output`.
    pub fn tests(&self, output: &mut Vec<u8>) -> Result<(String, bool), String> {
        let mut cases: Vec<Case> = Vec::new();
        for made in self.programs.iter().filter(|x| x.has_tests) {
            let unit = Unit {
                program: made.program.clone(),
                main: false,
                label: String::new(),
                files: self.files(),
                display: Some(Display::on(Recorder::default())),
                stopper: Default::default(),
            };
            let ran = run_unit(&unit, None, None, u64::MAX, Clock::Real);
            let ran = ran.map_err(|x| x.outcome.end().1.unwrap_or_default())?;
            output.extend(ran.output.stdout);
            output.extend(ran.output.stderr);
            cases.extend(ran.cases);
        }
        if cases.is_empty() {
            return Ok((String::new(), true));
        }
        Ok(report(&cases))
    }

    /// The answer for a run that printed `output`, and `stopped` when it
    /// failed, once its tests have run.
    pub fn finish(&self, mut output: Vec<u8>, stopped: Option<String>) -> Value {
        let (mut report, passed) = match self.tests(&mut output) {
            Ok(of) => of,
            Err(why) => (why, false),
        };
        if !report.is_empty() && (passed || stopped.is_some()) {
            report.push('\n');
            output.extend(std::mem::take(&mut report).bytes());
        }
        match stopped {
            Some(why) => answer(&output, &why, Some(Stage::Run)),
            None if !report.is_empty() => answer(&output, &report, Some(Stage::Tests)),
            None => answer(&output, "", None),
        }
    }
}

/// The report of `cases`, and whether all of them passed.
pub fn report(cases: &[Case]) -> (String, bool) {
    let mut report = Vec::new();
    let mut reporter = Reporter::new(&mut report, false);
    reporter.cases("", cases);
    let failed = reporter.summary();
    let is_blocked = cases.iter().any(|x| x.blocked.is_some());
    let report = String::from_utf8_lossy(&report);
    (
        report.trim_end_matches('\n').to_string(),
        !failed && !is_blocked,
    )
}

/// What a program wrote, on its output and its standard error as one, which is
/// how the page shows them.
#[derive(Clone, Default)]
pub struct Written(Arc<Mutex<(Vec<u8>, usize)>>);

impl Written {
    fn held(&self) -> MutexGuard<'_, (Vec<u8>, usize)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a run around a program with this output is given of it.
    pub fn host(&self, files: Arc<FileSystem>, display: Arc<Display>) -> Host {
        let to = self.clone();
        Host {
            files,
            display: Some(display),
            output: Some(Box::new(move |on, octets| {
                let mut held = to.held();
                let start = held.0.len();
                held.0.extend_from_slice(octets);
                if on == Standard::Error {
                    held.1 = start;
                }
            })),
            ..Host::default()
        }
    }

    /// What was written, and why the program, which was `made`, failed when it
    /// did. The engine writes that last, on the standard error.
    pub fn ended(&self, made: &Made, outcome: &Outcome) -> (Vec<u8>, Option<String>) {
        let (mut all, last) = std::mem::take(&mut *self.held());
        let why = match outcome {
            Outcome::Exited(0) => return (all, None),
            Outcome::Exited(status) => {
                let why = all.split_off(last.min(all.len()));
                let why = String::from_utf8_lossy(&why);
                match made.exits {
                    // The page has no other way to show the status.
                    true => format!("{}\nexit status {status}", why.trim_end_matches('\n')),
                    false => why.into_owned(),
                }
            }
            other => other.end().1.unwrap_or_default(),
        };
        (all, Some(why.trim_matches('\n').to_string()))
    }

    /// What was written since this was last asked.
    pub fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.held()).0
    }

    /// How many bytes were written.
    pub(crate) fn len(&self) -> usize {
        self.held().0.len()
    }
}

/// Runs one of the editors of std's reference: `body`, after the imports
/// `context`, as a test of a module.
pub fn reference(module: &str, body: &str, context: &str) -> Value {
    match reference_cases(module, body, context) {
        Err(why) => refused(&why.lines()),
        Ok(ran) => {
            let mut output = [ran.output.stdout, ran.output.stderr].concat();
            for case in &ran.cases {
                output.extend_from_slice(&case.output);
            }
            let (report, passed) = report(&ran.cases);
            if !passed {
                return answer(&output, &report, Some(Stage::Tests));
            }
            output.extend(report.bytes().chain([b'\n']));
            answer(&output, "", None)
        }
    }
}

fn reference_cases(module: &str, body: &str, context: &str) -> Result<Cases, Unmade> {
    let made = Made::of(loaded(module, body, context)?, Path::new(ROOT))?;
    let unit = Unit {
        program: made.program,
        main: false,
        label: String::new(),
        files: FileSystem::memory(WORK, 0, &[]),
        display: Some(Display::on(Recorder::default())),
        stopper: Default::default(),
    };
    let only = Some(vec![TEST.to_string()]);
    let ran = run_unit(&unit, only, None, u64::MAX, Clock::Real);
    ran.map_err(|x| Unmade::Other(x.outcome.end().1.unwrap_or_default()))
}

/// Runs a tool of a package that the block has or names, and answers the
/// block's source with what it wrote (`ToolMarked` in vmhost/tool.go), beside
/// the files whose contents it read ([`Ready::read`]).
pub fn tool(root: &Path, source: &str, package: &str, name: &str) -> (Value, BTreeSet<String>) {
    let read = Block::read(source).and_then(|block| match &block.refused {
        Some(why) => Err(why.clone()),
        None => tool_of(root, &block, package, name).map(|x| (block, x)),
    });
    let (block, made) = match read {
        Ok(read) => read,
        Err(why) => return (refused(&why), BTreeSet::new()),
    };
    let ready = Ready::with(block, vec![made]);
    let written = Written::default();
    let files = ready.files_with(&ready.block.files);
    let host = Host {
        env: vec![("NOMI_TOOL_PACKAGE".to_string(), package.to_string())],
        ..written.host(files.clone(), Display::on(Recorder::default()))
    };
    let ran = run_on(&ready.main().program, u64::MAX, Clock::Real, host);
    let (output, stopped) = written.ended(ready.main(), &ran.outcome);
    if let Some(why) = stopped {
        return (answer(&output, &why, Some(Stage::Run)), ready.read());
    }
    let block = &ready.block;
    let mut changed = BTreeMap::new();
    for (path, data) in files.held() {
        let Some(path) = path.strip_prefix(WORK) else {
            continue;
        };
        let path = path.trim_start_matches('/');
        if block.files.get(path).is_some_and(|x| *x != data) && block.is_own(path) {
            let text = String::from_utf8_lossy(&data).into_owned();
            changed.insert(path.to_string(), text);
        }
    }
    let mut out = answer(&output, "", None);
    out["source"] = with_sections(source, &changed).into();
    out["files"] = json!(changed);
    (out, ready.read())
}

fn tool_of(root: &Path, block: &Block, package: &str, name: &str) -> Result<Made, String> {
    let failed = |why: std::io::Error| format!("the block's files are not written: {why}");
    block.write(root).map_err(failed)?;
    let settings = Settings::of_command(locale_data);
    let of = load::package_root(&root.join(&block.dir), package, &settings)?;
    let of = of.ok_or_else(|| {
        format!(
            "no package {package}: it is neither this package nor a dependency its nomi.toml names"
        )
    })?;
    let file = of.join(format!("tools/{name}.nomi"));
    if !file.is_file() {
        return Err(format!(
            "package {package} has no tool {name}: there is no tools/{name}.nomi"
        ));
    }
    made(root, &file, false)
}

/// Runs a block, with its `main` when `runs_main`.
pub fn run(source: &str, runs_main: bool) -> Value {
    let ready = match Ready::of(Path::new(ROOT), source) {
        Ok(ready) => ready,
        Err(why) => return refused(&why),
    };
    let (output, stopped, recorder) = match runs_main {
        true => ready.run(),
        false => (Vec::new(), None, Recorder::default()),
    };
    let mut out = ready.finish(output, stopped);
    out["seen"] = recorder.json();
    out
}
