//! What a launch request asks for, and the program it names, compiled.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_check::arena::FileId;
use nomi_check::source::Sources;
use nomi_compile::cases::{listed, nearest, on_line, Place};
use nomi_compile::load::{self, module_at, shown, test_directory};
use nomi_compile::std::{locale_data, locales_of};
use nomi_compile::{check, lower, text, Refused, Setting};
use nomi_project::{files, Manifest, Settings};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_text::quote::quote;
use nomi_vm::{Debuggee, Program};
use serde_json::Value;

/// A launch request's configuration.
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// Whether to run the file's tests (`"mode": "test"`), and not the
    /// program.
    pub is_test: bool,
    /// The file. It can also be the directory of a package with one entry
    /// point.
    pub program: String,
    /// A line of a test, a group or a `//!` test, which alone is then run.
    pub line: i64,
    /// Whether the report of the tests is records, as `nomi test --format
    /// json` prints them.
    pub is_json: bool,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    /// Where the program's input and output go: "integratedTerminal", which a
    /// program has unless it says otherwise, "externalTerminal" or
    /// "internalConsole".
    pub console: String,
    /// Whether a step goes through the code of the standard library.
    pub just_my_code: bool,
    pub stops_on_entry: bool,
    pub no_debug: bool,
}

impl Config {
    pub fn of(asked: &Value) -> Result<Config, String> {
        let wrong = |why: String| format!("the launch configuration does not parse: {why}");
        let string = |name: &str| match &asked[name] {
            Value::Null => Ok(String::new()),
            Value::String(text) => Ok(text.clone()),
            _ => Err(wrong(format!("{name} is not a string"))),
        };
        let flag = |name: &str, unset: bool| match &asked[name] {
            Value::Null => Ok(unset),
            Value::Bool(flag) => Ok(*flag),
            _ => Err(wrong(format!("{name} is not true or false"))),
        };
        let strings = || -> Option<Vec<String>> {
            let items = asked["args"].as_array()?.iter();
            items.map(|x| x.as_str().map(str::to_string)).collect()
        };
        let named = || -> Option<Vec<(String, String)>> {
            let members = asked["env"].as_object()?.iter();
            let members = members.map(|(name, x)| Some((name.clone(), x.as_str()?.to_string())));
            members.collect()
        };
        let line = match &asked["line"] {
            // An editor that fills a variable in writes the number as text.
            Value::String(text) if text.is_empty() => Some(0),
            Value::String(text) => text.parse().ok(),
            Value::Null => Some(0),
            other => other.as_i64(),
        };
        let mode = string("mode")?;
        let format = string("format")?;
        let config = Config {
            is_test: mode == "test",
            program: string("program")?,
            line: line
                .ok_or_else(|| wrong(format!("line {} is not a line number", asked["line"])))?,
            is_json: format == "json",
            args: match asked["args"] {
                Value::Null => Vec::new(),
                _ => strings().ok_or_else(|| wrong("args is not a list of strings".into()))?,
            },
            cwd: string("cwd")?,
            env: match asked["env"] {
                Value::Null => Vec::new(),
                _ => named().ok_or_else(|| wrong("env is not a map of strings".into()))?,
            },
            console: string("console")?,
            just_my_code: flag("justMyCode", true)?,
            stops_on_entry: flag("stopOnEntry", false)?,
            no_debug: flag("noDebug", false)?,
        };
        if !matches!(&*mode, "" | "run" | "test") {
            let mode = quote(mode.as_bytes());
            return Err(format!("unknown mode {mode}: use \"run\" or \"test\""));
        }
        if config.program.is_empty() {
            return Err("the launch configuration names no program".into());
        }
        if !matches!(&*format, "" | "text" | "json") {
            let format = quote(format.as_bytes());
            return Err(format!("unknown test format {format} (want text or json)"));
        }
        Ok(config)
    }

    /// The kind of terminal that the program is to have, when the client can
    /// open one.
    pub fn terminal(&self) -> Option<&'static str> {
        match &*self.console {
            "" if !self.is_test => Some("integrated"),
            "integratedTerminal" => Some("integrated"),
            "externalTerminal" => Some("external"),
            _ => None,
        }
    }
}

/// A program to debug.
pub struct Launched {
    /// The file it starts in.
    pub path: PathBuf,
    pub program: Program,
    pub debuggee: Debuggee,
    /// The directory that the relative paths of a test are under.
    pub directory: Option<String>,
    pub sources: Sources,
    /// The names that positions have for the files that are not std's.
    pub names: BTreeMap<FileId, String>,
    /// The directory of its package, and the manifest there.
    pub root: String,
    pub manifest: Option<Arc<Manifest>>,
}

/// Compiles the program that `config` names, whose files are added to `std`.
/// The launch's directory and environment are this process's from here on.
pub fn launch(std: &Sources, config: &Config) -> Result<Launched, String> {
    if !config.cwd.is_empty() {
        let moved = std::env::set_current_dir(&config.cwd);
        moved.map_err(|why| format!("chdir {}: {why}", config.cwd))?;
    }
    for (name, value) in &config.env {
        std::env::set_var(name, value);
    }
    let path = file_of(config)?;
    let module = module_at(&path).filter(|_| config.is_test);
    if config.is_test {
        if config.line > 0 {
            has_test(&path, config.line)?;
        }
        if std::env::var_os("NOMI_ENV").is_none() {
            std::env::set_var("NOMI_ENV", "test");
        }
    }
    let loaded = match &module {
        Some(module) => load::std_module(std, module),
        None => load::program(std, &path).map_err(|why| why.lines())?,
    };
    let named = |name: &dyn Fn(&Path) -> String| -> BTreeMap<FileId, String> {
        let paths = loaded.paths.iter();
        paths.map(|(&file, at)| (file, name(at))).collect()
    };
    let program = check(&loaded.sources, &named(&shown)).map_err(said)?;
    if !config.is_test {
        loaded.require_main("run")?;
    }
    let names = named(&|x| x.display().to_string());
    let root = loaded.root.display().to_string();
    let setting = Setting {
        names: &names,
        paths: &names,
        root: &root,
        manifest: loaded.manifest.as_deref(),
    };
    let mut made = lower(&loaded.sources, program, setting).map_err(said)?;
    made.carry(locales_of(loaded.manifest.as_deref()));
    let region = made.region()?;
    let program = Program::of(made.image, &region).map_err(|halt| {
        let (_, why) = nomi_vm::Outcome::from(halt).end();
        why.unwrap_or_default()
    })?;
    let entry = loaded.sources.entry.map(|x| &loaded.sources[x].tree[..]);
    let places = listed(entry.unwrap_or_default());
    let directory = config.is_test && module.is_none();
    Ok(Launched {
        program,
        debuggee: debuggee(config, &path, places),
        directory: directory.then(|| test_directory(&path).display().to_string()),
        path,
        names,
        root,
        manifest: loaded.manifest,
        sources: loaded.sources,
    })
}

fn said(why: Refused) -> String {
    match why {
        Refused::Checker(errors) => text(&errors, false),
        Refused::Builder(gap) => format!("unsupported: {}", gap.0),
    }
}

/// The file that a launch runs.
fn file_of(config: &Config) -> Result<PathBuf, String> {
    let named = &config.program;
    // This process is in `cwd` by now, and Go's adapter adds it once more.
    let path = files::whole(&Path::new(&config.cwd).join(named));
    let Ok(kind) = path.metadata() else {
        return Err(format!("{named}: no such file or directory"));
    };
    if !kind.is_dir() {
        return Ok(path);
    }
    if config.is_test {
        return Err(format!(
            "{named} is a directory; name the test file to debug"
        ));
    }
    let dir = shown(&path);
    let manifest = Manifest::load(&path, &Settings::of_command(locale_data));
    let entries = match manifest {
        Ok(Some(manifest)) => manifest.entries(&path),
        _ => Vec::new(),
    };
    match &entries[..] {
        [one] => Ok(files::entry_file(&path, one)),
        [] => Err(format!(
            "{dir} is a directory with no entry points; name the program's .nomi file"
        )),
        all => Err(format!(
            "{dir} has {} entry points ({}); name the one to debug",
            all.len(),
            all.join(", ")
        )),
    }
}

/// The error for a line that has no test. What is wrong with a file that does
/// not read is said when it is loaded.
fn has_test(path: &Path, line: i64) -> Result<(), String> {
    let Ok(text) = std::fs::read(path) else {
        return Ok(());
    };
    let Ok(parsed) = parse_file(&lex(&text)) else {
        return Ok(());
    };
    let all = listed(&parsed.nodes);
    if !on_line(all.clone(), line).is_empty() {
        return Ok(());
    }
    let mut why = format!("no test at {}:{line}", shown(path));
    if let Some(nearest) = nearest(&all, line) {
        why += &format!("; the nearest test starts on line {nearest}");
    }
    Err(why)
}

fn debuggee(config: &Config, path: &Path, places: Vec<(String, Place)>) -> Debuggee {
    if !config.is_test {
        return Debuggee::Main;
    }
    let label = shown(path);
    let only = (config.line > 0).then(|| {
        let selected = on_line(places.clone(), config.line);
        selected.into_iter().map(|x| x.0).collect()
    });
    let reports = match config.is_json {
        false => nomi_vm::text_report(label),
        true => json_report(path.to_path_buf(), label, places),
    };
    Debuggee::Tests {
        main: false,
        only,
        reports,
    }
}

/// The records that `nomi test --format json` prints for the tests of `path`.
fn json_report(path: PathBuf, label: String, places: Vec<(String, Place)>) -> nomi_vm::Reports {
    use nomi_compile::records;
    Arc::new(move |cases: &[nomi_report::Case]| {
        let (mut out, mut counts) = (String::new(), nomi_report::Counts::default());
        for case in cases {
            let place = places.iter().find(|x| x.0 == case.name).map(|x| &x.1);
            let (record, counted) = records::of_case(&path, &label, place, case);
            out += &record;
            counts += counted;
        }
        out += &records::of_run(counts);
        (out.into_bytes(), counts.is_failure())
    })
}

/// The name that positions have for a file the client names: a module of std
/// by its place there, and any other by its path.
pub fn position_name(std: &Sources, path: &str) -> String {
    let path = files::whole(Path::new(path));
    let module = nomi_lsp::library::module_of(&path).map(|x| format!("std/{x}"));
    match module.filter(|x| std.find(x).is_some()) {
        Some(module) => format!("{module}.nomi"),
        None => path.display().to_string(),
    }
}
