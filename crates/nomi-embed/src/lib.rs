//! Runs Nomi programs inside a Rust program, which calls the functions that they
//! export.
//!
//! ```
//! # #[cfg(feature = "compiler")] {
//! use nomi_embed::{compile_texts, Options, Program};
//!
//! let rules = "\
//! export fn step(count: Int, by: Int) -> Int
//!     count + by
//! end
//! ";
//! let compiled = compile_texts(&[("rules.nomi", rules)])?;
//! let mut program = Program::from_compiled(&compiled, Options::new())?;
//! assert_eq!(program.call("step", "[40, 2]")?, "42");
//! # }
//! # Ok::<(), nomi_embed::Error>(())
//! ```
//!
//! # A program
//!
//! A [`Program`] is loaded from the bytes of a compiled one, a `.nomic` file.
//! [`compile`] and [`compile_texts`] make them, and so does `nomi build
//! --no-vm`. So an application either carries the compiler and the source, or
//! the compiled bytes and the engine alone. The bytes are for the engine of the
//! same version of Nomi, and a load refuses others.
//!
//! The load runs the program's boot, once. The app fields that the boot
//! answered stay, and so does each `once` value that a call forced, so a call
//! reads what those before it left. A call that fails, or that runs past its time
//! limit, ends with the tasks it started, and the next runs as if it had not
//! been. Calls run one at a time, on the thread that makes them, and the tasks
//! that a call leaves go on only while another runs. A program can move to
//! another thread between calls.
//!
//! A program with a boot has a `fn main` too, since a boot is an entry file's.
//! Nothing runs that `main` but [`Program::main`].
//!
//! # Values
//!
//! Arguments and results cross as the text of JSON, by the `FromJson` and the
//! `ToJson` of their types. [`Program::exports`] says what there is to call.
//!
//! # What a program can reach
//!
//! A program has the files, the clock and the network of the process, as `nomi
//! run` gives them, but for what the build leaves out. [`Options::allow_std`] has the load refuse one that can
//! reach more of std than it is allowed, before any of it runs. What a
//! program asks of the application itself is a `host fn` that it declares, and
//! [`Options::answers`] gives the function that answers them.
//!
//! # Features
//!
//! All are on by default, and a build links only what it asks for.
//!
//! - `compiler` has [`compile`] and [`compile_texts`], and links the compiler
//!   and the source of std.
//! - `net` has sockets, TLS and HTTP over them. Without it a program that opens
//!   or listens for a connection is answered an error that says that this build
//!   has no sockets, as a WASI program is, and one that starts TLS over a
//!   connection in memory stops.
//! - `wasmtime` runs the WebAssembly modules of `std::wasm`. It makes machine
//!   code as the program runs, which iOS forbids. Without it a program that
//!   compiles a module stops with an error that says so.
//!
//! # Who uses this
//!
//! `nomi-reactor` is the same for a host that is no Rust program: it gives this
//! crate's functions to the host of a WASI module, and answers a `host fn` by
//! the module's import. What it does beside that is the module's memory and the
//! JSON of its options. `nomi-page` drives a program a step at a time, between
//! the frames of a page, and so stands on [`nomi_vm::Instance`] itself.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use nomi_effects::{held_by_host, HostList};
use nomi_vm::{
    compiled_image, compiled_program, Answer, HostCalls, Instance, Outcome, Refusal, Unanswered,
};

pub use nomi_vm::{Exported, Standard};

pub use options::{Names, Options};
#[cfg(feature = "compiler")]
pub use source::{compile, compile_texts};

mod options;
#[cfg(feature = "compiler")]
mod source;

/// Why there is no program or no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The source is not compiled, for these errors, as `nomi build` prints
    /// them.
    Compile(String),
    /// The bytes are no program that this engine runs, a `host fn` of it is
    /// not answered, or it can reach what it is not allowed.
    Load(String),
    /// The boot, a call or `main` failed.
    Failed {
        /// What the program says of it, which is empty for a `main` that only
        /// exits with a status.
        message: String,
        /// What `nomi run` ends with for it.
        status: u8,
    },
    /// The boot, a call or `main` was stopped after this time, its limit.
    Timeout(Duration),
    /// The program exports no function of this name, or has no `main`.
    UnknownExport(String),
    /// The arguments are not the ones that the function takes.
    Arguments(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Failed { message, status } if message.is_empty() => {
                write!(f, "the program ended with status {status}")
            }
            Error::Timeout(limit) => {
                write!(f, "stopped after {} ms, its time limit", limit.as_millis())
            }
            Error::Compile(why)
            | Error::Load(why)
            | Error::Failed { message: why, .. }
            | Error::UnknownExport(why)
            | Error::Arguments(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

/// A program that is loaded and has booted.
pub struct Program {
    instance: Instance,
    /// How long a call may take that does not say.
    limit: Option<Duration>,
}

impl Program {
    /// Loads a compiled program, the bytes of a `.nomic` file, and runs its
    /// boot.
    ///
    /// ```
    /// use nomi_embed::{Error, Options, Program};
    ///
    /// let refused = Program::from_compiled(b"not a program", Options::new());
    /// assert!(matches!(refused, Err(Error::Load(_))));
    /// ```
    pub fn from_compiled(compiled: &[u8], options: Options) -> Result<Program, Error> {
        let image = compiled_image("the loaded program", compiled).map_err(Error::Load)?;
        Program::from_image(image, options)
    }

    /// Loads the image of a program, which is what follows the header of a
    /// `.nomic` file, and runs its boot. It is for an engine that carries a
    /// program in itself. Nothing says here that the image is for this engine.
    pub fn from_image(image: &[u8], options: Options) -> Result<Program, Error> {
        let limit = options.timeout;
        let names = &options.names;
        let calls = HostCalls {
            name: &names.answers,
            keys: &options.keys,
            call: &options.answer,
        };
        let program = compiled_program(image, Some(calls)).map_err(Error::Load)?;
        let list = |allowed, name| HostList { name, allowed };
        let std = options.std.as_deref().map(|x| list(x, &names.std));
        let host = options.host.as_deref().map(|x| list(x, &names.host));
        if std.is_some() || host.is_some() {
            held_by_host(program.image(), std, host).map_err(Error::Load)?;
        }
        let instance = Instance::start(Arc::new(program), options.around(), false, limit);
        let mut program = Program { instance, limit };
        program.finish(limit)?;
        Ok(program)
    }

    /// The functions that the program exports, in the order it declares them.
    ///
    /// ```
    /// # #[cfg(feature = "compiler")] {
    /// # use nomi_embed::{compile_texts, Options, Program};
    /// let text = "export fn double(n: Int) -> Int\n    n * 2\nend\n";
    /// let compiled = compile_texts(&[("main.nomi", text)])?;
    /// let program = Program::from_compiled(&compiled, Options::new())?;
    /// let [double] = &program.exports()[..] else { panic!() };
    /// assert_eq!(double.params, [("n".to_string(), "Int".to_string())]);
    /// assert_eq!(double.result, "Int");
    /// assert_eq!(double.signature, "double(n: Int) -> Int");
    /// # }
    /// # Ok::<(), nomi_embed::Error>(())
    /// ```
    pub fn exports(&self) -> Vec<Exported> {
        self.instance.exports()
    }

    /// Calls the function that is exported as `name` with the arguments in
    /// `args`, the text of a JSON array, and answers the text of its result in
    /// JSON, which is `null` for Unit. It may take the time that
    /// [`Options::timeout`] says.
    ///
    /// ```
    /// # #[cfg(feature = "compiler")] {
    /// # use nomi_embed::{compile_texts, Error, Options, Program};
    /// # let text = "export fn double(n: Int) -> Int\n    n * 2\nend\n";
    /// # let compiled = compile_texts(&[("main.nomi", text)])?;
    /// # let mut program = Program::from_compiled(&compiled, Options::new())?;
    /// assert_eq!(program.call("double", "[21]")?, "42");
    /// let refused = program.call("double", r#"["x"]"#);
    /// assert!(matches!(refused, Err(Error::Arguments(_))));
    /// # }
    /// # Ok::<(), nomi_embed::Error>(())
    /// ```
    pub fn call(&mut self, name: &str, args: &str) -> Result<String, Error> {
        self.ask(self.limit, |x, limit| x.call(name, args, limit))
    }

    /// [`Program::call`], which may take `limit` and no longer, whatever the
    /// options say.
    ///
    /// ```
    /// # #[cfg(feature = "compiler")] {
    /// # use nomi_embed::{compile_texts, Error, Options, Program};
    /// # use std::time::Duration;
    /// let text = "export fn forever(n: Int) -> Int\n    forever(n + 1)\nend\n";
    /// # let compiled = compile_texts(&[("main.nomi", text)])?;
    /// # let mut program = Program::from_compiled(&compiled, Options::new())?;
    /// let limit = Duration::from_millis(20);
    /// let stopped = program.call_within("forever", "[0]", limit);
    /// assert_eq!(stopped, Err(Error::Timeout(limit)));
    /// # }
    /// # Ok::<(), nomi_embed::Error>(())
    /// ```
    pub fn call_within(
        &mut self,
        name: &str,
        args: &str,
        limit: Duration,
    ) -> Result<String, Error> {
        self.ask(Some(limit), |x, limit| x.call(name, args, limit))
    }

    /// Runs the program's `main`. The program stays loaded after it, and it may
    /// be run again.
    ///
    /// ```
    /// # #[cfg(feature = "compiler")] {
    /// # use nomi_embed::{compile_texts, Options, Program};
    /// let text = "import std::io\n\nfn main()\n    io.print(\"hello\")\nend\n";
    /// let compiled = compile_texts(&[("main.nomi", text)])?;
    /// Program::from_compiled(&compiled, Options::new())?.main()?;
    /// # }
    /// # Ok::<(), nomi_embed::Error>(())
    /// ```
    pub fn main(&mut self) -> Result<(), Error> {
        self.ask(self.limit, Instance::main).map(|_| ())
    }

    fn ask(
        &mut self,
        limit: Option<Duration>,
        what: impl FnOnce(&mut Instance, Option<Duration>) -> Result<(), Unanswered>,
    ) -> Result<String, Error> {
        match what(&mut self.instance, limit) {
            Ok(()) => self.finish(limit),
            Err(no) => told(Err(no), limit),
        }
    }

    fn finish(&mut self, limit: Option<Duration>) -> Result<String, Error> {
        told(self.instance.finish(), limit)
    }
}

/// An answer, or why there is none, which `limit` may be.
fn told(answer: Answer, limit: Option<Duration>) -> Result<String, Error> {
    answer.map_err(|no| match (no.refusal, &no.outcome, limit) {
        (Some(Refusal::Unknown), ..) => Error::UnknownExport(no.why),
        (Some(Refusal::Arguments), ..) => Error::Arguments(no.why),
        (None, Outcome::Stopped, Some(limit)) => Error::Timeout(limit),
        (None, outcome, _) => Error::Failed {
            status: match outcome {
                Outcome::Exited(status) => *status as u8,
                _ => 1,
            },
            message: no.why,
        },
    })
}
