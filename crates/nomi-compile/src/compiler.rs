//! The compiler that a running program reaches through `std::compiler`.
//!
//! It reads the source beside the files of the project that the program came
//! from, and checks and lowers it as a command does. `check` answers what is
//! wrong with the source alone, and `check_project` what is wrong with every
//! file it is given or finds. `hover` is what the language server shows at a
//! place (`nomi_hover`). A program it runs has no arguments and no input,
//! reads and writes the disk from the process's working directory, and has no
//! limit but that of the test that asked. Its standard error is the process's.
//!
//! What the Rust compiler lacks is [`Halt::Unsupported`], so the test that
//! asked is blocked, and never passes or fails for it.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use nomi_check::diagnostic::{Diagnostic as Found, Problem};
use nomi_check::program::Program;
use nomi_host::{Compiler, Diagnostic, Hover, Project, Runs, Texts};
use nomi_hover::{hover_at, At};
use nomi_project::files::slashed;
use nomi_project::{Manifest, Settings};
use nomi_rt::Halt;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

use crate::command::{on_its_own_stack, shown};
use crate::entries::misplaced;
use crate::hosts::unmet;
use crate::load::{held, Held, Loaded};
use crate::world::own_files;
use crate::{lower, Refused, Setting};

/// Gives the programs that this process runs the compiler, and the artifact
/// cache for the machine code of their WebAssembly modules.
pub fn register() {
    nomi_host::compile_with(&Toolchain);
    nomi_host::keep_modules_in(nomi_cache::artifacts::modules);
}

struct Toolchain;

/// What the module of a source that is no file is called. No import can name
/// it.
const UNNAMED: &str = "<source>";

/// What the module of a program that runs is called.
const MAIN: &str = "main";

impl Compiler for Toolchain {
    fn check(&self, root: &str, source: &str) -> Result<Vec<Diagnostic>, Halt> {
        let errors = syntax_errors(source);
        if !errors.is_empty() {
            return Ok(errors.iter().map(of_syntax).collect());
        }
        working("compiler.check", || {
            let files = BTreeMap::from([(UNNAMED.to_string(), source.to_string())]);
            let of = Held {
                root: Path::new(root),
                entry: UNNAMED,
                files: &files,
                manifest: None,
                takes_broken: true,
            };
            diagnostics(of, false)
        })
    }

    fn check_project(&self, root: &str, project: &Project) -> Result<Vec<Diagnostic>, Halt> {
        let alone = |message: String| {
            Ok(vec![Diagnostic {
                message,
                ..Diagnostic::default()
            }])
        };
        let label = Path::new("<compiler.Project manifest>");
        let settings = Settings::of_command(crate::std::locale_data);
        let manifest = project.manifest.as_ref();
        let manifest = manifest.map(|text| Manifest::parse(label, text, &settings));
        let manifest = match manifest.transpose() {
            Ok(manifest) => manifest,
            Err(why) => return alone(why.to_string()),
        };
        let files = project.files.iter();
        let files: Texts = files.map(|(x, text)| (module(x), text.clone())).collect();
        let entry = module(&project.entry_point);
        let Some(source) = files.get(&entry) else {
            let entry = quote(entry.as_bytes());
            return alone(format!(
                "compiler.check_project entry {entry} is not present in files"
            ));
        };
        let others = files.iter().filter(|x| *x.0 != entry).map(|x| x.1);
        let errors = std::iter::once(source).chain(others);
        let errors: Vec<ParseError> = errors.flat_map(|x| syntax_errors(x)).collect();
        if !errors.is_empty() {
            return Ok(errors.iter().map(of_syntax).collect());
        }
        working("compiler.check_project", || {
            let of = Held {
                root: Path::new(root),
                entry: &entry,
                files: &files,
                manifest,
                takes_broken: true,
            };
            diagnostics(of, true)
        })
    }

    fn format(&self, source: &str) -> Result<String, String> {
        let done = nomi_format::format(source.as_bytes());
        let done = done.map_err(|why| why.at(Pos::default()).to_string())?;
        String::from_utf8(done).map_err(|why| why.to_string())
    }

    fn run(&self, root: &str, source: Runs, env: &Texts) -> Result<Result<String, String>, Halt> {
        let source = match source {
            Runs::Source(source) => source.to_string(),
            Runs::File(entry) => match file(root, entry) {
                Ok(source) => source,
                Err(why) => return Ok(Err(why)),
            },
        };
        let errors = syntax_errors(&source);
        if !errors.is_empty() {
            return Ok(Err(joined(errors.iter().map(ParseError::to_string))));
        }
        let made = working("compiler.run", || image(root, source))?;
        let program = match made {
            Made::Program(program) => program,
            Made::Nothing => return Ok(Ok(String::new())),
            Made::Errors(why) => return Ok(Err(why)),
        };
        let env = env.iter().map(|(name, text)| (name.clone(), text.clone()));
        let ran = nomi_vm::run_for_another(&program, env.collect()).map_err(|stopped| {
            let why = stopped.end().1.unwrap_or_default();
            let why = why.strip_prefix("unsupported: ").unwrap_or(&why);
            Halt::unsupported(format!(
                "compiler.run: the VM cannot run the nested program: {why}"
            ))
        })?;
        Ok(ran.map(|out| String::from_utf8_lossy(&out).into_owned()))
    }

    fn hover(&self, root: &str, source: &str) -> Result<Result<Hover, String>, Halt> {
        let (source, pos) = match marked(source) {
            Ok(of) => of,
            Err(why) => return Ok(Err(why)),
        };
        let errors = syntax_errors(&source);
        if !errors.is_empty() {
            let line = |x: &ParseError| {
                let Pos { line, col } = x.pos;
                format!("line {line}, col {col}: {}", x.message)
            };
            return Ok(Err(joined(errors.iter().map(line))));
        }
        working("compiler.hover", || {
            let files = BTreeMap::from([(UNNAMED.to_string(), source)]);
            let of = Held {
                root: Path::new(root),
                entry: UNNAMED,
                files: &files,
                manifest: None,
                takes_broken: true,
            };
            shown_at(of, pos)
        })
    }
}

/// Where `compiler.hover` is asked about, a mark that no program contains.
const MARKER: &str = "ˇ";

/// The source without its one marker, and where that stood.
fn marked(source: &str) -> Result<(String, Pos), String> {
    let refused = |found: &str| {
        let what = "compiler.hover source must contain one \"ˇ\" marker, found";
        Err(format!("{what} {found}"))
    };
    let Some((before, after)) = source.split_once(MARKER) else {
        return refused("none");
    };
    if after.contains(MARKER) {
        return refused("multiple");
    }
    let line = before.matches('\n').count() + 1;
    let col = before.len() - before.rfind('\n').map_or(0, |x| x + 1) + 1;
    Ok((
        before.to_string() + after,
        Pos::new(line as u32, col as u32),
    ))
}

/// What an editor shows at `pos` in the file that `of` starts in.
fn shown_at(of: Held, pos: Pos) -> Result<Result<Hover, String>, Halt> {
    let loaded = match read(of)? {
        Ok(loaded) => loaded,
        Err(why) => return Ok(Err(format!("line 1, col 1: {why}"))),
    };
    let sources = &loaded.sources;
    let program = nomi_check::check_bodies_of(sources, |x| loaded.paths.contains_key(&x));
    let own = program.diagnostics.iter();
    let own: Vec<&Found> = own.filter(|x| Some(x.file) == sources.entry).collect();
    if !own.is_empty() {
        return Ok(Err(joined(own.iter().map(|x| in_line(x, &program)))));
    }
    let hover = sources.entry.and_then(|file| {
        hover_at(At {
            program: &program,
            sources,
            file,
            pos,
        })
    });
    let Some(hover) = hover else {
        let Pos { line, col } = pos;
        return Ok(Err(format!("no hover target at line {line}, col {col}")));
    };
    Ok(Ok(Hover {
        signature: signature_of(&hover.markdown),
        markdown: hover.markdown,
    }))
}

/// The first line of the signature that a hover starts with.
fn signature_of(markdown: &str) -> String {
    let (own, _) = markdown.split_once("\n\n").unwrap_or((markdown, ""));
    let mut lines = own.lines().map(str::trim);
    let line = lines.find(|x| !x.is_empty() && !x.starts_with("```"));
    let words: Vec<&str> = line.unwrap_or_default().split_whitespace().collect();
    words.join(" ")
}

/// Does `work` with the stack that a command has. A compiler that breaks down
/// is one that cannot do it.
fn working<T: Send>(what: &str, work: impl FnOnce() -> Result<T, Halt> + Send) -> Result<T, Halt> {
    let done = on_its_own_stack(work);
    done.unwrap_or_else(|why| Err(Halt::unsupported(format!("{what}: {why}"))))
}

/// The module that a key of a project's files names.
fn module(name: &str) -> String {
    let name = name.strip_prefix("./").unwrap_or(name);
    name.strip_suffix(".nomi").unwrap_or(name).to_string()
}

fn syntax_errors(source: &str) -> Vec<ParseError> {
    parse_resilient(&lex(source.as_bytes())).errors
}

fn joined(lines: impl Iterator<Item = String>) -> String {
    lines.collect::<Vec<_>>().join("\n")
}

fn of_syntax(error: &ParseError) -> Diagnostic {
    diagnostic(error.pos, error.message.clone(), &error.hints)
}

fn diagnostic(pos: Pos, message: String, hints: &[String]) -> Diagnostic {
    let hints = hints.iter().map(|x| format!("\nhelp: {x}"));
    Diagnostic {
        line: pos.line,
        col: pos.col,
        message: message + &hints.collect::<String>(),
    }
}

/// The program `of`, or what is wrong with the project it is in.
fn read(of: Held) -> Result<Result<Loaded, String>, Halt> {
    Ok(held(crate::std::shared(), of).map_err(|why| why.lines()))
}

/// What is wrong with the file that `of` starts in, or with every file of the
/// program.
fn diagnostics(of: Held, all: bool) -> Result<Vec<Diagnostic>, Halt> {
    let loaded = match read(of)? {
        Ok(loaded) => loaded,
        Err(why) => return Ok(vec![diagnostic(Pos { line: 1, col: 1 }, why, &[])]),
    };
    let sources = &loaded.sources;
    // Std's bodies are not checked: they are this binary's own.
    let is_own = |file| loaded.paths.contains_key(&file);
    let program = nomi_check::check_bodies_of(sources, is_own);
    let found = program.diagnostics.iter();
    let found = found.filter(|x| all || Some(x.file) == sources.entry);
    let shown = |x: &Found| diagnostic(x.pos, x.problem.message(&program), &x.hints(&program));
    // A project is held to its manifest, and a source alone is no file of one.
    let misplaced = if all {
        misplaced(&loaded, "")
    } else {
        Vec::new()
    };
    let misplaced = misplaced.into_iter();
    let misplaced = misplaced.map(|x| diagnostic(x.pos, x.message, &[]));
    Ok(misplaced.chain(found.map(shown)).collect())
}

/// What the compiler made of a source that is to run.
enum Made {
    Program(Arc<nomi_vm::Program>),
    /// It has no `main`.
    Nothing,
    /// What is wrong with it.
    Errors(String),
}

fn image(root: &str, source: String) -> Result<Made, Halt> {
    let files = BTreeMap::from([(MAIN.to_string(), source)]);
    let of = Held {
        root: Path::new(root),
        entry: MAIN,
        files: &files,
        manifest: None,
        takes_broken: true,
    };
    // Only the first line is indented.
    let errors = |lines: String| Ok(Made::Errors(format!("analysis errors:\n  {lines}")));
    let loaded = match read(of)? {
        Ok(loaded) => loaded,
        Err(why) => return errors(format!("line 1, col 1: {why}")),
    };
    let sources = &loaded.sources;
    let program = nomi_check::check_to_lower(sources, |x| own_files(sources, x));
    let refused = |why: &str| {
        Halt::unsupported(format!(
            "compiler.run: the VM's front end refused a source the shared front end accepted: {why}"
        ))
    };
    let own = program.diagnostics.iter();
    let own = own.filter(|x| Some(x.file) == loaded.sources.entry);
    let own: Vec<&Found> = own.collect();
    if let Some(first) = own.first() {
        let lines = joined(own.iter().map(|x| in_line(x, &program)));
        return match first.problem {
            Problem::Underivable(_) => Ok(Made::Errors(lines)),
            _ => errors(lines),
        };
    }
    for (&file, path) in &loaded.paths {
        if let Some(ParseError { pos, message, .. }) = loaded.sources[file].errors.first() {
            let at = format!("{}:{}:{}", shown(path), pos.line, pos.col);
            return Err(refused(&format!("{at}: {message}")));
        }
    }
    if !program.diagnostics.is_empty() {
        let of_others = program.diagnostics.iter();
        return Err(refused(&joined(of_others.map(|x| in_line(x, &program)))));
    }
    if let Some(why) = unmet(&loaded) {
        return Err(refused(&why));
    }
    if loaded.require_main("run").is_err() {
        return Ok(Made::Nothing);
    }
    let names = loaded.paths.iter().map(|(&file, at)| (file, shown(at)));
    let root = slashed(&loaded.root);
    let names = names.collect();
    let setting = Setting {
        names: &names,
        paths: &names,
        root: &root,
        manifest: loaded.manifest.as_deref(),
    };
    let made = lower(&loaded.sources, program, setting);
    let mut made = made.map_err(|why| match why {
        Refused::Checker(errors) => refused(&crate::lines(&errors)),
        Refused::Builder(gap) => Halt::unsupported(format!(
            "compiler.run: the VM cannot run the nested program: {}",
            gap.0
        )),
    })?;
    made.carry(crate::std::locales_of(loaded.manifest.as_deref()));
    let region = made.region().map_err(|why| refused(&why))?;
    nomi_vm::Program::of(made.image, &region).map(|x| Made::Program(Arc::new(x)))
}

fn in_line(x: &Found, program: &Program) -> String {
    let (Pos { line, col }, what) = (x.pos, x.problem.message(program));
    format!("line {line}, col {col}: {what}")
}

/// The text of the file that `compiler.run_file` names.
fn file(root: &str, entry: &str) -> Result<String, String> {
    let refused = |why: &str| Err(format!("compiler.run_file {why}"));
    if entry.is_empty() {
        return refused("entry point must not be empty");
    }
    if entry.ends_with(".nomi") {
        return refused("entry point must omit .nomi");
    }
    let mut names = Vec::new();
    let named = slashed(Path::new(entry));
    for name in named.split('/') {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|x| *x != "..") => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    let mut parts = Path::new(entry).components();
    let is_whole = matches!(
        parts.next(),
        Some(Component::RootDir | Component::Prefix(_))
    );
    if names.is_empty() || names[0] == ".." || is_whole {
        return refused("entry point must stay under the current project root");
    }
    if root.is_empty() {
        return refused("requires a project root");
    }
    let path = PathBuf::from(root).join(format!("{}.nomi", names.join("/")));
    let read = std::fs::read(&path);
    let read =
        read.map_err(|why| format!("open {}: {}", slashed(&path), nomi_host::words(&why)))?;
    Ok(String::from_utf8_lossy(&read).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project of its own on the disk, with a module `helper`.
    struct Disk(PathBuf);

    impl Disk {
        fn new(name: &str) -> Disk {
            let dir = format!("nomi-toolchain-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let disk = Disk(dir);
            std::fs::create_dir_all(&disk.0).unwrap();
            disk.write("nomi.toml", "[package]\nname = \"p\"\nentry_points = []\n");
            disk.write("helper.nomi", "pub fn one() -> Int\n  1\nend\n");
            disk
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).unwrap();
        }

        fn root(&self) -> &str {
            self.0.to_str().unwrap()
        }

        fn run(&self, source: &str) -> Result<String, String> {
            let ran = Toolchain.run(self.root(), Runs::Source(source), &Texts::new());
            ran.unwrap_or_else(|halt| panic!("{halt:?}"))
        }
    }

    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn shown(found: Result<Vec<Diagnostic>, Halt>) -> Vec<String> {
        let found = found.unwrap_or_else(|halt| panic!("{halt:?}"));
        let found = found.iter();
        let found = found.map(|x| format!("{}:{}: {}", x.line, x.col, x.message));
        found.collect()
    }

    fn project(entry: &str, files: &[(&str, &str)], manifest: Option<&str>) -> Project {
        let files = files.iter().map(|(x, y)| (x.to_string(), y.to_string()));
        Project {
            entry_point: entry.into(),
            files: files.collect(),
            manifest: manifest.map(String::from),
        }
    }

    #[test]
    fn a_source_is_checked_beside_the_files_of_the_project() {
        let disk = Disk::new("check");
        let check = |source: &str| shown(Toolchain.check(disk.root(), source));
        let own = "import helper\n\nfn main()\n  _ = dbg helper.one()\nend\n";
        assert_eq!(check(own), [""; 0]);
        assert_eq!(
            check("import helper\n\nfn main()\n  _ = helper.on()\n  _ = missing\nend\n"),
            [
                "4:14: file 'helper' has no member 'on'\nhelp: did you mean 'one'?",
                "5:7: undefined variable 'missing'",
            ]
        );
        // Every syntax error, and nothing else.
        assert_eq!(
            check("fn main()\n  x = \nend\nfn (\n"),
            [
                "3:1: unexpected `end`",
                "5:1: unexpected the end of the file in pattern"
            ]
        );
        // What the parser recovers from is said once.
        assert_eq!(
            check("test \"t\"\n  x = [1] |> subtests n\n    assert n > 0\n  end\nend\n"),
            ["2:14: a `|> subtests` stage has no value, so its pipeline must be a statement of its own"]
        );
        // What is wrong with a file that it imports is not its own.
        disk.write("helper.nomi", "pub fn one() -> Int\n  \"a\"\nend\n");
        assert_eq!(check(own), [""; 0]);
        disk.write(
            "helper.nomi",
            "fn _b()\n  x = \nend\n\npub fn one() -> Int\n  1\nend\n",
        );
        assert_eq!(check(own), [""; 0]);
    }

    #[test]
    fn a_source_with_a_host_function_does_not_run() {
        let disk = Disk::new("host");
        let source = "host fn f() -> Int\n\nfn main()\n  _ = f()\nend\n";
        let ran = Toolchain.run(disk.root(), Runs::Source(source), &Texts::new());
        let why = format!("{:?}", ran.expect_err("it runs"));
        assert!(
            why.contains("no host table answers 1 `host` declaration"),
            "{why}"
        );
    }

    #[test]
    fn a_hover_is_what_an_editor_shows_at_the_marker() {
        let disk = Disk::new("hover");
        let hover = |source: &str| {
            let of = Toolchain.hover(disk.root(), source);
            of.unwrap_or_else(|halt| panic!("{halt:?}"))
        };
        let of = hover("fn main()\n  n = 1\n  _ = \"é${ˇn}\"\nend\n").unwrap();
        assert_eq!(of.signature, "n: Int");
        assert_eq!(of.markdown, "```nomi\nn: Int\n```");
        let of = hover("import helper\n\nfn main()\n  _ = helper.onˇe()\nend\n").unwrap();
        assert_eq!(of.signature, "fn one() -> Int");
        for (source, why) in [
            (
                "fn main()\nend\n",
                "compiler.hover source must contain one \"ˇ\" marker, found none",
            ),
            (
                "fnˇ main()ˇ\nend\n",
                "compiler.hover source must contain one \"ˇ\" marker, found multiple",
            ),
            (
                "fn main()\n  _ = 1\nend\nˇ",
                "no hover target at line 4, col 1",
            ),
            (
                "fn main()\n  xˇ = 1\n  _ = y\nend\n",
                "line 2, col 3: binding 'x' is never read\nline 3, col 7: undefined variable 'y'",
            ),
            (
                "fn main(ˇ {\n",
                "line 1, col 1: expected '}' in struct pattern",
            ),
        ] {
            let found = hover(source).unwrap_err();
            assert!(found.starts_with(why), "{found}");
        }
    }

    /// What a place in the text of a phrase or a noun says, which reads what is
    /// known of the locale.
    #[test]
    fn a_hover_in_the_text_of_a_phrase() {
        let disk = Disk::new("phrase");
        let phrase = "phrase items(\n  // How many are in it.\n  count: Int,\n) `\n  .input {$count :integer select=plural}\n  .match $count\n  one {{{$count} item}}\n  * {{{$count} items}}\n  `\n";
        let noun = "noun coin `.input {$count :integer} .match $count one {{coin}} * {{coins}}`\n";
        let rest = "phrase spent(coin: Noun) `Spent {$coin :nomi:noun case=nominative}.`\n\nfn main()\n  _ = (items(1), spent(coin))\nend\n";
        let source = format!("{phrase}{noun}{rest}");
        for (before, says) in [
            ("  .inp", "`.input {$name :function options}` annotates a parameter"),
            (
                "  .match $cou",
                "```nomi\ncount: Int\n```\n\nA parameter of `items`.\n\nHow many are in it.\n\nAnnotated by `.input {$count :integer select=plural}`.",
            ),
            (":integ", "```\n:integer\n```\n\nWrites a number as a whole number"),
            (" sele", "`select`, an option of `:integer`\n\nHow the value selects"),
            (
                "  on",
                "`one` is a plural category in English (`en`): `$count` takes this arm for 1.",
            ),
            (
                "item}}\n  ",
                "`*` is the catch-all key: the arm `$count` takes when no other key matches it. MessageFormat 2 requires a variant whose keys are all `*`.\n\nIn English (`en`) it covers `other` (0, 2, 3, 4, …).",
            ),
            ("coin `.input {$co", "```nomi\ncount: Int\n```\n\nHow many: a phrase that writes `coin`"),
            ("noun ca", "`case`, an option of `:nomi:noun`\n\nThe grammatical case"),
            (
                "(it",
                "```nomi\nfn items(count: Int) -> Phrase\n```\n\n**Text by locale**\n\n`en` English, the source\n\n```\n.input",
            ),
            (
                "spent(co",
                "```nomi\nnoun coin: Noun\n```\n\n**Forms by locale**\n\n`en` English, the source: nominative\n",
            ),
        ] {
            let at = source.rfind(before).expect(before) + before.len();
            let marked = format!("{}ˇ{}", &source[..at], &source[at..]);
            let of = Toolchain.hover(disk.root(), &marked);
            let of = of.unwrap_or_else(|halt| panic!("{halt:?}"));
            let of = of.unwrap_or_else(|why| panic!("{before}: {why}"));
            assert!(of.markdown.starts_with(says), "{before}: {}", of.markdown);
        }
    }

    #[test]
    fn a_projects_own_files_stand_before_the_disks() {
        let disk = Disk::new("project");
        let check = |of: Project| shown(Toolchain.check_project(disk.root(), &of));
        let main = "import helper\n\nfn run() -> Int\n  helper.two()\nend\n\nfn _use()\n  _ = run()\nend\n";
        let two = "pub fn two() -> Int\n  missing\nend\n";
        let files = [("./main.nomi", main), ("helper", two)];
        // The error is in the file that the entry imports.
        assert_eq!(
            check(project("main.nomi", &files, None)),
            ["2:3: undefined variable 'missing'"]
        );
        let alone = [("main", "fn a(\n"), ("b", "fn (\n")];
        assert_eq!(
            check(project("main", &alone, None)),
            [
                "2:1: expected parameter",
                "2:1: unexpected the end of the file in pattern"
            ]
        );
        assert_eq!(
            check(project("other", &files, None)),
            ["0:0: compiler.check_project entry \"other\" is not present in files"]
        );
        let files = [
            ("main", "import b\n\nfn main()\n  _ = dbg b.one()\nend\n"),
            ("b", "pub fn one() -> Int\n  1\nend\n"),
        ];
        let manifest = "[package]\nname = \"a\"\nentry_points = [\"b\"]\n";
        assert_eq!(
            check(project("main", &files, Some(manifest))),
            [
                "3:4: main has a `fn main` but is not declared in nomi.toml entry_points; add \"main\" to entry_points, or move `fn main` to an entry file or to a tool under tools/",
                "1:1: b is declared in nomi.toml entry_points but has no `fn main`; add one, or remove \"b\" from entry_points",
            ]
        );
        let manifest = "[package]\nname = \"a\"\nwhat = 1\n";
        assert_eq!(
            check(project("main", &files, Some(manifest))),
            ["0:0: <compiler.Project manifest>:3: [package] has no key `what`; its keys are `name`, `nomi`, `entry_points`"]
        );
    }

    #[test]
    fn a_source_is_formatted_or_refused() {
        assert_eq!(
            Toolchain.format("fn  double(n:Int)->Int\nn*2\nend\n"),
            Ok("fn double(n: Int) -> Int\n    n * 2\nend\n".into())
        );
        assert_eq!(
            Toolchain.format("fn ("),
            Err("line 1, col 5: unexpected the end of the file in pattern".into())
        );
    }

    #[test]
    fn a_program_answers_what_it_prints_or_how_it_failed() {
        let disk = Disk::new("run");
        let ok = |source: &str, want: &str| assert_eq!(disk.run(source), Ok(want.into()));
        let err = |source: &str, want: &str| assert_eq!(disk.run(source), Err(want.into()));
        ok(
            "import\n  helper\n  std::io\nend\n\nfn main()\n  _ = dbg helper.one()\n  _ = dbg io.read_line()\nend\n",
            "dbg line 7: helper.one() = 1\ndbg line 8: io.read_line() = Ok(None)\n",
        );
        err(
            "fn main()\n  x = \nend\nfn (\n",
            "line 3, col 1: unexpected `end`\nline 5, col 1: unexpected the end of the file in pattern",
        );
        err(
            "fn main()\n  _ = missing\n  _ = other\nend\n",
            "analysis errors:\n  line 2, col 7: undefined variable 'missing'\nline 3, col 7: undefined variable 'other'",
        );
        // What it printed before it failed is not answered.
        err(
            "import std::io\n\nfn main()\n  io.print(\"before\")\n  unreachable \"n\"\nend\n",
            "line 5: unreachable: n",
        );
        // A status of 0 is success, however the program came to it.
        let exits = |code: u8| {
            format!("import\n  std::io\n  std::process.Exit\nend\n\nfn main() -> Result<Unit, Exit>\n  io.print(\"before\")\n  Err(Exit{{code: {code}, message: \"m\"}})\nend\n")
        };
        ok(&exits(0), "before\n");
        err(&exits(1), "m");
        disk.write("helper.nomi", "pub fn one() -> Int\n  \"a\"\nend\n");
        let source = Runs::Source("import helper\n\nfn main()\n  _ = dbg helper.one()\nend\n");
        match Toolchain.run(disk.root(), source, &Texts::new()) {
            Err(Halt::Unsupported(why)) => assert_eq!(
                why,
                "compiler.run: the VM's front end refused a source the shared front end accepted: line 2, col 3: return type mismatch: expected Int, got String"
            ),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_update_takes_its_arguments_in_order_and_shows_what_changed() {
        let disk = Disk::new("update");
        let source = r#"import
    std::io
    std::testing
    std::assertions.AssertionFailure
end

struct Pair
    a: Int
    b: Int
end

struct Wrap
    n: Int
    p: Pair
end

fn said(n: Int) -> Int
    io.print("said ${n}")
    n
end

fn start() -> Wrap
    io.print("start")
    Wrap{n: 1, p: Pair{a: 1, b: 2}}
end

fn shows(checked: Result<Bool, AssertionFailure>)
    case checked
        Ok(_)  -> io.print("ok")
        Err(x) -> io.print(AssertionFailure.format(x))
    end
end

fn main()
    w = start()

    shows(testing.check(Struct.update(w, {p: {.., a: 5}, n: old + 1}) == w))
    shows(testing.check(Struct.update(w, {n: 5}) == w))

    first = Struct.update(updates: {p: Pair{a: 0, b: said(2)}, n: said(3)}, original: start())
    io.print("${first.n} ${first.p.b}")
    held = Struct.update(updates: {n: old + said(6), p: Pair{a: said(5), b: 0}}, original: start())
    io.print("${held.n} ${held.p.a}")
end
"#;
        let want = r#"start
line 37: check failed
  check Struct.update(w, {p: {.., a: 5}, n: old + 1}) == w
  values:
    w
      = Wrap{n: 1, p: Pair{a: 1, b: 2}}
    {p: {.., a: 5}, n: old + 1}
      = {n: 2, p: Pair{a: 5, b: 2}}
    Struct.update(w, {p: {.., a: 5}, n: old + 1})
      = Wrap{n: 2, p: Pair{a: 5, b: 2}}
    w
      = Wrap{n: 1, p: Pair{a: 1, b: 2}}
line 38: check failed
  check Struct.update(w, {n: 5}) == w
  values:
    w
      = Wrap{n: 1, p: Pair{a: 1, b: 2}}
    Struct.update(w, {n: 5})
      = Wrap{n: 5, p: Pair{a: 1, b: 2}}
    w
      = Wrap{n: 1, p: Pair{a: 1, b: 2}}
said 2
said 3
start
3 2
said 5
start
said 6
7 5
"#;
        assert_eq!(disk.run(source), Ok(want.into()));
    }

    #[test]
    fn a_file_of_the_project_runs_with_the_environment_it_is_given() {
        let disk = Disk::new("file");
        disk.write(
            "tool.nomi",
            "struct App\n  at: Option<String>\nend\n\nfn boot(startup: Startup) -> Result<App, String>\n  Ok(App{at: Map.get(Startup.env(startup), \"NOMI_TOOL_AT\")})\nend\n\nfn main()\n  _ = dbg App.at\nend\n",
        );
        let run = |root: &str, entry: &str| {
            let env = Texts::from([("NOMI_TOOL_AT".into(), "here".into())]);
            let ran = Toolchain.run(root, Runs::File(entry), &env);
            ran.unwrap_or_else(|halt| panic!("{halt:?}"))
        };
        assert_eq!(
            run(disk.root(), "./a/../tool"),
            Ok("dbg line 10: App.at = Some(\"here\")\n".into())
        );
        // 2 is a file that is not there, on every system.
        let absent = nomi_host::words(&std::io::Error::from_raw_os_error(2));
        let absent = format!("open {}/no.nomi: {absent}", slashed(&disk.0));
        assert_eq!(run(disk.root(), "no"), Err(absent));
        let outside = "entry point must stay under the current project root";
        for (entry, want) in [
            ("", "entry point must not be empty"),
            ("a.nomi", "entry point must omit .nomi"),
            ("a/../../b", outside),
            (".", outside),
            ("/b", outside),
        ] {
            let want = format!("compiler.run_file {want}");
            assert_eq!(run(disk.root(), entry), Err(want), "{entry}");
        }
        assert_eq!(
            run("", "a"),
            Err("compiler.run_file requires a project root".into())
        );
    }
}
