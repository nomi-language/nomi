//! Modules that the page's own engine runs, `WebAssembly` in JavaScript.
//!
//! # The door
//!
//! The page's script has a file ([`DOOR`]) that answers: what is written to it
//! at once is a request, and what is read after that is the answer
//! (`tour/src/lib/engine/webassembly.mjs`). A request is an operation, the number of
//! what it is done to and the rest. An answer is whether it was done, the
//! length of what follows, and that. So this has no `extern` function, which
//! would be `unsafe`. A host without that file runs no module, which is any but a
//! page.
//!
//! A number crosses as JavaScript has it, a float of 64 bits or an integer of
//! 64, so a NaN loses its bits there.
//!
//! # A call
//!
//! JavaScript runs a call to its end, on the stack of who asks. When the
//! module calls an import, the script calls this engine again, on that stack
//! too, and [`answer_import`] has the program go on until there is an answer.
//! So the program must not be in the middle of anything when the call begins,
//! or what it is in the middle of could not go on below. A call is only
//! [`pending`] therefore, and who drives the program runs it between two turns.
//! Of two calls that wait for imports the later one ends first.
//!
//! # Limits
//!
//! JavaScript cannot limit a memory from outside, so a module is compiled with
//! its memory's own limit lowered. That `memory.grow` was refused is not seen,
//! so a trap after it is the trap that it is.

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::{Error, IoSlice, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::task::Waker;

use sha2::{Digest, Sha256};

use crate::contents::{limited, read, Contents, Kind, Type, PAGE};
use crate::trap::Trap;

const DOOR: &str = "/dev/webassembly";

/// What the page's script is asked for.
#[derive(Clone, Copy)]
enum Op {
    Compile = 1,
    Instantiate,
    Call,
    Read,
    Write,
    Size,
    Free,
    /// What the import that a module has just called is given.
    Asked,
    /// What that import answers.
    Answer,
}

static PAGE_SCRIPT: OnceLock<Option<File>> = OnceLock::new();

fn door() -> Option<&'static File> {
    let open = || File::options().read(true).write(true).open(DOOR).ok();
    PAGE_SCRIPT.get_or_init(open).as_ref()
}

/// Whether this engine runs on a page.
pub fn is_on_page() -> bool {
    door().is_some()
}

/// Asks the page's script, which says why when it does not do it.
fn ask(op: Op, on: u32, rest: &[&[u8]]) -> Result<Vec<u8>, String> {
    let said = || -> Result<_, Error> {
        let mut door = door().ok_or(std::io::ErrorKind::Unsupported)?;
        let mut head = [op as u8, 0, 0, 0, 0];
        head[1..].copy_from_slice(&on.to_le_bytes());
        let parts = std::iter::once(&head[..]).chain(rest.iter().copied());
        let parts: Vec<_> = parts.map(IoSlice::new).collect();
        // The script takes it whole.
        #[allow(clippy::unused_io_amount)]
        door.write_vectored(&parts)?;
        let mut head = [0; 5];
        door.read_exact(&mut head)?;
        let [did, length @ ..] = head;
        let mut said = vec![0; u32::from_le_bytes(length) as usize];
        door.read_exact(&mut said)?;
        Ok((did != 0, said))
    };
    match said() {
        Ok((true, said)) => Ok(said),
        Ok((false, why)) => Err(String::from_utf8_lossy(&why).into_owned()),
        Err(error) => Err(error.to_string()),
    }
}

fn number(said: &[u8]) -> Option<u32> {
    said.try_into().ok().map(u32::from_le_bytes)
}

/// The number of something that the page's script holds until this is dropped.
struct Id(u32);

impl Drop for Id {
    fn drop(&mut self) {
        let _ = ask(Op::Free, self.0, &[]);
    }
}

/// Asks for something that the page's script then holds.
fn made(op: Op, on: u32, rest: &[&[u8]]) -> Result<Id, String> {
    let said = ask(op, on, rest)?;
    let unsaid = || "the page's script says no number".to_owned();
    number(&said).map(Id).ok_or_else(unsaid)
}

/// Nothing that holds one of these locks leaves half a change behind.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// --- Values ---------------------------------------------------------------

/// Whether a value is an integer of 64 bits, and its eight bytes.
const VALUE: usize = 9;

/// Values of these types, by the bits that a module holds, as they cross.
fn crossing(types: &[Type], bits: &[u64]) -> Vec<u8> {
    let bits = bits.iter().copied().chain(std::iter::repeat(0));
    let values = types.iter().zip(bits).flat_map(|(of, bits)| {
        let float = match of.kind() {
            Some(Kind::I64) => {
                let mut value = [1; VALUE];
                value[1..].copy_from_slice(&bits.to_le_bytes());
                return value;
            }
            Some(Kind::I32) => f64::from(bits as i32),
            Some(Kind::F32) => f64::from(f32::from_bits(bits as u32)),
            _ => f64::from_bits(bits),
        };
        let mut value = [0; VALUE];
        value[1..].copy_from_slice(&float.to_le_bytes());
        value
    });
    values.collect()
}

/// The bits of values of these types that crossed.
fn bits_of(types: &[Type], crossed: &[u8]) -> Vec<u64> {
    let values = types.iter().zip(crossed.as_chunks::<VALUE>().0);
    let bits = values.map(|(of, value)| {
        let bits = value.last_chunk().copied().map_or(0, u64::from_le_bytes);
        let float = f64::from_bits(bits);
        match of.kind() {
            Some(Kind::I32) => u64::from(float as i32 as u32),
            Some(Kind::F32) => u64::from((float as f32).to_bits()),
            _ => bits,
        }
    });
    bits.collect()
}

// --- Modules --------------------------------------------------------------

/// What the memory of an instance has when the program names no limit, 256 MiB
/// in pages. A module is compiled for that first.
const USUAL: u32 = 4096;

/// A compiled module.
pub struct Module {
    contents: Contents,
    data: Vec<u8>,
    /// It with its memory limited to so many pages.
    limited: Mutex<BTreeMap<u32, Arc<Id>>>,
}

/// Compiles modules.
pub struct Compiler {
    /// Every module that it compiled, by the SHA-256 of its bytes, so that the
    /// same bytes are compiled once.
    modules: Mutex<BTreeMap<[u8; 32], Arc<Module>>>,
}

impl Compiler {
    /// There is no machine code to keep. Without a page there is no compiler.
    pub fn new(_: Option<&Path>) -> Result<Compiler, String> {
        let none = || "std::wasm in this build of the engine".to_owned();
        let modules = Mutex::default();
        door().map(|_| Compiler { modules }).ok_or_else(none)
    }

    /// The module in these bytes, or why there is none.
    pub fn compile(&self, data: &[u8]) -> Result<Arc<Module>, String> {
        let sum = Sha256::digest(data).into();
        if let Some(module) = locked(&self.modules).get(&sum) {
            return Ok(module.clone());
        }
        let contents = read(data)?;
        let exported = contents.with_memory_exported(data);
        let data = exported.unwrap_or_else(|| data.to_vec());
        let module = Arc::new(Module {
            contents,
            data,
            limited: Mutex::default(),
        });
        module.within(USUAL)?;
        locked(&self.modules).insert(sum, module.clone());
        Ok(module)
    }
}

impl Module {
    pub fn contents(&self) -> &Contents {
        &self.contents
    }

    /// Whether the memory it starts with is within this many bytes.
    pub fn starts_within(&self, limit: u64) -> bool {
        u64::from(self.contents.memory.unwrap_or(0)) <= limit / PAGE
    }

    /// It with at most this many pages of memory.
    fn within(&self, pages: u32) -> Result<Arc<Id>, String> {
        let mut all = locked(&self.limited);
        let limited = limited(&self.contents, &self.data, pages);
        // Every limit that is none is one module.
        let pages = limited.as_ref().map_or(u32::MAX, |_| pages);
        if let Some(module) = all.get(&pages) {
            return Ok(module.clone());
        }
        let data = limited.as_ref().unwrap_or(&self.data);
        let module = Arc::new(made(Op::Compile, 0, &[data])?);
        all.insert(pages, module.clone());
        Ok(module)
    }

    /// Makes an instance, whose memory has at most this many bytes, and runs
    /// the module's start function.
    pub fn instantiate(self: &Arc<Module>, limit: u64) -> Now {
        let pages = u32::try_from(limit / PAGE).unwrap_or(u32::MAX);
        match self.within(pages) {
            Ok(id) => {
                let request = (Op::Instantiate, id, Vec::new());
                Now::Waits(Waits::new(self.clone(), None, request, Vec::new()))
            }
            Err(why) => Now::Over(Err(Failed::Uninstantiated(why))),
        }
    }

    /// Why an instance was not made. The start function runs last, and fails as
    /// in any call.
    fn uninstantiated(&self, why: String) -> Failed {
        let runs = self.contents.starts && self.contents.outside.is_none();
        let trap = Trap::known_of_page(&why).filter(|_| runs);
        trap.map_or(Failed::Uninstantiated(why), Failed::Trap)
    }
}

// --- Calls ----------------------------------------------------------------

/// An instance that runs nothing.
pub struct Live {
    module: Arc<Module>,
    id: Arc<Id>,
}

/// The memory of an instance, which is empty when it has none.
pub struct Memory<'a>(Option<&'a Id>);

impl Memory<'_> {
    /// How many bytes it has.
    pub fn size(&self) -> u64 {
        let said = self.0.and_then(|id| ask(Op::Size, id.0, &[]).ok());
        let size = said.and_then(|said| said.try_into().ok());
        size.map_or(0, |size| f64::from_le_bytes(size) as u64)
    }

    /// What `see` makes of so many bytes from `at`, or `None` when they are not
    /// all there.
    pub fn read<T>(&self, at: usize, length: usize, see: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let part = [at, length].map(|n| u32::try_from(n).map(u32::to_le_bytes));
        let [at, length] = part;
        let part = ask(Op::Read, self.0?.0, &[&at.ok()?, &length.ok()?]);
        part.ok().map(|part| see(&part))
    }

    /// Writes these from `at`, or does nothing when there is no room.
    pub fn write(&mut self, at: usize, data: &[u8]) -> Option<()> {
        let at = u32::try_from(at).ok()?.to_le_bytes();
        ask(Op::Write, self.0?.0, &[&at, data]).ok().map(|_| ())
    }
}

/// Why a call is over without results.
pub enum Failed {
    Trap(Trap),
    /// An import did not answer.
    Stopped,
    /// There is no instance, for this reason.
    Uninstantiated(String),
}

/// How far a call into an instance is.
pub enum Now {
    /// It waits for an import.
    Called(Called),
    /// It is to run or runs, and this says how far it is once it has woken who
    /// waits.
    Waits(Waits),
    Over(Result<(Live, Vec<u64>), Failed>),
}

/// What stands between a call and whoever waits for it.
#[derive(Default)]
enum Line {
    #[default]
    Quiet,
    /// The module called this import.
    Called(usize, Vec<u64>),
    /// The import answers this, or does not.
    Answer(Option<Vec<u64>>),
    /// The call is over, with this of the page's script.
    Over(Result<Vec<u8>, String>),
}

struct Talk {
    module: Arc<Module>,
    line: Mutex<Line>,
    waker: Mutex<Option<Waker>>,
    /// Whether an import did not answer.
    stopped: Mutex<bool>,
    request: (Op, Arc<Id>, Vec<u8>),
}

impl Talk {
    /// Tells who waits for the call.
    fn says(&self, line: Line) {
        *locked(&self.line) = line;
        let waker = locked(&self.waker).take();
        waker.into_iter().for_each(Waker::wake);
    }

    /// Tells the module, unless the call is over.
    fn answers(&self, answer: Option<Vec<u64>>) {
        let mut line = locked(&self.line);
        if !matches!(*line, Line::Over(_)) {
            *line = Line::Answer(answer);
        }
    }
}

/// A call that is to run or runs. Dropping it stops the module at its import.
pub struct Waits {
    talk: Arc<Talk>,
    /// The instance, or `None` for a call that makes one.
    on: Option<Live>,
    results: Vec<Type>,
}

/// Calls that nobody has begun with yet.
static PENDING: Mutex<VecDeque<Weak<Talk>>> = Mutex::new(VecDeque::new());

impl Waits {
    fn new(
        module: Arc<Module>,
        on: Option<Live>,
        request: (Op, Arc<Id>, Vec<u8>),
        results: Vec<Type>,
    ) -> Waits {
        let talk = Arc::new(Talk {
            module,
            line: Mutex::default(),
            waker: Mutex::default(),
            stopped: Mutex::default(),
            request,
        });
        locked(&PENDING).push_back(Arc::downgrade(&talk));
        Waits { talk, on, results }
    }

    /// Has it wake this one when there is more to say.
    pub fn wakes(&self, waker: Waker) {
        if let Line::Called(..) | Line::Over(_) = *locked(&self.talk.line) {
            return waker.wake();
        }
        *locked(&self.talk.waker) = Some(waker);
    }

    pub fn now(mut self) -> Now {
        let mut line = locked(&self.talk.line);
        let over = match std::mem::take(&mut *line) {
            Line::Called(import, args) => {
                drop(line);
                let waits = self;
                return Now::Called(Called {
                    import,
                    args,
                    waits,
                });
            }
            Line::Over(over) => over,
            other => {
                *line = other;
                drop(line);
                return Now::Waits(self);
            }
        };
        drop(line);
        let stopped = *locked(&self.talk.stopped);
        Now::Over(match (over, self.on.take()) {
            (Ok(crossed), Some(live)) => Ok((live, bits_of(&self.results, &crossed))),
            (Ok(said), None) => match number(&said) {
                Some(id) => {
                    let (module, id) = (self.talk.module.clone(), Arc::new(Id(id)));
                    Ok((Live { module, id }, Vec::new()))
                }
                None => Err(Failed::Uninstantiated("it has no number".to_owned())),
            },
            (Err(_), _) if stopped => Err(Failed::Stopped),
            (Err(why), None) => Err(self.talk.module.uninstantiated(why)),
            (Err(why), _) => Err(Failed::Trap(Trap::of_page(&why))),
        })
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.talk.answers(None);
    }
}

/// A call that waits for an import's answer. Dropping it stops the module.
pub struct Called {
    /// Which of [`Contents::imports`].
    pub import: usize,
    /// What the module calls it with.
    pub args: Vec<u64>,
    waits: Waits,
}

impl Called {
    /// Goes on with what the import answers, or stops the module when it does
    /// not.
    pub fn answer(self, answer: Option<Vec<u64>>) -> Now {
        self.waits.talk.answers(answer);
        self.waits.now()
    }

    /// Looks at the instance's memory, which is empty when it has none, and
    /// while its start function runs.
    pub fn with_memory<T: Send + 'static>(
        &mut self,
        look: impl FnOnce(&mut Memory) -> T + Send + 'static,
    ) -> Option<T> {
        let on = self.waits.on.as_ref().map(|live| &*live.id);
        Some(look(&mut Memory(on)))
    }
}

impl Live {
    pub fn module(&self) -> &Arc<Module> {
        &self.module
    }

    /// Calls the function exported as `name` with these arguments. One that
    /// it takes and is not given is zero.
    pub fn call(self, name: &str, args: &[u64]) -> Now {
        let Some(of) = self.module.contents.exports.get(name) else {
            let what = format!("there is no function {name}");
            return Now::Over(Err(Failed::Trap(Trap::Other(what))));
        };
        let mut rest = (name.len() as u32).to_le_bytes().to_vec();
        rest.extend_from_slice(name.as_bytes());
        rest.extend(crossing(&of.params, args));
        let (module, id, results) = (self.module.clone(), self.id.clone(), of.results.clone());
        Now::Waits(Waits::new(
            module,
            Some(self),
            (Op::Call, id, rest),
            results,
        ))
    }

    /// Its memory, which is empty when it has none.
    pub fn memory(&mut self) -> Memory<'_> {
        Memory(Some(&self.id))
    }
}

/// Has the program go on for a while. It answers false when nothing in it can.
type GoesOn = Arc<dyn Fn() -> bool + Send + Sync>;

/// The calls that are on the stack, each with what goes on below it.
static RUNNING: Mutex<Vec<(Arc<Talk>, GoesOn)>> = Mutex::new(Vec::new());

/// A call that whoever drives the program is to run.
pub struct Pending(Arc<Talk>);

/// The next of those calls that somebody waits for.
pub fn pending() -> Option<Pending> {
    let mut all = locked(&PENDING);
    std::iter::from_fn(|| all.pop_front())
        .find_map(|talk| talk.upgrade())
        .map(Pending)
}

impl Pending {
    /// Runs it to its end, with the program going on by `goes_on` while the
    /// module waits for an import.
    pub fn run(self, goes_on: impl Fn() -> bool + Send + Sync + 'static) {
        let Pending(talk) = self;
        locked(&RUNNING).push((talk.clone(), Arc::new(goes_on)));
        let (op, on, rest) = &talk.request;
        let over = ask(*op, on.0, &[rest]);
        locked(&RUNNING).pop();
        talk.says(Line::Over(over));
    }
}

/// Answers the import that a module on the page has just called, for which the
/// page's script calls this engine while that call stands on the stack.
pub fn answer_import() {
    let Some((talk, goes_on)) = locked(&RUNNING).last().cloned() else {
        return;
    };
    let imports = &talk.module.contents.imports;
    let asked = ask(Op::Asked, 0, &[]).unwrap_or_default();
    let import = asked.split_first_chunk().map(|(at, args)| {
        let at = u32::from_le_bytes(*at) as usize;
        (at, args, imports.get(at))
    });
    let Some((at, args, Some(import))) = import else {
        return;
    };
    talk.says(Line::Called(at, bits_of(&import.signature.params, args)));
    let mut can = true;
    let answer = loop {
        if let line @ Line::Answer(_) = &mut *locked(&talk.line) {
            break std::mem::take(line);
        }
        if !can {
            break Line::Quiet;
        }
        can = goes_on();
    };
    match answer {
        Line::Answer(Some(bits)) => {
            let answer = crossing(&import.signature.results, &bits);
            let _ = ask(Op::Answer, 0, &[&answer]);
        }
        // The page's script stops a module whose import has no answer.
        _ => *locked(&talk.stopped) = true,
    }
}
