//! A loaded program: the image, and what every run of it reads and none
//! changes.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use nomi_host::{Locales, PhraseTables};
use nomi_image::{
    DisplayImpl, Func, FuncId, Image, Instr, List, Module, ModuleId, StrId, SymbolId, TestCase,
    ValKind, ValType, ValTypeId,
};
use nomi_rt::{Bytes, Halt, Prelude, Record, RecordKind, Shared, Str, TypeDesc, Value};

use crate::debug::Marks;
use crate::inputs::Kept;
use crate::intrinsics::Intrinsic;
use crate::link::Code;
use crate::phrases;
use crate::profile::Profile;
use crate::render::Parts;
use crate::types::Types;

/// Which function a type's impl of one interface is, by the type's run-time
/// name or by the key of one instance of it.
pub(crate) type Impls = HashMap<Str, SymbolId>;

/// What a symbol names, or `None` when two modules declare it.
type Declared<T> = HashMap<SymbolId, Option<T>>;

/// Reads the locale data of a program.
type ReadLocales = Box<dyn Fn(&Program) -> Result<Arc<Locales>, Halt> + Send + Sync>;

/// How the `Err` a program ends with is reported.
pub(crate) struct Failure {
    /// Renders what it holds.
    pub(crate) render: Option<SymbolId>,
    /// It holds the status to exit with.
    pub(crate) exits: bool,
}

pub struct Program {
    pub(crate) image: Image,
    strings: Vec<Str>,
    types: Types,
    /// The entry module's functions, which a symbol names before any other.
    own: HashMap<SymbolId, FuncId>,
    others: Declared<FuncId>,
    /// The module-level bindings that something initializes, by their place
    /// in `initializers`.
    once: Declared<usize>,
    initializers: Vec<(SymbolId, FuncId)>,
    dispatch: HashMap<SymbolId, Impls>,
    /// Each type's Display.
    pub(crate) displays: Impls,
    /// The hand-written `impl Debug`s, for a row of a failed test's report.
    pub(crate) row_debugs: Impls,
    /// How such a row renders.
    pub(crate) rows: Shared<Parts>,
    /// The hand-written `impl Equatable`s.
    pub(crate) equates: Impls,
    /// The hand-written `impl Hashable`s.
    pub(crate) hashes: Impls,
    /// The program's boot, which runs before `main`.
    boot: Option<SymbolId>,
    boots: Vec<FuncId>,
    /// Each function's code, linked when it first runs.
    code: Vec<OnceLock<Result<Code, Halt>>>,
    pub(crate) prelude: Prelude,
    /// The locale data, read when something first asks for it.
    locales: OnceLock<Result<Arc<Locales>, Halt>>,
    read_locales: ReadLocales,
    /// Its own phrases and nouns, found when something first asks for them.
    phrases: OnceLock<PhraseTables>,
    /// What each embedded file holds, by its SHA-256.
    pub(crate) embedded: HashMap<Str, Bytes>,
    /// The statements, when the program is debugged.
    marks: Option<Marks>,
    /// What its run's time goes to, when it is profiled.
    pub(crate) profile: Option<Profile>,
    /// What answers the `host fn`s of a program that grows, when it is one.
    pub(crate) kept: Option<Kept>,
    /// What answers the program's own `host fn`s for its host, by the names
    /// that calls of them have.
    pub(crate) answers: HashMap<String, Intrinsic>,
    /// Whether a subtype's rule that fails fails its caller too. In a run it
    /// says that the value does not hold it.
    pub(crate) rules_fail: bool,
    /// Whether an update makes a new value where it could change the old one.
    pub(crate) copies: bool,
}

impl Program {
    /// Reads an image and links it ([`Program::of`]).
    pub fn load(bytes: &[u8]) -> Result<Program, Halt> {
        let image = nomi_image::decode(bytes).map_err(|e| Halt::malformed(e.to_string()))?;
        let split = nomi_image::split_image(bytes);
        let (_, region) = split.map_err(|e| Halt::malformed(e.to_string()))?;
        Program::of(image, region)
    }

    pub fn image(&self) -> &Image {
        &self.image
    }

    /// Links `image`, whose files hold what is in `region`. Nothing is said
    /// here about what the engine does not run yet: a run says so where it
    /// meets it.
    pub fn of(image: Image, region: &[u8]) -> Result<Program, Halt> {
        let (is, wanted) = (region.len(), image.region_size());
        if is != 0 && is as u64 != wanted {
            let why = format!("the image's files are {is} bytes, and not {wanted}");
            return Err(Halt::malformed(why));
        }
        let mut program = Program::new(image)?;
        for file in &program.image.files {
            let at = |at: u64| usize::try_from(at).unwrap_or(usize::MAX);
            let held = region.get(at(file.offset)..at(file.offset.saturating_add(file.size)));
            // An image may come without the files, which only a read misses.
            if let Some(held) = held {
                let sum = program.strings[file.sum.0 as usize].clone();
                program.embedded.insert(sum, Bytes::from(held));
            }
        }
        Ok(program)
    }

    pub(crate) fn new(image: Image) -> Result<Program, Halt> {
        let prelude = Prelude::default();
        let known: HashMap<&str, &Str> = prelude.names().map(|name| (&**name, name)).collect();
        let string = |text: Cow<'_, str>| {
            let known = known.get(&*text).map(|&name| name.clone());
            known.unwrap_or_else(|| text.into_owned().into())
        };
        let strings: Vec<Str> = image.texts().map(string).collect();
        let mut program = Program {
            types: Types::new(&image, &strings)?,
            code: image.funcs.iter().map(|_| OnceLock::new()).collect(),
            image,
            strings,
            own: HashMap::new(),
            others: HashMap::new(),
            once: HashMap::new(),
            initializers: Vec::new(),
            dispatch: HashMap::new(),
            displays: HashMap::new(),
            row_debugs: HashMap::new(),
            rows: Shared::new(Parts::rows()),
            equates: HashMap::new(),
            hashes: HashMap::new(),
            boot: None,
            boots: Vec::new(),
            prelude,
            locales: OnceLock::new(),
            read_locales: Box::new(Program::carried_locales),
            kept: None,
            answers: HashMap::new(),
            rules_fail: false,
            copies: false,
            phrases: OnceLock::new(),
            embedded: HashMap::new(),
            marks: None,
            profile: None,
        };
        let modules = std::mem::take(&mut program.image.modules);
        let entry = program.image.entry.map(|ModuleId(i)| i as usize);
        if let Some(module) = entry.and_then(|i| modules.get(i)) {
            for (sym, func) in program.functions(module) {
                program.own.insert(sym, func);
            }
            program.index(module);
        }
        for (i, module) in modules.iter().enumerate() {
            if Some(i) != entry {
                for (sym, func) in program.functions(module) {
                    declare(&mut program.others, sym, func);
                }
                program.index(module);
            }
        }
        let boots = modules
            .iter()
            .flat_map(|m| m.boot.iter().chain(&m.test_boots));
        program.boots = boots.filter_map(|&sym| program.resolve(sym).ok()).collect();
        program.image.modules = modules;
        Ok(program)
    }

    /// The program of `image`, which has the functions of `running` first, as
    /// that numbers them, and then more. The values that a run of `running` has
    /// are values of it: a function that one holds is named by its number, and
    /// everything else by its text.
    pub(crate) fn extending(running: &Shared<Program>, image: Image) -> Result<Program, Halt> {
        let mut program = Program::new(image)?;
        let shape = |program: &Program, func: FuncId| {
            let body = &program.image[func];
            let place = (body.pos.line, body.pos.col);
            let size = (body.params.len(), body.blocks.len(), body.next);
            (program.func_name(func).clone(), place, size)
        };
        let count = running.image.funcs.len();
        let mut all = (0..count as u32).map(FuncId);
        let is_longer = program.image.funcs.len() >= count;
        if !is_longer || all.any(|x| shape(running, x) != shape(&program, x)) {
            let why = "its image does not number the functions of the program as the program's own";
            return Err(Halt::malformed(why));
        }
        program.embedded = running.embedded.clone();
        let running = running.clone();
        program.read_locales_with(move || running.shared_locales().clone());
        Ok(program)
    }

    /// The program with no value changed in place. It answers what the program
    /// does, more slowly; one that does not changes a value that something
    /// still reads.
    pub fn copying(mut self) -> Program {
        self.copies = true;
        self.unlink();
        self
    }

    /// The program with its functions to be linked for a debugger.
    pub(crate) fn debugged(mut self) -> Program {
        self.marks = Some(Marks::of(&self));
        self.unlink();
        self
    }

    /// Has each function be linked again, which how the program is to be run
    /// is part of.
    pub(crate) fn unlink(&mut self) {
        self.code = self.image.funcs.iter().map(|_| OnceLock::new()).collect();
    }

    pub(crate) fn all_marks(&self) -> Option<&Marks> {
        self.marks.as_ref()
    }

    pub(crate) fn locales(&self) -> Result<&Locales, Halt> {
        self.shared_locales().as_deref().map_err(Halt::clone)
    }

    fn shared_locales(&self) -> &Result<Arc<Locales>, Halt> {
        self.locales.get_or_init(|| (self.read_locales)(self))
    }

    /// The directory its imports were found from.
    pub(crate) fn root(&self) -> String {
        String::from_utf8_lossy(&self.image[self.image.root]).into_owned()
    }

    pub(crate) fn phrases(&self) -> &PhraseTables {
        self.phrases.get_or_init(|| phrases::tables(&self.image))
    }

    /// What the embedded file with this SHA-256 holds.
    pub(crate) fn embedded(&self, sum: &str) -> Option<&Bytes> {
        self.embedded.get(sum)
    }

    /// The locale data the image carries, which is empty when it has none.
    fn carried_locales(&self) -> Result<Arc<Locales>, Halt> {
        let locales = Locales::decode(&self.image[self.image.locales]);
        locales.map(Arc::new).map_err(Halt::malformed)
    }

    /// Has an image that carries no locale data read it with `read`, as an
    /// image a record is of does.
    pub(crate) fn read_locales_with(
        &mut self,
        read: impl Fn() -> Result<Arc<Locales>, Halt> + Send + Sync + 'static,
    ) {
        if self.image[self.image.locales].is_empty() {
            self.read_locales = Box::new(move |_| read());
        }
    }

    fn functions(&self, module: &Module) -> Vec<(SymbolId, FuncId)> {
        let named = |&func: &FuncId| Some((self.image[func].sym?, func));
        module.funcs.iter().filter_map(named).collect()
    }

    /// Indexes a module's bindings and impls. A later module's impl of a
    /// type replaces an earlier one's.
    fn index(&mut self, module: &Module) {
        for cell in module.cells.iter() {
            if let Some(initializer) = cell.initializer {
                declare(&mut self.once, cell.sym, self.initializers.len());
                self.initializers.push((cell.sym, initializer));
            }
        }
        for imp in module.impls.iter() {
            let ty = self.symbol(imp.ty).clone();
            let by_type = self.dispatch.entry(imp.method).or_default();
            by_type.insert(ty, imp.func);
        }
        let displays = self.by_type(&module.displays);
        self.displays.extend(displays);
        let row_debugs = self.by_type(&module.row_debugs);
        self.row_debugs.extend(row_debugs);
        let equates = self.by_type(&module.equates);
        self.equates.extend(equates);
        let hashes = self.by_type(&module.hashes);
        self.hashes.extend(hashes);
        self.boot = self.boot.or(module.boot);
    }

    fn by_type(&self, impls: &List<DisplayImpl>) -> Vec<(Str, SymbolId)> {
        let named = |i: &DisplayImpl| (self.symbol(i.ty).clone(), i.func);
        impls.iter().map(named).collect()
    }

    pub(crate) fn str(&self, id: StrId) -> &Str {
        &self.strings[id.0 as usize]
    }

    /// A symbol's printed name.
    pub(crate) fn symbol(&self, id: SymbolId) -> &Str {
        self.str(self.image[id].name)
    }

    /// What tells a symbol's declaration from any other: its linkage name, and
    /// the printed one for a symbol that has none.
    pub(crate) fn declared_as(&self, id: SymbolId) -> (&[u8], &str) {
        (&self.image[self.image[id].link], &**self.symbol(id))
    }

    pub(crate) fn func_name(&self, id: FuncId) -> &Str {
        self.str(self.image[id].name)
    }

    /// The function a symbol names.
    pub(crate) fn resolve(&self, sym: SymbolId) -> Result<FuncId, Halt> {
        let own = self.own.get(&sym).copied().map(Some);
        find(own.or_else(|| self.others.get(&sym).copied()), || {
            self.symbol(sym)
        })
    }

    /// The binding a symbol names, by its place among the initializers.
    pub(crate) fn binding(&self, sym: SymbolId) -> Result<usize, Halt> {
        find(self.once.get(&sym).copied(), || self.symbol(sym))
    }

    /// How many module-level bindings a run keeps the state of.
    pub(crate) fn bindings(&self) -> usize {
        self.initializers.len()
    }

    /// A binding's symbol and the function that computes it.
    pub(crate) fn initializer(&self, binding: usize) -> Option<(SymbolId, FuncId)> {
        self.initializers.get(binding).copied()
    }

    fn entry(&self) -> Option<&Module> {
        self.image.entry.map(|id| &self.image[id])
    }

    /// The entry module's tests.
    pub(crate) fn tests(&self) -> &[TestCase] {
        self.entry().map_or(&[], |m| &m.tests)
    }

    /// The entry module's `main`.
    pub(crate) fn main(&self) -> Result<FuncId, Halt> {
        let funcs = self.entry().into_iter().flat_map(|m| m.funcs.iter());
        let mut mains = funcs.filter(|&&func| **self.func_name(func) == *"main");
        match (mains.next(), mains.next()) {
            (Some(&main), None) => Ok(main),
            (None, _) => Err(Halt::malformed("the program has no main")),
            _ => Err(Halt::malformed("the program has two mains")),
        }
    }

    /// The boot to run before `main`, and how its `Err` is reported.
    pub(crate) fn boot(&self) -> Result<Option<(FuncId, Failure)>, Halt> {
        let Some(boot) = self.boot else {
            return Ok(None);
        };
        let mut declared = self.image.modules.iter().map(|m| &m.boot_decl);
        let declared = declared.find(|d| d.boot == Some(boot));
        let failure = Failure {
            render: declared.and_then(|d| d.render),
            exits: declared.is_some_and(|d| d.exit),
        };
        Ok(Some((self.resolve(boot)?, failure)))
    }

    /// Whether a function is a boot, the program's or a test group's.
    pub(crate) fn is_boot(&self, func: FuncId) -> bool {
        self.boots.contains(&func)
    }

    /// How an `Err` that `main` returns is reported.
    pub(crate) fn main_failure(&self) -> Failure {
        let entry = self.entry();
        Failure {
            render: entry.and_then(|m| m.main_failure),
            exits: entry.is_some_and(|m| m.main_exit),
        }
    }

    #[inline(always)]
    pub(crate) fn code(&self, func: FuncId) -> Result<&Code, Halt> {
        let code = &self.code[func.0 as usize];
        let linked = code.get_or_init(|| Code::link(self, func));
        linked.as_ref().map_err(Halt::clone)
    }

    /// The instruction `index` of a block.
    pub(crate) fn instr(&self, func: FuncId, block: u32, index: u32) -> Option<&Instr> {
        let block = self.image[func].blocks.get(block as usize)?;
        block.instrs.get(index as usize)
    }

    /// The body a dispatched call of the interface function `method` runs
    /// for a receiver, or `None` when the program holds no impl for it.
    pub(crate) fn dispatch(
        &self,
        method: SymbolId,
        receiver: &Value,
    ) -> Result<Option<FuncId>, Halt> {
        let Some(impls) = self.dispatch.get(&method) else {
            return Ok(None);
        };
        let sym = match receiver.as_record() {
            Some(record) => impl_of(impls, record),
            None => impls.get(run_time_name(receiver)).copied(),
        };
        sym.map(|sym| self.resolve(sym)).transpose()
    }

    pub(crate) fn desc(&self, ty: ValTypeId) -> Option<&Shared<TypeDesc>> {
        self.types.desc(ty)
    }

    /// Which instance of its generic type `ty` is, or "".
    pub(crate) fn instance(&self, ty: ValTypeId) -> &Str {
        self.types.instance(ty)
    }

    /// The type that a value, or a box of one, is known by as `name`.
    pub(crate) fn type_named(&self, name: &str) -> Option<ValTypeId> {
        self.types.named(&self.image, &self.strings, name)
    }

    /// What a temporary holds, as far as the compiler knows.
    pub(crate) fn temp_type(&self, func: &Func, temp: nomi_image::Temp) -> Option<ValTypeId> {
        func.types.get(temp.0 as usize).copied().flatten()
    }

    /// Whether a position of type `ty` holds a value of any type that fits
    /// it.
    pub(crate) fn is_erased(&self, ty: ValTypeId) -> bool {
        matches!(self.image[ty].kind, ValKind::Iface | ValKind::Any)
    }

    /// The name of a value type's declaration.
    pub(crate) fn type_name(&self, ty: &ValType) -> Option<&Str> {
        ty.sym.map(|sym| self.symbol(sym))
    }
}

fn declare<T>(map: &mut Declared<T>, sym: SymbolId, what: T) {
    map.entry(sym)
        .and_modify(|d| *d = None)
        .or_insert(Some(what));
}

fn find<'a, T>(found: Option<Option<T>>, name: impl Fn() -> &'a Str) -> Result<T, Halt> {
    match found {
        Some(Some(found)) => Ok(found),
        Some(None) => Err(Halt::malformed(format!(
            "two modules declare {}",
            &**name()
        ))),
        None => Err(Halt::malformed(format!("no module holds {}", &**name()))),
    }
}

/// The impl for a record's type: its instance's own, else the declaration's.
pub(crate) fn impl_of(impls: &Impls, record: Record) -> Option<SymbolId> {
    let desc = record.desc();
    let instance = match &*desc.inst {
        "" => None,
        inst => impls.get(inst),
    };
    instance.or_else(|| impls.get(&*desc.name)).copied()
}

/// The declared type a value names for itself, or "" when only its enum or its
/// static type does.
pub(crate) fn run_time_name(value: &Value) -> &str {
    match value {
        Value::Int(_) => "Int",
        Value::Float(_) => "Float",
        Value::Bool(_) => "Bool",
        Value::String(_) => "String",
        Value::Handle(handle) => handle.type_name(),
        value => match value.as_record().map(Record::desc) {
            Some(desc) if matches!(desc.kind, RecordKind::Struct | RecordKind::Distinct) => {
                &desc.name
            }
            _ => "",
        },
    }
}
