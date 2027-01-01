//! Instances, and calls that stop at an import.

use std::collections::BTreeMap;
use std::future::{poll_fn, Future};
use std::mem::take;
use std::num::NonZeroUsize;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::task::{Context, Poll, Waker};

use sha2::{Digest, Sha256};
use wasmtime::{
    Cache, CacheConfig, Caller, Config, Engine, Error, Extern, ExternType, Func, FuncType,
    Instance, ResourceLimiter, Store, Val, ValType,
};

use crate::contents::{read, Contents, MOST_PAGES, PAGE};
use crate::run::failed::{trap_of, uninstantiated, Stopped, MOST_FRAMES};
use crate::trap::Trap;

mod failed;

/// The stack of a running call, which ends at a depth of a few million small
/// calls.
const STACK: usize = 80 << 20;

/// What an import's own work has of the stack past that.
const SPARE: usize = 1 << 20;

/// An engine for what WebAssembly 2.0 has.
fn engine(cache: Option<Cache>) -> Result<Engine, String> {
    let mut config = Config::new();
    config
        .cache(cache)
        .max_wasm_stack(STACK)
        .async_stack_size(STACK + SPARE)
        .wasm_backtrace_max_frames(NonZeroUsize::new(MOST_FRAMES))
        .wasm_tail_call(false)
        .wasm_extended_const(false)
        .wasm_multi_memory(false)
        .wasm_memory64(false)
        .wasm_relaxed_simd(false)
        .wasm_wide_arithmetic(false)
        .wasm_custom_page_sizes(false)
        .wasm_function_references(false)
        .wasm_gc(false)
        .wasm_exceptions(false)
        .wasm_stack_switching(false);
    Engine::new(&config).map_err(|error| error.root_cause().to_string())
}

/// wasmtime's cache of machine code in the directory `dir`, or None when it
/// cannot be there. It names what it keeps by the module, by its own version
/// and by the settings and the machine that the code is for.
fn cache_in(dir: &Path) -> Option<Cache> {
    let mut config = CacheConfig::new();
    // Nothing is above this level, so no thread compresses code again.
    let level = config.baseline_compression_level();
    config
        .with_directory(dir)
        .with_optimized_compression_level(level);
    Cache::new(config).ok()
}

/// A compiled module.
pub struct Module {
    contents: Contents,
    code: wasmtime::Module,
}

type Compiling = Arc<OnceLock<Result<Arc<Module>, String>>>;

/// Compiles modules.
pub struct Compiler {
    engine: Engine,
    /// Every module that it compiled, by the SHA-256 of its bytes, so that the
    /// same bytes are compiled once.
    modules: Mutex<BTreeMap<[u8; 32], Compiling>>,
}

/// Nothing that holds one of these locks leaves half a change behind.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Compiler {
    /// One that keeps machine code in the directory `kept`, whose path is
    /// absolute, for another process to read. Without one, or when there can be
    /// none there, each process compiles.
    pub fn new(kept: Option<&Path>) -> Result<Compiler, String> {
        Compiler::over(kept.and_then(cache_in))
    }

    fn over(cache: Option<Cache>) -> Result<Compiler, String> {
        Ok(Compiler {
            engine: engine(cache)?,
            modules: Mutex::default(),
        })
    }

    /// The module in these bytes, or why there is none.
    pub fn compile(&self, data: &[u8]) -> Result<Arc<Module>, String> {
        let sum = Sha256::digest(data).into();
        let compiling = locked(&self.modules).entry(sum).or_default().clone();
        let compiled = compiling.get_or_init(|| {
            let contents = read(data)?;
            let exported = contents.with_memory_exported(data);
            let code = |data: &[u8]| wasmtime::Module::from_binary(&self.engine, data);
            // The places a message names are those in the module as it was given.
            let code = match exported {
                Some(exported) => code(&exported).or_else(|_| code(data)),
                None => code(data),
            };
            let code = code.map_err(|error| error.root_cause().to_string())?;
            Ok(Arc::new(Module { contents, code }))
        });
        compiled.clone()
    }
}

/// What stands between a call that runs in wasmtime and whoever runs it.
#[derive(Default)]
enum Line {
    #[default]
    Quiet,
    /// The module called this import.
    Called(usize, Vec<u64>),
    /// The import answers this.
    Answer(Vec<u64>),
    /// The import does not answer.
    Stop,
    /// Someone looks at the memory while the import has not answered.
    Look(Look),
}

type Look = Box<dyn FnOnce(&mut Memory) + Send>;

/// The memory of an instance, which is empty when it has none.
pub struct Memory<'a>(&'a mut [u8]);

impl Memory<'_> {
    /// How many bytes it has.
    pub fn size(&self) -> u64 {
        self.0.len() as u64
    }

    /// What `see` makes of so many bytes from `at`, or `None` when they are not
    /// all there.
    pub fn read<T>(&self, at: usize, length: usize, see: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let end = at.checked_add(length)?;
        self.0.get(at..end).map(see)
    }

    /// Writes these from `at`, or does nothing when there is no room.
    pub fn write(&mut self, at: usize, data: &[u8]) -> Option<()> {
        let end = at.checked_add(data.len())?;
        self.0.get_mut(at..end)?.copy_from_slice(data);
        Some(())
    }
}

/// What a call waits for that runs outside this engine. Here none does.
pub enum Waits {}

impl Waits {
    pub fn wakes(&self, _: Waker) {
        match *self {}
    }

    pub fn now(self) -> Now {
        match self {}
    }
}

/// A call that whoever drives the program is to run. Here there is none.
pub enum Pending {}

impl Pending {
    pub fn run(self, _: impl Fn() -> bool + Send + Sync + 'static) {
        match self {}
    }
}

/// The next of those calls.
pub fn pending() -> Option<Pending> {
    None
}

/// Whether this engine runs on a page.
pub fn is_on_page() -> bool {
    false
}

/// Answers the import that a module on the page has just called.
pub fn answer_import() {}

/// What an instance is to its imports and to its memory.
struct Host {
    /// The most bytes its memory has.
    limit: u64,
    /// Whether the call that runs asked for more.
    refused: bool,
}

impl ResourceLimiter for Host {
    fn memory_growing(
        &mut self,
        _: usize,
        size: usize,
        most: Option<usize>,
    ) -> Result<bool, Error> {
        // A module that asks for more than it says it has, or than there is
        // to address, is refused by what it says.
        let most = most.map_or(u64::MAX, |most| most as u64);
        let most = most.min(u64::from(MOST_PAGES) * PAGE);
        let size = size as u64;
        self.refused |= size > self.limit && size <= most;
        Ok(size <= self.limit)
    }

    fn table_growing(&mut self, _: usize, _: usize, _: Option<usize>) -> Result<bool, Error> {
        Ok(true)
    }
}

/// An instance that runs nothing.
pub struct Live {
    module: Arc<Module>,
    store: Store<Host>,
    instance: Instance,
    line: Arc<Mutex<Line>>,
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
    /// It runs elsewhere, and this says how far it is once it has woken who
    /// waits.
    Waits(Waits),
    Over(Result<(Live, Vec<u64>), Failed>),
}

type Running = Pin<Box<dyn Future<Output = Result<(Live, Vec<u64>), Failed>> + Send>>;

/// A call that has stopped at an import, with the stack it has so far. Dropping
/// it ends it where it is.
pub struct Called {
    /// Which of [`Contents::imports`].
    pub import: usize,
    /// What the module calls it with.
    pub args: Vec<u64>,
    running: Running,
    line: Arc<Mutex<Line>>,
}

/// Runs a call until it waits for an import or is over.
///
/// The future is wasmtime's, and nothing wakes it: it goes on when it is
/// polled, and it is polled only here.
fn go(mut running: Running, line: Arc<Mutex<Line>>) -> Now {
    let polled = running
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()));
    if let Poll::Ready(over) = polled {
        return Now::Over(over);
    }
    let said = take(&mut *locked(&line));
    match said {
        Line::Called(import, args) => Now::Called(Called {
            import,
            args,
            running,
            line,
        }),
        _ => {
            let what = "the module waits for nothing".to_owned();
            Now::Over(Err(Failed::Trap(Trap::Other(what))))
        }
    }
}

impl Called {
    /// Goes on with what the import answers, or stops the module when it does
    /// not.
    pub fn answer(self, answer: Option<Vec<u64>>) -> Now {
        *locked(&self.line) = answer.map_or(Line::Stop, Line::Answer);
        go(self.running, self.line)
    }

    /// Looks at the instance's memory, which is empty when it has none.
    pub fn with_memory<T: Send + 'static>(
        &mut self,
        look: impl FnOnce(&mut Memory) -> T + Send + 'static,
    ) -> Option<T> {
        let saw = Arc::new(Mutex::new(None));
        let sees = saw.clone();
        let look = move |memory: &mut Memory| *locked(&sees) = Some(look(memory));
        *locked(&self.line) = Line::Look(Box::new(look));
        let waker = &mut Context::from_waker(Waker::noop());
        // The import has no answer, so the call is not over.
        let _ = self.running.as_mut().poll(waker);
        let saw = locked(&saw).take();
        saw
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

    /// Makes an instance, whose memory has at most this many bytes, and runs
    /// the module's start function.
    pub fn instantiate(self: &Arc<Module>, limit: u64) -> Now {
        let line = Arc::<Mutex<Line>>::default();
        let (module, answers) = (self.clone(), line.clone());
        let running = Box::pin(async move {
            let refused = false;
            let mut store = Store::new(module.code.engine(), Host { limit, refused });
            store.limiter(|host| host);
            let mut imports = Vec::new();
            for import in module.code.imports() {
                let ExternType::Func(of) = import.ty() else {
                    let what = format!("{}.{} is no function", import.module(), import.name());
                    return Err(Failed::Uninstantiated(what));
                };
                imports.push(Extern::Func(import_of(
                    &mut store,
                    of,
                    imports.len(),
                    module.contents.memory_name.clone(),
                    answers.clone(),
                )));
            }
            match Instance::new_async(&mut store, &module.code, &imports).await {
                Ok(instance) => {
                    let live = Live {
                        module,
                        store,
                        instance,
                        line: answers,
                    };
                    Ok((live, Vec::new()))
                }
                Err(error) => {
                    let why = uninstantiated(&module.contents, &error);
                    Err(Failed::Uninstantiated(why))
                }
            }
        });
        go(running, line)
    }
}

/// What a module calls as its import at `index`. It says so on the line and
/// waits there.
fn import_of(
    store: &mut Store<Host>,
    of: FuncType,
    index: usize,
    memory: String,
    line: Arc<Mutex<Line>>,
) -> Func {
    let results_of: Arc<[ValType]> = of.results().collect();
    Func::new_async(
        store,
        of,
        move |mut caller: Caller<'_, Host>, args, results| {
            let (line, results_of, memory) = (line.clone(), results_of.clone(), memory.clone());
            *locked(&line) = Line::Called(index, args.iter().map(bits_of).collect());
            let mut asked = false;
            Box::new(poll_fn(move |_| {
                // The first poll belongs to the call itself.
                if !std::mem::replace(&mut asked, true) {
                    return Poll::Pending;
                }
                let said = take(&mut *locked(&line));
                match said {
                    Line::Answer(values) => {
                        let values = results_of.iter().zip(values);
                        for (result, (of, bits)) in results.iter_mut().zip(values) {
                            *result = value_of(of, bits);
                        }
                        Poll::Ready(Ok(()))
                    }
                    Line::Look(look) => {
                        let memory = caller.get_export(&memory).and_then(Extern::into_memory);
                        let memory = memory.map(|memory| memory.data_mut(&mut caller));
                        look(&mut Memory(memory.unwrap_or_default()));
                        Poll::Pending
                    }
                    _ => Poll::Ready(Err(Stopped(index).into())),
                }
            }))
        },
    )
}

impl Live {
    pub fn module(&self) -> &Arc<Module> {
        &self.module
    }

    /// Calls the function exported as `name` with these arguments. One that
    /// it takes and is not given is zero.
    pub fn call(mut self, name: &str, args: &[u64]) -> Now {
        let line = self.line.clone();
        let Some(function) = self.instance.get_func(&mut self.store, name) else {
            let what = format!("there is no function {name}");
            return Now::Over(Err(Failed::Trap(Trap::Other(what))));
        };
        let of = function.ty(&self.store);
        let args = args.iter().copied().chain(std::iter::repeat(0));
        let args: Vec<_> = of
            .params()
            .zip(args)
            .map(|(of, n)| value_of(&of, n))
            .collect();
        let mut results: Vec<_> = of.results().map(|of| value_of(&of, 0)).collect();
        self.store.data_mut().refused = false;
        let running = Box::pin(async move {
            let called = function.call_async(&mut self.store, &args, &mut results);
            match called.await {
                Ok(()) => Ok((self, results.iter().map(bits_of).collect())),
                Err(error) if error.is::<Stopped>() => Err(Failed::Stopped),
                Err(_) if self.store.data().refused => Err(Failed::Trap(Trap::MemoryLimit)),
                Err(error) => Err(Failed::Trap(trap_of(&error))),
            }
        });
        go(running, line)
    }

    /// Its memory, which is empty when it has none.
    pub fn memory(&mut self) -> Memory<'_> {
        let name = &self.module.contents.memory_name;
        let memory = self.instance.get_memory(&mut self.store, name);
        let memory = memory.map(|memory| memory.data_mut(&mut self.store));
        Memory(memory.unwrap_or_default())
    }
}

/// The bits a value crosses with, an i32's and an f32's in the low half.
fn bits_of(value: &Val) -> u64 {
    match value {
        Val::I32(n) => u64::from(*n as u32),
        Val::I64(n) => *n as u64,
        Val::F32(bits) => u64::from(*bits),
        Val::F64(bits) => *bits,
        // No function with one is called.
        _ => 0,
    }
}

fn value_of(of: &ValType, bits: u64) -> Val {
    match of {
        ValType::I32 => Val::I32(bits as i32),
        ValType::I64 => Val::I64(bits as i64),
        ValType::F32 => Val::F32(bits as u32),
        ValType::F64 => Val::F64(bits),
        ValType::V128 => Val::V128(0.into()),
        ValType::Ref(of) => Val::null_ref(of.heap_type()),
    }
}

#[cfg(test)]
mod tests;
