//! `nomi-engine-web.wasm`: the engine for one program on a page of its own,
//! which `nomi build --web` writes as `app.wasm` with the program's image in a
//! custom section.
//!
//! A request and its answer are those of `nomi-web` (its documentation, "A
//! request"), and `web/program.mjs` asks them. An instance runs one program:
//!
//! - `program` says what it is: its image is the file [`IMAGE`], its files are
//!   those below [`FILES`], and the request has its arguments and environment.
//! - `picture-start`, `picture-pump` and `picture-end` are `nomi-web`'s, so that
//!   `display.mjs` steps this program as it steps a picture, whether or not it
//!   draws. A step also answers whether the program `reads`, which is when it
//!   waits for standard input, and the `status` of one that is over.
//! - `line` gives it a line of that, or its end.
//! - `files` writes what its file system holds below [`FILES`].
//!
//! Or it has one program whose exported functions the page calls:
//!
//! - `serve` says what it is, as `program` does.
//! - `serve-pump` runs it until it waits. The step in which its start ends has
//!   an `answer`, and so has the one in which a call ends: `ok` is the text of
//!   the JSON it came to, and `error` why it failed.
//! - `exports` lists its exported functions.
//! - `call` starts the call of the one with a `name`, with `args`, the text of
//!   a JSON array, or answers the `error` of a call that cannot be made.
//!
//! A step of either answers the locales whose files the program `fetches`, for
//! `Locale.load`:
//!
//! - `locale` gives it the file of the one with this `tag`, which is the file
//!   [`LOCALE`], or the `error` that the script got in its place.
//!
//! The page's script has a program's files and its image in memory, so they
//! cross as files of WASI and not in the JSON.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use nomi_host::{standard_input_came, FileSystem, LocaleFiles};
use nomi_page::calls::Calls;
use nomi_page::run::Run;
use nomi_vm::{Host, Outcome, Program};
use serde_json::{json, Value};

const IMAGE: &str = "/app.image";
const FILES: &str = "/files";
const LOCALE: &str = "/locale";

/// The working directory of the program.
const WORK: &str = "/work";

/// Standard input, which the page gives a line at a time.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Given>>);

#[derive(Default)]
struct Given {
    rest: VecDeque<u8>,
    is_over: bool,
    /// Whether the program waits for more.
    is_asked: bool,
}

impl Lines {
    fn held(&self) -> MutexGuard<'_, Given> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives the program more to read, or says that there is no more.
    fn give(&self, text: Option<&str>) {
        let mut given = self.held();
        given.is_asked = false;
        given.is_over = text.is_none();
        given.rest.extend(text.unwrap_or_default().bytes());
        drop(given);
        standard_input_came();
    }
}

impl Read for Lines {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut given = self.held();
        if given.rest.is_empty() && !given.is_over {
            given.is_asked = true;
            return Err(ErrorKind::WouldBlock.into());
        }
        given.rest.read(into)
    }
}

struct Page {
    run: Run,
    files: Arc<FileSystem>,
    input: Lines,
    locales: Arc<LocaleFiles>,
}

/// The one program of an instance.
enum Loaded {
    Runs(Page),
    Serves(Calls, Arc<LocaleFiles>),
}

impl Loaded {
    /// Gives the program the file of a locale, or why there is none.
    fn locale(&self, tag: &str, error: Option<&str>) {
        let locales = match self {
            Loaded::Runs(page) => &page.locales,
            Loaded::Serves(_, locales) => locales,
        };
        let file = match error {
            Some(why) => Err(why.to_string()),
            None => std::fs::read(LOCALE).map_err(|why| why.to_string()),
        };
        locales.came(tag, file);
    }
}

thread_local! {
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
}

/// Makes the program ready for its first step.
fn program(asked: &Value) -> Result<Loaded, String> {
    let texts = |name: &str| {
        let all = asked[name].as_array().into_iter().flatten();
        all.filter_map(|x| x.as_str().map(str::to_string))
    };
    let failed = |why: std::io::Error| format!("the program is not read: {why}");
    let image = std::fs::read(IMAGE).map_err(failed)?;
    let program = Program::load(&image);
    let program = program.map_err(|halt| Outcome::from(halt).end().1.unwrap_or_default())?;
    let mut held = Vec::new();
    for (i, path) in texts("files").enumerate() {
        let data = std::fs::read(Path::new(FILES).join(i.to_string())).map_err(failed)?;
        let path = Path::new(WORK).join(path).to_string_lossy().into_owned();
        held.push((path, data));
    }
    // What WASI gives beside this is the zone of the browser's clocks.
    for (name, value) in asked["env"].as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        if !name.is_empty() && !name.contains(['=', '\0']) && !value.contains('\0') {
            std::env::set_var(name, value);
        }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let files = FileSystem::memory(WORK, now.map_or(0, |x| x.as_nanos() as i64), &held);
    let input = Lines::default();
    if let Some(text) = asked["input"].as_str() {
        input.give(Some(text));
    }
    if asked["reads"] != true {
        input.give(None);
    }
    let locales = Arc::<LocaleFiles>::default();
    let host = Host {
        locale_files: Some(locales.clone()),
        input: Box::new(input.clone()),
        files: files.clone(),
        args: texts("args").collect(),
        ..Host::default()
    };
    let program = Arc::new(program);
    if asked["op"] == "serve" {
        return Ok(Loaded::Serves(Calls::start(program, host), locales));
    }
    let run = Run::start(program, asked["draws"] == true, host);
    Ok(Loaded::Runs(Page {
        run,
        files,
        input,
        locales,
    }))
}

impl Page {
    fn step(&mut self, input: &Value) -> Value {
        let (mut out, outcome) = self.run.step(input);
        if let Some(outcome) = outcome {
            let (status, why) = outcome.end();
            out["status"] = status.into();
            out["error"] = why.unwrap_or_default().into();
        }
        out["reads"] = self.input.held().is_asked.into();
        out["fetches"] = self.locales.wanted().into();
        out["shown"] = self.run.shown();
        out
    }

    /// Writes each file that the program's file system holds and answers their
    /// paths, those below its working directory from there.
    fn files(&self) -> Result<Vec<String>, std::io::Error> {
        std::fs::create_dir_all(FILES)?;
        let mut paths = Vec::new();
        for (i, (path, data)) in self.files.held().into_iter().enumerate() {
            std::fs::write(Path::new(FILES).join(i.to_string()), data)?;
            let below = path.strip_prefix(WORK).and_then(|x| x.strip_prefix('/'));
            paths.push(below.map(str::to_string).unwrap_or(path));
        }
        Ok(paths)
    }
}

/// The answer to a request, which has the name of what it asks as `op`.
fn answer(asked: &Value) -> Value {
    let op = asked["op"].as_str().unwrap_or_default();
    let text = |name: &str| asked[name].as_str().unwrap_or_default();
    LOADED.with_borrow_mut(|loaded| match (op, loaded) {
        ("program" | "serve", loaded) => match program(asked) {
            Ok(made) => {
                *loaded = Some(made);
                json!({})
            }
            Err(why) => json!({"error": why}),
        },
        ("picture-start", Some(Loaded::Runs(_))) => json!({}),
        ("picture-pump", Some(Loaded::Runs(page))) => page.step(&asked["input"]),
        ("picture-end", Some(Loaded::Runs(_))) => Value::Null,
        ("line", Some(Loaded::Runs(page))) => {
            page.input.give(asked["line"].as_str());
            Value::Null
        }
        ("files", Some(Loaded::Runs(page))) => match page.files() {
            Ok(paths) => json!({"files": paths}),
            Err(why) => json!({"error": why.to_string()}),
        },
        ("serve-pump", Some(Loaded::Serves(calls, locales))) => {
            let mut out = calls.step();
            out["fetches"] = locales.wanted().into();
            out
        }
        ("locale", Some(loaded)) => {
            loaded.locale(text("tag"), asked["error"].as_str());
            Value::Null
        }
        ("exports", Some(Loaded::Serves(calls, _))) => calls.exports(),
        ("call", Some(Loaded::Serves(calls, _))) => calls.call(text("name"), text("args")),
        (_, None) => json!({"over": true, "error": "there is no program"}),
        (other, _) => json!({"error": format!("no operation {other}")}),
    })
}

fn main() {
    let mut asked = Vec::new();
    let read = std::io::stdin().read_to_end(&mut asked);
    // A module that the program runs has called an import (`webassembly.mjs`).
    if read.is_ok() && asked.is_empty() {
        return nomi_host::answer_import();
    }
    let asked = read.ok().and_then(|_| serde_json::from_slice(&asked).ok());
    let said = answer(&asked.unwrap_or_default());
    let _ = std::io::stdout().write_all(said.to_string().as_bytes());
}
