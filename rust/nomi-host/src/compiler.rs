//! The functions of `std::compiler`, over the one [`Compiler`] that the
//! process's binary registered.
//!
//! The compiler depends on the engine that runs what it makes, so the engine
//! cannot name it. A binary that has both calls [`compile_with`] before it
//! runs a program. In one that has none, each function is a thing the engine
//! does not run.
//!
//! What each answers is what `internal/compilerhosts` answers.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use nomi_rt::{Halt, Value};

use crate::value::{field, structure, Answer, Arg, Tried};
use crate::{argument, refused, Acting, Context, Reply};

/// What checks, formats and runs Nomi source for a program. `root` is the
/// directory that the program's own imports are found from, and that those of
/// the source are.
pub trait Compiler: Send + Sync {
    /// What is wrong with a source that is no file of the project.
    fn check(&self, root: &str, source: &str) -> Result<Vec<Diagnostic>, Halt>;

    /// What is wrong with a project whose files are in memory.
    fn check_project(&self, root: &str, project: &Project) -> Result<Vec<Diagnostic>, Halt>;

    /// The source as `nomi fmt` lays it out, or why it does not parse.
    fn format(&self, source: &str) -> Result<String, String>;

    /// What the program prints to standard output, or why it failed. `env` is
    /// added to the environment its boot is given.
    fn run(&self, root: &str, source: Runs, env: &Texts) -> Result<Result<String, String>, Halt>;

    /// What an editor shows at the one marker in `source`, or why it shows
    /// nothing.
    fn hover(&self, root: &str, source: &str) -> Result<Result<Hover, String>, Halt>;
}

/// The program that [`Compiler::run`] runs.
#[derive(Clone, Copy, Debug)]
pub enum Runs<'a> {
    Source(&'a str),
    /// The file of the project with this path, without `.nomi`.
    File(&'a str),
}

/// A `compiler.Diagnostic`. A line and a column are from 1.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub col: u32,
    pub message: String,
}

/// A `compiler.Hover`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hover {
    /// The first line of its signature, with no Markdown.
    pub signature: String,
    pub markdown: String,
}

pub type Texts = BTreeMap<String, String>;

/// A `compiler.Project`.
#[derive(Clone, Debug, Default)]
pub struct Project {
    pub entry_point: String,
    pub files: Texts,
    /// The text of its `nomi.toml`.
    pub manifest: Option<String>,
}

static COMPILER: OnceLock<&'static dyn Compiler> = OnceLock::new();

/// Gives the programs that this process runs a compiler. The first one stays.
pub fn compile_with(compiler: &'static dyn Compiler) {
    let _ = COMPILER.set(compiler);
}

/// Whether the programs that this process runs have a compiler.
pub fn can_compile() -> bool {
    COMPILER.get().is_some()
}

impl Answer for Diagnostic {
    fn answer(self) -> Value {
        let [line, col] = [self.line, self.col].map(|n| i64::from(n).answer());
        let message = self.message.answer();
        let fields = [("line", line), ("col", col), ("message", message)];
        structure("compiler.Diagnostic", fields)
    }
}

impl Answer for Hover {
    fn answer(self) -> Value {
        let (signature, markdown) = (self.signature.answer(), self.markdown.answer());
        let fields = [("signature", signature), ("markdown", markdown)];
        structure("compiler.Hover", fields)
    }
}

/// A `Map<String, String>`.
impl<'a> Arg<'a> for Texts {
    fn read(value: &'a Value) -> Option<Texts> {
        let text = |x: &Value| x.as_str().map(|x| x.to_string());
        let mut entries = value.as_map()?.iter();
        entries.try_fold(Texts::new(), |mut all, (name, value)| {
            all.insert(text(name)?, text(value)?);
            Some(all)
        })
    }
}

impl<'a> Arg<'a> for Project {
    fn read(value: &'a Value) -> Option<Project> {
        const NAME: &str = "compiler.Project";
        Some(Project {
            entry_point: field::<&str>(value, NAME, "entry_point")?.into(),
            files: field(value, NAME, "files")?,
            manifest: field::<Option<&str>>(value, NAME, "manifest")?.map(String::from),
        })
    }
}

/// Has the compiler work, which can take long and lets other tasks go on.
fn with<T: Answer>(
    cx: &mut dyn Context,
    name: &str,
    work: impl FnOnce(&dyn Compiler, &str) -> Result<T, Halt>,
) -> Result<Reply, Halt> {
    let absent = || Halt::unsupported(format!("host {name}"));
    let compiler = *COMPILER.get().ok_or_else(absent)?;
    let root = cx.root();
    let (mut work, mut done) = (Some(work), Err(absent()));
    cx.away(&mut || {
        if let Some(work) = work.take() {
            done = work(compiler, &root);
        }
    });
    done.map(|x| Reply::Value(x.answer()))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "compiler.check" => |cx, a| {
            let source = argument(a, 0)?;
            with(cx, "compiler.check", |c, root| c.check(root, source))
        },
        "compiler.check_project" => |cx, a| {
            let project = argument(a, 0)?;
            with(cx, "compiler.check_project", |c, root| {
                c.check_project(root, &project)
            })
        },
        "compiler.format" => |cx, a| {
            let source = argument(a, 0)?;
            with(cx, "compiler.format", |c, _| Ok(Tried(c.format(source))))
        },
        "compiler.run" => |cx, a| {
            let source = Runs::Source(argument(a, 0)?);
            with(cx, "compiler.run", |c, root| {
                c.run(root, source, &Texts::new()).map(Tried)
            })
        },
        "compiler.run_file" => |cx, a| {
            const NAME: &str = "compiler.RunFile";
            let wrong = || refused(a);
            let run: &Value = argument(a, 0)?;
            let entry: &str = field(run, NAME, "entry_point").ok_or_else(wrong)?;
            let env: Texts = field(run, NAME, "env").ok_or_else(wrong)?;
            with(cx, "compiler.run_file", |c, root| {
                c.run(root, Runs::File(entry), &env).map(Tried)
            })
        },
        "compiler.hover" => |cx, a| {
            let source = argument(a, 0)?;
            with(cx, "compiler.hover", |c, root| {
                c.hover(root, source).map(Tried)
            })
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    struct Echoes;

    impl Compiler for Echoes {
        fn check(&self, root: &str, source: &str) -> Result<Vec<Diagnostic>, Halt> {
            let message = format!("{root}: {source}");
            let (line, col) = (2, 3);
            Ok(vec![Diagnostic { line, col, message }])
        }

        fn check_project(&self, _: &str, project: &Project) -> Result<Vec<Diagnostic>, Halt> {
            let message = format!("{project:?}");
            Ok(vec![Diagnostic {
                message,
                ..Diagnostic::default()
            }])
        }

        fn format(&self, source: &str) -> Result<String, String> {
            Err(source.to_uppercase())
        }

        fn run(&self, _: &str, what: Runs, env: &Texts) -> Result<Result<String, String>, Halt> {
            match what {
                Runs::Source(_) => Err(Halt::unsupported("a run")),
                Runs::File(_) => Ok(Ok(format!("{what:?} {env:?}"))),
            }
        }

        fn hover(&self, _: &str, source: &str) -> Result<Result<Hover, String>, Halt> {
            let (signature, markdown) = (source.to_string(), format!("*{source}*"));
            Ok(Ok(Hover {
                signature,
                markdown,
            }))
        }
    }

    fn texts(all: &[(&str, &str)]) -> Value {
        let entries = all
            .iter()
            .map(|(name, text)| (Value::string(*name), Value::string(*text)));
        let map = entries.fold(nomi_rt::Map::default(), |map, (name, text)| {
            crate::json::put(map, name, text).unwrap()
        });
        Value::Map(map)
    }

    #[test]
    fn each_function_hands_the_compiler_what_it_is_given() {
        compile_with(&Echoes);
        let mut cx = Caller::default();
        let text = |x: &str| Value::string(x);
        let checked = cx.call("compiler.check", &[text("fn")]);
        assert_eq!(shown(&checked), r#"[(2, 3, "/root: fn")]"#);
        let formatted = cx.call("compiler.format", &[text("fn")]);
        assert_eq!(shown(&formatted), r#"Err("FN")"#);
        let hover = cx.call("compiler.hover", &[text("x")]);
        assert_eq!(shown(&hover), r#"Ok(("x", "*x*"))"#);
        let project = structure(
            "compiler.Project",
            [
                ("entry_point", text("main")),
                ("files", texts(&[("main", "a"), ("b", "c")])),
                ("manifest", Some("[package]").answer()),
            ],
        );
        let checked = cx.call("compiler.check_project", &[project]);
        let checked = shown(&checked).replace('\\', "");
        for part in [
            r#"entry_point: "main""#,
            r#"files: {"b": "c", "main": "a"}"#,
            r#"manifest: Some("[package]")"#,
        ] {
            assert!(checked.contains(part), "{checked}");
        }
        let fields = [
            ("entry_point", text("tools/seed")),
            ("env", texts(&[("A", "b")])),
        ];
        let run = structure("compiler.RunFile", fields);
        let ran = cx.call("compiler.run_file", &[run]);
        let ran = shown(&ran).replace('\\', "");
        assert_eq!(ran, r#"Ok("File("tools/seed") {"A": "b"}")"#);
    }

    #[test]
    fn what_the_compiler_cannot_do_is_unsupported() {
        compile_with(&Echoes);
        let host = crate::find("compiler.run").unwrap();
        match host.call(&mut Caller::default(), &[Value::string("")]) {
            Err(Halt::Unsupported(why)) => assert_eq!(why, "a run"),
            Err(other) => panic!("{other:?}"),
            Ok(_) => panic!("it answers"),
        }
    }
}
