//! `std::wasm`: modules, their instances, and the program's functions that
//! answer their imports (internal/stdwasm/wasm.go).
//!
//! `nomi-wasm` runs a module. A failure crosses as a list of texts, its kind
//! first, as wasm.go's "Failures" says.
//!
//! One operation at a time is on an instance. A call into it, which may wait
//! for the function of an import, takes the instance out until it is over
//! ([`Work`]), and any other waits its turn. Neither that wait nor the call is
//! ended by a cancel of the task. An import's function runs whole too, unless
//! the program gave what to answer while the task stops.
//!
//! On a page a call is run by whoever drives the program (`nomi-wasm`'s
//! documentation, "On a page"), and until then the operation waits as for
//! something outside the program.

use std::mem::replace;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};
use nomi_wasm::{
    Called, Compiler, Failed, Kind, Live, Memory as Octets, Module, Now, Trap, Type, Waits, PAGE,
};

use crate::ask::{begin, Operation, Outside, Turn, Wants};
use crate::streams::locked;
use crate::value::{Answer, Arg, Tried};
use crate::{argument, Acting, Context, Reply};

/// Where the machine code of modules is kept.
static KEPT: OnceLock<fn() -> Option<PathBuf>> = OnceLock::new();

/// Has the machine code of the modules that this process compiles kept in the
/// directory that `place` answers, whose path is absolute. The first one stays,
/// and it is asked when a program first compiles a module. A process that never
/// calls this keeps none.
pub fn keep_modules_in(place: fn() -> Option<PathBuf>) {
    let _ = KEPT.set(place);
}

/// The one compiler of the process, or why it has none.
static COMPILER: LazyLock<Result<Compiler, String>> = LazyLock::new(|| {
    let kept = KEPT.get().and_then(|place| place());
    Compiler::new(kept.as_deref())
});

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name.strip_prefix("wasm/host.")? {
        "compile" => |_, a| {
            let compiler = COMPILER.as_ref().map_err(Halt::unsupported)?;
            let compiled = compiler.compile(argument(a, 0)?);
            let compiled = compiled.map(|module| Shared::new(Compiled(module)));
            Ok(Reply::Value(Tried(compiled).answer()))
        },
        "instantiate" => |cx, a| {
            let module = argument::<Shared<Compiled>>(a, 0)?.0.clone();
            let limit = limit_of(argument(a, 8)?);
            match given(&module, a)? {
                Ok(given) => {
                    let state = argument::<&Value>(a, 7)?.clone();
                    let on = Instance::new(module, given, state, limit);
                    begin(cx, Work::new(on, Does::Make))
                }
                Err(refused) => Ok(Reply::Value(Tried::<(), _>(Err(refused)).answer())),
            }
        },
        "run" => |cx, a| {
            let module = argument::<Shared<Compiled>>(a, 0)?.0.clone();
            if let [import, ..] = &module.contents().imports[..] {
                let refused = missing(&import.module, &import.name);
                return Ok(Reply::Value(Tried::<(), _>(Err(refused)).answer()));
            }
            let does = Does::Once(text(a, 1)?, octets(a, 2)?);
            let on = Instance::new(module, Vec::new(), Value::Unit, limit_of(argument(a, 3)?));
            begin(cx, Work::new(on, does))
        },
        "call" => |cx, a| on(cx, a, Does::Call(text(a, 1)?, argument(a, 2)?)),
        "run_on" => |cx, a| on(cx, a, Does::Run(text(a, 1)?, octets(a, 2)?)),
        "read" => |cx, a| on(cx, a, Does::Look(Looks::reading(a)?)),
        "write" => |cx, a| on(cx, a, Does::Look(Looks::writing(a)?)),
        "size" => |cx, a| on(cx, a, Does::Look(Looks::Size)),
        "drop" => |cx, a| on(cx, a, Does::Drop),
        "memory_read" => |_, a| during(a, Looks::reading(a)?),
        "memory_write" => |_, a| during(a, Looks::writing(a)?),
        "memory_size" => |_, a| during(a, Looks::Size),
        _ => return None,
    })
}

fn text(a: &[Value], at: usize) -> Result<String, Halt> {
    argument::<&str>(a, at).map(str::to_owned)
}

fn octets(a: &[Value], at: usize) -> Result<Bytes, Halt> {
    argument::<&Bytes>(a, at).cloned()
}

/// Starts an operation on the instance that is the first argument.
fn on(cx: &mut dyn Context, a: &[Value], does: Does) -> Result<Reply, Halt> {
    begin(cx, Work::new(argument(a, 0)?, does))
}

/// A compiled module.
struct Compiled(Arc<Module>);

impl Opaque for Compiled {
    fn type_name(&self) -> &str {
        "wasm/host.Compiled"
    }
}

/// What a failure crosses as.
type Texts = Vec<String>;

fn missing(module: &str, name: &str) -> Texts {
    ["missing_import", module, name].map(str::to_owned).into()
}

fn no_export(name: &str) -> Texts {
    ["no_export", name].map(str::to_owned).into()
}

fn mismatch(what: impl Into<String>) -> Texts {
    vec!["mismatch".to_owned(), what.into()]
}

fn failed(how: &str, trap: &Trap) -> Texts {
    let mut texts = vec![how.to_owned()];
    texts.extend(trap.fields());
    texts
}

/// A memory limit in bytes, in whole pages: at most what 32 bits address.
fn limit_of(limit: &Int) -> usize {
    let limit = limit.as_i64().and_then(|n| usize::try_from(n).ok());
    let pages = limit.map_or(65536, |limit| (limit / PAGE).min(65536));
    pages * PAGE
}

// --- Values ---------------------------------------------------------------

/// Each kind, as the program numbers it.
fn number(kind: Kind) -> i64 {
    kind as i64
}

/// The kinds of the types that have one.
fn kinds(types: &[Type]) -> Vec<i64> {
    let kinds = types.iter().filter_map(|of| of.kind());
    kinds.map(number).collect()
}

fn name(kind: i64) -> &'static str {
    let [first, ..] = Kind::ALL;
    let at = (kind & 3) as usize;
    Kind::ALL.get(at).unwrap_or(&first).name()
}

/// Kinds as std::wasm's `ValueType` is written.
fn listed(kinds: &[i64]) -> String {
    let names: Vec<_> = kinds.iter().map(|&kind| name(kind)).collect();
    format!("[{}]", names.join(", "))
}

const I32: i64 = Kind::I32 as i64;
const I64: i64 = Kind::I64 as i64;
const F32: i64 = Kind::F32 as i64;

/// A value's bits as a module holds them.
fn inward(kind: i64, bits: i64) -> u64 {
    match kind {
        I32 | F32 => u64::from(bits as u32),
        _ => bits as u64,
    }
}

/// The two numbers a value crosses to the program as.
fn outward(kind: i64, bits: u64) -> [i64; 2] {
    let bits = match kind {
        I32 => i64::from(bits as i32),
        F32 => i64::from(bits as u32),
        _ => bits as i64,
    };
    [kind, bits]
}

/// The values of a list of such pairs: their kinds, and their bits as a
/// module holds them. A number that is left over counts for nothing.
fn pairs(crossed: &[i64]) -> (Vec<i64>, Vec<u64>) {
    let pairs = crossed.chunks_exact(2).filter_map(|pair| match *pair {
        [kind, bits] => Some((kind, inward(kind, bits))),
        _ => None,
    });
    pairs.unzip()
}

/// Values of these kinds, as they cross to the program.
fn crossing(kinds: &[i64], bits: &[u64]) -> Vec<i64> {
    let values = kinds.iter().zip(bits);
    values
        .flat_map(|(&kind, &bits)| outward(kind, bits))
        .collect()
}

// --- Imports --------------------------------------------------------------

/// The program's function for an import of the module.
struct Given {
    function: Value,
    /// What the import answers when its task stops, or `None` for one whose
    /// function then runs whole.
    stopping: Option<Vec<u64>>,
}

/// The program's function for each import of `module`, or why one does not fit
/// (`Instantiate`).
fn given(module: &Module, a: &[Value]) -> Result<Result<Vec<Given>, Texts>, Halt> {
    let (modules, names) = (argument::<Vec<&str>>(a, 1)?, argument::<Vec<&str>>(a, 2)?);
    let (params, results) = (argument::<Vec<_>>(a, 3)?, argument::<Vec<_>>(a, 4)?);
    let stops: Vec<Vec<i64>> = argument(a, 5)?;
    let functions: Vec<&Value> = argument(a, 6)?;
    let find = |import: &nomi_wasm::Import| -> Result<Given, Texts> {
        let (module, name) = (&import.module, &import.name);
        let mut named = modules.iter().zip(&names);
        // The last of two for one import counts.
        let at = named.rposition(|(m, n)| m == module && n == name);
        let at = at.ok_or_else(|| missing(module, name))?;
        let of = |list: &[Vec<i64>]| list.get(at).cloned().unwrap_or_default();
        let what = format!("the module's import {module}.{name}");
        let (wants, has) = (kinds(&import.signature.params), of(&params));
        if wants != has {
            let (wants, has) = (listed(&wants), listed(&has));
            let why = format!("{what} takes {wants}, and the Nomi function declares {has}");
            return Err(mismatch(why));
        }
        let (wants, has) = (kinds(&import.signature.results), of(&results));
        if wants != has {
            let (wants, has) = (listed(&wants), listed(&has));
            let why = format!("{what} returns {wants}, and the Nomi function declares {has}");
            return Err(mismatch(why));
        }
        let stopping = match of(&stops).split_first() {
            None => None,
            Some((_, answer)) => {
                let (has, answer) = pairs(answer);
                if wants != has {
                    let (wants, has) = (listed(&wants), listed(&has));
                    let theirs = "the Nomi function's answer while its task stops is";
                    return Err(mismatch(format!(
                        "{what} returns {wants}, and {theirs} {has}"
                    )));
                }
                Some(answer)
            }
        };
        let function = functions.get(at).map(|&function| function.clone());
        let function = function.unwrap_or(Value::Unit);
        Ok(Given { function, stopping })
    };
    Ok(module.contents().imports.iter().map(find).collect())
}

/// Why no function answers the module's imports, whatever a program gives
/// (`linkImports`).
fn unlinkable(module: &Module) -> Option<Texts> {
    let contents = module.contents();
    if let Some((module, name)) = &contents.other {
        return Some(missing(module, name));
    }
    for (at, import) in contents.imports.iter().enumerate() {
        let what = format!("{}.{}", import.module, import.name);
        let mut before = contents.imports.iter().take(at);
        let same =
            |of: &&nomi_wasm::Import| (&of.module, &of.name) == (&import.module, &import.name);
        if let Some(first) = before.find(same) {
            if first.signature != import.signature {
                let why = format!("the module imports {what} twice, with two signatures");
                return Some(mismatch(why));
            }
            continue;
        }
        let mut types = import
            .signature
            .params
            .iter()
            .chain(&import.signature.results);
        if let Some(of) = types.find(|of| of.kind().is_none()) {
            let why = format!("the import {what} has a {}", of.name());
            return Some(mismatch(format!("{why}, which std::wasm has no value for")));
        }
    }
    None
}

// --- Memory ---------------------------------------------------------------

/// What is done with an instance's memory.
enum Looks {
    Read(Int, Int),
    Write(Int, Bytes),
    Size,
}

impl Looks {
    fn reading(a: &[Value]) -> Result<Looks, Halt> {
        let (at, length) = (argument::<&Int>(a, 1)?, argument::<&Int>(a, 2)?);
        Ok(Looks::Read(at.clone(), length.clone()))
    }

    fn writing(a: &[Value]) -> Result<Looks, Halt> {
        Ok(Looks::Write(argument::<&Int>(a, 1)?.clone(), octets(a, 2)?))
    }

    fn at(&self, memory: &mut Octets) -> Value {
        match self {
            Looks::Size => Tried::<_, Texts>(Ok(size(memory))).answer(),
            Looks::Read(at, length) => Tried(read(memory, at, length)).answer(),
            Looks::Write(at, data) => Tried(write(memory, at, data)).answer(),
        }
    }
}

/// The size of a memory in bytes. Go has it in 32 bits, so one of 4 GiB says
/// it has none.
fn size(memory: &Octets) -> i64 {
    i64::from(memory.size() as u32)
}

/// Where a part of the memory begins and how long it is, or the failure.
fn span(memory: &Octets, at: &Int, length: &Int) -> Result<(usize, usize), Texts> {
    let size = size(memory);
    let part = || {
        let (at, length) = (at.as_i64()?, length.as_i64()?);
        let fits = at >= 0 && length >= 0 && at.checked_add(length)? <= size;
        fits.then_some((usize::try_from(at).ok()?, usize::try_from(length).ok()?))
    };
    part().ok_or_else(|| outside(size))
}

fn outside(size: i64) -> Texts {
    vec!["out_of_range".to_owned(), size.to_string()]
}

fn read(memory: &Octets, at: &Int, length: &Int) -> Result<Bytes, Texts> {
    let (at, length) = span(memory, at, length)?;
    let part = memory.read(at, length, |part| Bytes::from(part));
    part.ok_or_else(|| outside(size(memory)))
}

fn write(memory: &mut Octets, at: &Int, data: &[u8]) -> Result<(), Texts> {
    let (at, _) = span(memory, at, &Int::from(data.len() as u64))?;
    let wrote = memory.write(at, data);
    wrote.ok_or_else(|| outside(size(memory)))
}

/// The memory that the function of an import is given, by the call that waits
/// for it. The call goes on with the function's answer, and then there is no
/// memory here.
struct Memory(Mutex<Option<Called>>);

impl Opaque for Memory {
    fn type_name(&self) -> &str {
        "wasm/host.Memory"
    }
}

/// Does this with the memory that is the first argument.
fn during(a: &[Value], looks: Looks) -> Result<Reply, Halt> {
    let memory: Shared<Memory> = argument(a, 0)?;
    let mut called = locked(&memory.0);
    let Some(called) = &mut *called else {
        let expired = vec!["expired".to_owned()];
        return Ok(Reply::Value(Tried::<(), _>(Err(expired)).answer()));
    };
    let saw = called.with_memory(move |memory| looks.at(memory));
    let gone = || Halt::malformed("a memory of no call");
    saw.map(Reply::Value).ok_or_else(gone)
}

// --- Instances ------------------------------------------------------------

/// The kinds of what a function takes and returns.
struct Kinds {
    params: Vec<i64>,
    results: Vec<i64>,
}

/// An instance of a module.
struct Instance {
    module: Arc<Module>,
    given: Vec<Given>,
    limit: usize,
    held: Mutex<Held>,
}

struct Held {
    /// What the program gave the instance to hold, or what the last import
    /// left there.
    state: Value,
    is: Is,
}

enum Is {
    Idle(Live),
    /// An operation has it.
    Busy,
    Dead(Trap),
    Dropped,
}

impl Opaque for Instance {
    fn type_name(&self) -> &str {
        "wasm/host.Live"
    }

    fn take_values(&mut self) -> Vec<Value> {
        let held = self.held.get_mut();
        let state = held.map(|held| replace(&mut held.state, Value::Unit));
        let functions = self.given.drain(..).map(|given| given.function);
        functions.chain(state).collect()
    }
}

impl Instance {
    /// One that the operation that makes it has.
    fn new(module: Arc<Module>, given: Vec<Given>, state: Value, limit: usize) -> Shared<Instance> {
        let is = Is::Busy;
        Shared::new(Instance {
            module,
            given,
            limit,
            held: Mutex::new(Held { state, is }),
        })
    }

    /// The kinds that a function it exports takes and returns, or `None`. The
    /// answer is an `Err` for one with a type that has no value.
    fn exported(&self, name: &str) -> Option<Result<Kinds, ()>> {
        let of = self.module.contents().exports.get(name)?;
        let (params, results) = (kinds(&of.params), kinds(&of.results));
        let all = params.len() == of.params.len() && results.len() == of.results.len();
        Some(all.then_some(Kinds { params, results }).ok_or(()))
    }
}

/// What a program asked of an instance.
enum Does {
    /// To be made.
    Make,
    /// To be made, to [`Does::Run`] and to be gone.
    Once(String, Bytes),
    Call(String, Vec<i64>),
    /// To call this function over these bytes, by the convention of
    /// `wasm.run`.
    Run(String, Bytes),
    Look(Looks),
    Drop,
}

/// What the module does for the operation.
enum Stage {
    /// Nothing: the operation waits for the instance, or has given it back.
    Waits,
    /// Its start function runs.
    Starts,
    Initializes,
    Calls,
    /// It makes room for the input of a run.
    Allocates,
    Runs,
}

/// An operation on an instance, which has the instance while the module runs.
struct Work {
    on: Shared<Instance>,
    does: Does,
    stage: Stage,
    /// What the function of an import was given, while that runs.
    asked: Option<Shared<Memory>>,
    /// The call, while it runs elsewhere.
    waits: Option<Waits>,
    /// How an import failed, before the module stopped for it.
    trap: Option<Trap>,
    /// How long it has waited for the instance, in nanoseconds.
    waited: u64,
}

/// Has the module run, which it may do without end.
fn away(cx: &mut dyn Context, run: impl FnOnce() -> Now) -> Result<Now, Halt> {
    let (mut run, mut now) = (Some(run), None);
    cx.away(&mut || now = run.take().map(|run| run()));
    now.ok_or_else(|| Halt::malformed("a module that did not run"))
}

impl Work {
    fn new(on: Shared<Instance>, does: Does) -> Work {
        Work {
            on,
            does,
            stage: Stage::Waits,
            asked: None,
            waits: None,
            trap: None,
            waited: 0,
        }
    }

    /// Waits a while for the instance: longer the longer it has waited, so
    /// that a long call costs those behind it little.
    fn wait(&mut self) -> Turn<Value> {
        let time = (self.waited / 4).clamp(200_000, 10_000_000);
        self.waited = self.waited.saturating_add(time);
        Turn::Wait(Wants::Whole(Box::new(Wants::Time(time))))
    }

    fn start(&mut self, cx: &mut dyn Context) -> Result<Turn<Value>, Halt> {
        if let Does::Make | Does::Once(..) = self.does {
            let module = &self.on.module;
            if let Some(refused) = unlinkable(module) {
                return Ok(self.refuse(None, refused));
            }
            if !module.starts_within(self.on.limit) {
                return Ok(self.refuse(None, failed("trapped", &Trap::MemoryLimit)));
            }
            self.stage = Stage::Starts;
            let now = away(cx, || module.instantiate(self.on.limit))?;
            return self.go_on(cx, now);
        }
        let on = self.on.clone();
        let mut held = locked(&on.held);
        let live = match (&mut held.is, &self.does) {
            (Is::Busy, _) => return Ok(self.wait()),
            (_, Does::Drop) => {
                let was = replace(&mut held.is, Is::Dropped);
                let state = held.state.clone();
                drop((held, was));
                return Ok(Turn::Done(state));
            }
            (Is::Dropped, _) => return Ok(refused(vec!["dropped".to_owned()])),
            (Is::Dead(trap), _) => return Ok(refused(failed("dead", trap))),
            (Is::Idle(live), Does::Look(looks)) => {
                return Ok(Turn::Done(looks.at(&mut live.memory())));
            }
            (is @ Is::Idle(_), _) => replace(is, Is::Busy),
        };
        drop(held);
        let Is::Idle(live) = live else {
            return Err(Halt::malformed("an instance that is not there"));
        };
        self.stage = Stage::Calls;
        self.enter(cx, live)
    }

    /// Calls the function of the program's choice.
    fn enter(&mut self, cx: &mut dyn Context, live: Live) -> Result<Turn<Value>, Halt> {
        let (name, args) = match &self.does {
            Does::Call(name, args) => (name, args),
            Does::Run(name, input) | Does::Once(name, input) => {
                if let Some(why) = self.unfit(name, input) {
                    return Ok(self.refuse(Some(live), why));
                }
                self.stage = Stage::Allocates;
                let now = away(cx, || live.call("alloc", &[input.len() as u64]))?;
                return self.go_on(cx, now);
            }
            _ => return Err(Halt::malformed("a call of no function")),
        };
        let why = match self.on.exported(name) {
            None => no_export(name),
            Some(Err(())) => {
                let what = "takes or returns a type std::wasm has no value for";
                mismatch(format!("{name} {what}"))
            }
            Some(Ok(Kinds { params, .. })) => {
                let (given, args) = pairs(args);
                if given == params {
                    let now = away(cx, || live.call(name, &args))?;
                    return self.go_on(cx, now);
                }
                let (params, given) = (listed(&params), listed(&given));
                mismatch(format!(
                    "{name} takes {params}, and the call passes {given}"
                ))
            }
        };
        Ok(self.refuse(Some(live), why))
    }

    /// Why the convention of `wasm.run` does not fit the module.
    fn unfit(&self, name: &str, input: &[u8]) -> Option<Texts> {
        let fits = |of: Result<Kinds, ()>, params: &[i64], results: &[i64]| {
            of.is_ok_and(|of| of.params == params && of.results == results)
        };
        let Some(function) = self.on.exported(name) else {
            return Some(no_export(name));
        };
        let Some(alloc) = self.on.exported("alloc") else {
            return Some(no_export("alloc"));
        };
        if !fits(alloc, &[I32], &[I32]) {
            return Some(mismatch("alloc must take an I32 and return an I32"));
        }
        if !fits(function, &[I32, I32], &[I64]) {
            let why = format!("{name} must take two I32s and return an I64");
            return Some(mismatch(why));
        }
        u32::try_from(input.len()).is_err().then(|| {
            let length = input.len();
            let past = "past the 4 GiB a module addresses";
            mismatch(format!("the input is {length} bytes, {past}"))
        })
    }

    /// Goes on with where the module is.
    fn go_on(&mut self, cx: &mut dyn Context, now: Now) -> Result<Turn<Value>, Halt> {
        let trap = match now {
            Now::Called(called) => return self.ask(called),
            Now::Waits(waits) => {
                waits.wakes(cx.waker());
                self.waits = Some(waits);
                let wait = Wants::Outside(Outside::at(None));
                return Ok(Turn::Wait(Wants::Whole(Box::new(wait))));
            }
            Now::Over(Ok((live, results))) => return self.over(cx, live, &results),
            Now::Over(Err(Failed::Uninstantiated(why))) => {
                let why = format!("the module cannot be instantiated: {why}");
                return Ok(self.refuse(None, mismatch(why)));
            }
            Now::Over(Err(Failed::Trap(trap))) => trap,
            Now::Over(Err(Failed::Stopped)) => {
                let unsaid = || Halt::malformed("an import that failed for no reason");
                self.trap.take().ok_or_else(unsaid)?
            }
        };
        let why = failed("trapped", &trap);
        self.leave(Is::Dead(trap));
        Ok(refused(why))
    }

    /// Asks for the answer of an import's function.
    fn ask(&mut self, called: Called) -> Result<Turn<Value>, Halt> {
        let unknown = || Halt::malformed("a call of no import");
        let import = self.on.module.contents().imports.get(called.import);
        let import = import.ok_or_else(unknown)?;
        let given = self.on.given.get(called.import).ok_or_else(unknown)?;
        let args = crossing(&kinds(&import.signature.params), &called.args);
        let memory = Shared::new(Memory(Mutex::new(Some(called))));
        self.asked = Some(memory.clone());
        let state = locked(&self.on.held).state.clone();
        let args = vec![memory.answer(), state, args.answer()];
        let call = Wants::Call(given.function.clone(), args);
        Ok(Turn::Wait(match given.stopping {
            Some(_) => call,
            None => Wants::Whole(Box::new(call)),
        }))
    }

    /// Takes the call that waits for an import's function, whose memory is
    /// gone with it.
    fn waiting(&mut self) -> Option<Called> {
        let called = locked(&self.asked.take()?.0).take();
        called
    }

    /// What the function of an import answered, as the module takes it, or how
    /// the import failed (`serve`).
    fn served(&self, import: usize, answer: &Value) -> Result<Result<Vec<u64>, Trap>, Halt> {
        let wrong = || Halt::malformed(format!("the function of an import answered {answer:?}"));
        let import = self.on.module.contents().imports.get(import);
        let import = import.ok_or_else(wrong)?;
        let trap = |message: String| {
            let name = format!("{}.{}", import.module, import.name);
            Ok(Err(Trap::ImportFailed { name, message }))
        };
        let result = answer.as_variant().ok_or_else(wrong)?;
        let payload = result.payload().ok_or_else(wrong)?;
        if result.variant_of(nomi_rt::RESULT) != Some("Ok") {
            return trap(payload.as_str().ok_or_else(wrong)?.to_string());
        }
        let Some([values, state]) = payload.as_record().map(|pair| pair.fields()) else {
            return Err(wrong());
        };
        // What the function did stands, even when its results do not fit.
        locked(&self.on.held).state = state.clone();
        let values = Vec::<i64>::read(values).ok_or_else(wrong)?;
        let (has, bits) = pairs(&values);
        let wants = kinds(&import.signature.results);
        if has.len() != wants.len() {
            let (has, wants) = (has.len(), wants.len());
            return trap(format!(
                "it returned {has} values, and the module takes {wants}"
            ));
        }
        let mut both = has.iter().zip(&wants).enumerate();
        if let Some((at, (&has, &wants))) = both.find(|(_, (has, wants))| has != wants) {
            let (at, has, wants) = (at + 1, name(has), name(wants));
            return trap(format!(
                "result {at} is a {has}, and the module takes a {wants}"
            ));
        }
        Ok(Ok(bits))
    }

    /// Goes on when what the module did is over.
    fn over(
        &mut self,
        cx: &mut dyn Context,
        mut live: Live,
        results: &[u64],
    ) -> Result<Turn<Value>, Halt> {
        let first = results.first().copied().unwrap_or(0);
        match self.stage {
            Stage::Starts => {
                self.stage = Stage::Initializes;
                if let Some(Ok(_)) = self.on.exported("_initialize") {
                    let now = away(cx, || live.call("_initialize", &[]))?;
                    return self.go_on(cx, now);
                }
                self.over(cx, live, &[])
            }
            Stage::Initializes => {
                if let Does::Once(..) = self.does {
                    return self.enter(cx, live);
                }
                let made = Tried::<_, ()>(Ok(self.on.clone())).answer();
                Ok(self.done(live, made))
            }
            Stage::Allocates => {
                let (Does::Run(name, input) | Does::Once(name, input)) = &self.does else {
                    return Err(Halt::malformed("a run without input"));
                };
                if write(&mut live.memory(), &Int::from(first), input).is_err() {
                    let length = input.len();
                    let from = "bytes from there are outside the module's memory";
                    let why = format!("alloc returned {first}, and {length} {from}");
                    return Ok(self.refuse(Some(live), mismatch(why)));
                }
                self.stage = Stage::Runs;
                let now = away(cx, || live.call(name, &[first, input.len() as u64]))?;
                self.go_on(cx, now)
            }
            Stage::Runs => {
                let (at, length) = (first >> 32, first & u64::from(u32::MAX));
                match read(&live.memory(), &Int::from(at), &Int::from(length)) {
                    Ok(output) => {
                        let output = Tried::<_, ()>(Ok(output)).answer();
                        Ok(self.done(live, output))
                    }
                    Err(_) => {
                        let (Does::Run(name, _) | Does::Once(name, _)) = &self.does else {
                            return Err(Halt::malformed("a run of no function"));
                        };
                        let why = format!("{name} returned {length} bytes at {at}");
                        let why = mismatch(format!("{why}, outside the module's memory"));
                        Ok(self.refuse(Some(live), why))
                    }
                }
            }
            Stage::Calls | Stage::Waits => {
                let name = match &self.does {
                    Does::Call(name, _) => name,
                    _ => return Err(Halt::malformed("a call of no function")),
                };
                let kinds = self.on.exported(name).and_then(Result::ok);
                let kinds = kinds.map(|kinds| kinds.results).unwrap_or_default();
                let results = Tried::<_, ()>(Ok(crossing(&kinds, results))).answer();
                Ok(self.done(live, results))
            }
        }
    }

    /// Leaves the instance to the other operations, as this.
    fn leave(&mut self, is: Is) {
        self.stage = Stage::Waits;
        locked(&self.on.held).is = is;
    }

    /// Gives the instance back, and answers this.
    fn done(&mut self, live: Live, answer: Value) -> Turn<Value> {
        self.leave(Is::Idle(live));
        Turn::Done(answer)
    }

    /// Answers why nothing was done, and gives the instance back when there
    /// is one.
    fn refuse(&mut self, live: Option<Live>, why: Texts) -> Turn<Value> {
        self.leave(live.map_or(Is::Dropped, Is::Idle));
        refused(why)
    }
}

fn refused(why: Texts) -> Turn<Value> {
    Turn::Done(Tried::<(), _>(Err(why)).answer())
}

impl Operation for Work {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        if let Some(waits) = self.waits.take() {
            return self.go_on(cx, waits.now());
        }
        let (Some(called), Some(answer)) = (self.waiting(), answer) else {
            return self.start(cx);
        };
        let answer = match self.served(called.import, answer)? {
            Ok(values) => Some(values),
            Err(trap) => {
                self.trap = Some(trap);
                None
            }
        };
        let now = away(cx, || called.answer(answer))?;
        self.go_on(cx, now)
    }

    /// The function of an import was canceled or failed.
    fn fail(&mut self, cx: &mut dyn Context, halt: Halt) -> Result<Turn<Value>, Halt> {
        let Some(called) = self.waiting() else {
            return Err(halt);
        };
        let given = self.on.given.get(called.import);
        let stopping = given.and_then(|given| given.stopping.clone());
        if stopping.is_some() && halt == Halt::Canceled && cx.is_canceled() {
            let now = away(cx, || called.answer(stopping))?;
            return self.go_on(cx, now);
        }
        let import = self.on.module.contents().imports.get(called.import);
        let name = import.map(|of| format!("{}.{}", of.module, of.name));
        self.trap = Some(Trap::ImportFailed {
            name: name.unwrap_or_default(),
            message: "its function trapped".to_owned(),
        });
        let starts = matches!(self.stage, Stage::Starts);
        let now = away(cx, || called.answer(None))?;
        let answer = self.go_on(cx, now);
        match starts {
            // Go loses the fault there, and says only that the instance was
            // not made.
            true => answer,
            false => Err(halt),
        }
    }
}

impl Drop for Work {
    /// Nobody goes on with it. An instance it still has is no use to those who
    /// wait for it.
    fn drop(&mut self) {
        drop(self.waiting());
        if !matches!(self.stage, Stage::Waits) {
            let why = "the call did not end".to_owned();
            self.leave(Is::Dead(Trap::Other(why)));
        }
    }
}

#[cfg(test)]
mod tests;
