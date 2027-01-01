//! What a program is loaded with.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use nomi_vm::{write_standard, Host, HostCaller, Sink, Standard};

/// What a program is loaded with. Each method answers the options with one thing
/// more.
///
/// ```
/// use nomi_embed::Options;
/// use std::time::Duration;
///
/// let options = Options::new()
///     .timeout(Duration::from_millis(50))
///     .allow_std(["std::io"]);
/// ```
pub struct Options {
    pub(crate) timeout: Option<Duration>,
    pub(crate) std: Option<Vec<String>>,
    pub(crate) host: Option<Vec<String>>,
    /// The `host fn`s that `answer` answers.
    pub(crate) keys: Vec<String>,
    pub(crate) answer: HostCaller,
    pub(crate) names: Names,
    args: Vec<String>,
    input: Box<dyn Read + Send>,
    /// Whether the input is this process's.
    standard: bool,
    output: Sink,
}

/// What the messages of a load call three of the options. An embedder that takes
/// them from a host of its own gives the names that the host knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    /// The list of [`Options::allow_std`].
    pub std: String,
    /// The list of [`Options::allow_host`].
    pub host: String,
    /// The list of [`Options::answers`].
    pub answers: String,
}

impl Default for Names {
    fn default() -> Names {
        let [std, host, answers] =
            ["allow_std", "allow_host", "answers"].map(|x| format!("`Options::{x}`"));
        Names { std, host, answers }
    }
}

impl Default for Options {
    fn default() -> Options {
        Options::new()
    }
}

fn all<T: Into<String>>(names: impl IntoIterator<Item = T>) -> Vec<String> {
    names.into_iter().map(T::into).collect()
}

impl Options {
    /// No time limit, no list of what is allowed, no `host fn` answered, no
    /// arguments and no input. The program writes to this process's standard
    /// output and error.
    pub fn new() -> Options {
        Options {
            timeout: None,
            std: None,
            host: None,
            keys: Vec::new(),
            answer: Arc::new(|key, _| Err(format!("nothing answers host function `{key}`"))),
            names: Names::default(),
            args: Vec::new(),
            input: Box::new(std::io::empty()),
            standard: false,
            output: Box::new(write_standard),
        }
    }

    /// How long the boot, `main` and each call may run. A `host fn` runs to its
    /// end whatever this says.
    pub fn timeout(self, limit: Duration) -> Options {
        Options {
            timeout: Some(limit),
            ..self
        }
    }

    /// Has the load refuse a program that can have an effect of std which is
    /// not one of `names`, such as `std::io`. No names allow none.
    ///
    /// ```
    /// # #[cfg(feature = "compiler")] {
    /// # use nomi_embed::{compile_texts, Error, Options, Program};
    /// let text = "import std::io\n\nexport fn hi()\n    io.print(\"hi\")\nend\n";
    /// let compiled = compile_texts(&[("main.nomi", text)])?;
    /// let none: [&str; 0] = [];
    /// let refused = Program::from_compiled(&compiled, Options::new().allow_std(none));
    /// assert!(matches!(refused, Err(Error::Load(_))));
    /// # }
    /// # Ok::<(), nomi_embed::Error>(())
    /// ```
    pub fn allow_std<T: Into<String>>(self, names: impl IntoIterator<Item = T>) -> Options {
        Options {
            std: Some(all(names)),
            ..self
        }
    }

    /// Has the load refuse a program that can call a `host fn` of its own which
    /// is not one of `keys`.
    pub fn allow_host<T: Into<String>>(self, keys: impl IntoIterator<Item = T>) -> Options {
        Options {
            host: Some(all(keys)),
            ..self
        }
    }

    /// Has `answer` answer the program's own `host fn`s of these keys. It is
    /// given the key and the arguments, the text of a JSON array, and answers
    /// the text of the result in JSON, or why the call fails, which is then an
    /// error of the program where it called.
    ///
    /// The key of a `host fn` in the program's first file is its name, and in
    /// another file the file's path before it: `helpers/util.greet`. A program
    /// that declares one that is not here is refused by the load. One that is
    /// here need not be declared.
    ///
    /// ```
    /// # #[cfg(feature = "compiler")] {
    /// # use nomi_embed::{compile_texts, Options, Program};
    /// let text = "\
    /// host fn level(player: Int) -> Int
    ///
    /// export fn bonus(player: Int) -> Int
    ///     level(player) * 10
    /// end
    /// ";
    /// let compiled = compile_texts(&[("main.nomi", text)])?;
    /// let options = Options::new().answers(["level"], |key, args| match (key, args) {
    ///     ("level", "[1]") => Ok("3".to_string()),
    ///     _ => Err("no such player".to_string()),
    /// });
    /// let mut program = Program::from_compiled(&compiled, options)?;
    /// assert_eq!(program.call("bonus", "[1]")?, "30");
    /// # }
    /// # Ok::<(), nomi_embed::Error>(())
    /// ```
    pub fn answers<T: Into<String>>(
        self,
        keys: impl IntoIterator<Item = T>,
        answer: impl Fn(&str, &str) -> Result<String, String> + Send + Sync + 'static,
    ) -> Options {
        Options {
            keys: all(keys),
            answer: Arc::new(answer),
            ..self
        }
    }

    /// The arguments that the program's boot is given.
    pub fn args<T: Into<String>>(self, args: impl IntoIterator<Item = T>) -> Options {
        Options {
            args: all(args),
            ..self
        }
    }

    /// Has the program read this process's standard input.
    pub fn standard_input(self) -> Options {
        Options {
            input: Box::new(std::io::stdin()),
            standard: true,
            ..self
        }
    }

    /// Gives what the program writes to `output`, as it writes it, with which
    /// of the two streams it is for.
    ///
    /// ```
    /// use nomi_embed::{Options, Standard};
    ///
    /// let options = Options::new().output(|to, bytes| match to {
    ///     Standard::Output => println!("{} bytes", bytes.len()),
    ///     Standard::Error => eprintln!("{}", String::from_utf8_lossy(bytes)),
    /// });
    /// ```
    pub fn output(self, output: impl FnMut(Standard, &[u8]) + Send + 'static) -> Options {
        Options {
            output: Box::new(output),
            ..self
        }
    }

    /// What the messages of the load call these options.
    pub fn called(self, names: Names) -> Options {
        Options { names, ..self }
    }

    /// What the program finds around it.
    pub(crate) fn around(self) -> Host {
        Host {
            input: self.input,
            args: self.args,
            output: Some(self.output),
            standard: self.standard,
            ..Host::default()
        }
    }
}
