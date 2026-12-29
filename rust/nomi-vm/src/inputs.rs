//! A program that grows as it runs: a session's inputs, each run after the ones
//! before it (`vm.Machine.Extend` and `RunInput` in the Go tree).
//!
//! Each input comes as the image of a whole program, which holds the
//! declarations of the inputs before it too. What is new in it is added to the
//! one image that the session has ([`nomi_image::Image::extend`]), where every
//! function keeps its number. So a function that a value holds stays the
//! function it was. The input's `main` runs in a world of its own, which goes on
//! from the one before: it has what that left of the input, the files it
//! named and each `once` it computed.
//!
//! What an input binds goes through `host fn`s of the program that end in a
//! number. A call of one with a value keeps it under that number, and one with
//! none answers it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use nomi_host::Locales;
use nomi_image::{Image, Instead};
use nomi_rt::{Bytes, Halt, Shared, Str, Value};

use crate::drive::Drive;
use crate::intrinsics::Intrinsic;
use crate::native::Answer;
use crate::output::Sink;
use crate::program::Program;
use crate::run::{ended, run_main, Outcome};
use crate::schedule::{Clock, MainLine, Pace, Stop};
use crate::world::{locked, Host, World};

/// The values that the inputs bound, by their numbers.
#[derive(Clone, Default)]
pub(crate) struct Kept(Arc<Mutex<HashMap<u32, Value>>>);

impl Kept {
    /// What answers the program's own `host fn` of this name.
    pub(crate) fn answers(&self, name: &str) -> Option<Intrinsic> {
        let name = name.strip_prefix("project:")?.trim_end_matches('?');
        let number = name.rsplit(|c: char| !c.is_ascii_digit()).next()?;
        let number: u32 = number.parse().ok()?;
        let kept = self.clone();
        Some(Arc::new(move |_, _, args| {
            let mut kept = locked(&kept.0);
            match <[Value; 1]>::try_from(args) {
                Ok([value]) => {
                    kept.insert(number, value);
                    Ok(Answer::Value(Value::Unit))
                }
                Err(_) => {
                    let value = kept.get(&number).cloned();
                    let value = value.ok_or_else(|| Halt::malformed("a value nothing kept"));
                    value.map(Answer::Value)
                }
            }
        }))
    }
}

/// What an input comes with beside its image.
pub struct Input<'a> {
    /// The files that it carries, by their SHA-256.
    pub files: Vec<(String, Vec<u8>)>,
    /// Which functions of the session it replaces ([`Image::extend`]), when
    /// it replaces any.
    pub instead: Instead<'a>,
    pub replaces: bool,
    /// Whether it runs under the boot of the inputs before it, when it has none.
    pub boots: bool,
    /// How many lines the session wrote above what was typed, in each file.
    pub above: &'a [(String, u32)],
}

/// A session's program and where it stands.
pub struct Inputs {
    image: Image,
    files: HashMap<Str, Bytes>,
    kept: Kept,
    /// That of the last input.
    world: Option<Shared<World>>,
    locales: ReadLocales,
    /// Where each input writes.
    output: Arc<Mutex<Sink>>,
    /// What the first input finds around it.
    host: Option<Host>,
}

type ReadLocales = Arc<dyn Fn() -> Result<Arc<Locales>, String> + Send + Sync>;

impl Inputs {
    /// `locales` reads the locale data, when an input first asks for it.
    pub fn new(
        mut host: Host,
        locales: impl Fn() -> Result<Arc<Locales>, String> + Send + Sync + 'static,
    ) -> Inputs {
        let output = host.output.take().unwrap_or_else(|| Box::new(|_, _| {}));
        Inputs {
            output: Arc::new(Mutex::new(output)),
            image: Image::empty(),
            files: HashMap::new(),
            kept: Kept::default(),
            world: None,
            locales: Arc::new(locales),
            host: Some(host),
        }
    }

    /// Adds the program of an input, and runs it from its boot to its end.
    /// Answers how it failed, as the program's own report says it, when it did.
    /// An input that failed has replaced nothing.
    pub fn run(&mut self, more: &Image, input: Input<'_>) -> Result<Option<String>, Outcome> {
        let before = input.replaces.then(|| self.image.clone());
        let start = self.image.modules.len();
        let grown = self.image.extend(more, input.instead, input.above);
        grown.map_err(|x| Outcome::MachineError(x.to_string()))?;
        if !input.boots {
            let old = self.image.modules.iter_mut().take(start);
            old.for_each(|x| x.boot = None);
        }
        let files = input.files.into_iter();
        let files = files.map(|(sum, held)| (Str::from(sum), Bytes::from(&held[..])));
        self.files.extend(files);
        let program = self.program(self.image.clone())?;
        let pace = Pace::from(Clock::Real);
        let world = match (&self.world, self.host.take()) {
            (Some(world), _) => world.before(program, world, self.sink(), u64::MAX, pace),
            (None, host) => {
                let host = Host {
                    output: Some(self.sink()),
                    ..host.unwrap_or_default()
                };
                World::new(program, u64::MAX, pace, host)
            }
        };
        let world = Shared::new(world);
        let mut line = MainLine::new(world.clone());
        let drive = Drive::start(world.clone(), async move { run_main(&mut line).await });
        drive.finish(pace.workers);
        let ending = drive.take().unwrap_or_else(|| Err(Stop::unended()));
        let failed = !matches!(&ending, Ok(x) if x.report.is_empty());
        match (failed, before) {
            (true, Some(before)) => {
                // The bindings that only this input computed may hold what is
                // of its impls.
                let program = self.program(before.clone())?;
                self.image = before;
                let last = self.world.take();
                let from = last.as_ref().unwrap_or(&world);
                let next = world.before(program, from, self.sink(), u64::MAX, pace);
                self.world = Some(Shared::new(next));
            }
            (failed, _) => {
                if failed {
                    // What it declared is of no other input. Its functions stay
                    // where they are, since a `once` it computed may hold one.
                    self.image.modules.truncate(start);
                }
                self.world = Some(world);
            }
        }
        let report = ending.map_err(ended)?.report;
        Ok(Some(report).filter(|x| !x.is_empty()))
    }

    fn sink(&self) -> Sink {
        let output = self.output.clone();
        Box::new(move |to, octets| (*locked(&output))(to, octets))
    }

    fn program(&self, image: Image) -> Result<Shared<Program>, Halt> {
        let mut program = Program::new(image)?;
        program.kept = Some(self.kept.clone());
        program.embedded = self.files.clone();
        let locales = self.locales.clone();
        program.read_locales_with(move || locales().map_err(Halt::malformed));
        Ok(Shared::new(program))
    }
}
