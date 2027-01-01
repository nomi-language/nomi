//! What a module's bytes hold, as far as `std::wasm` and its messages need it.
//!
//! The reader goes over the whole of a module, since a program is told why
//! bytes are no module in the words of the runtime wazero (v1.12.0). What it
//! takes, wasmtime checks again. Where only wasmtime finds a
//! mistake, above all in a function's body, the words are wasmtime's.

use std::collections::BTreeMap;
use std::fmt::Write;

/// A value type as the binary format writes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Type(pub(crate) u8);

/// A type that `std::wasm` has a value for, by the number it crosses with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    I32,
    I64,
    F32,
    F64,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::I32, Kind::I64, Kind::F32, Kind::F64];

    /// As `ValueType` of std::wasm is written.
    pub fn name(self) -> &'static str {
        match self {
            Kind::I32 => "I32",
            Kind::I64 => "I64",
            Kind::F32 => "F32",
            Kind::F64 => "F64",
        }
    }
}

impl Type {
    const FUNCREF: Type = Type(0x70);
    const EXTERNREF: Type = Type(0x6f);

    pub fn kind(self) -> Option<Kind> {
        match self.0 {
            0x7f => Some(Kind::I32),
            0x7e => Some(Kind::I64),
            0x7d => Some(Kind::F32),
            0x7c => Some(Kind::F64),
            _ => None,
        }
    }

    /// As a message names it.
    pub fn name(self) -> &'static str {
        match self.0 {
            0x7f => "i32",
            0x7e => "i64",
            0x7d => "f32",
            0x7c => "f64",
            0x7b => "v128",
            0x70 => "funcref",
            0x6f => "externref",
            _ => "reference",
        }
    }

    /// Its name in a trace, which has fewer.
    #[cfg(all(feature = "wasmtime", not(target_family = "wasm")))]
    fn traced(self) -> &'static str {
        match self {
            Type::EXTERNREF => "externref",
            other if other.kind().is_some() => other.name(),
            _ => "unknown",
        }
    }
}

/// A function's parameters and results.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Signature {
    pub params: Vec<Type>,
    pub results: Vec<Type>,
}

impl Signature {
    /// As a message about a start function has it.
    fn joined(&self) -> String {
        let names = |types: &[Type]| match types {
            [] => "v".to_owned(),
            types => types.iter().map(|t| t.name()).collect(),
        };
        format!("{}_{}", names(&self.params), names(&self.results))
    }

    /// As it follows a function's name in a trace. A page's engine
    /// gives none.
    #[cfg(all(feature = "wasmtime", not(target_family = "wasm")))]
    pub(crate) fn traced(&self) -> String {
        let names = |types: &[Type]| {
            let names: Vec<_> = types.iter().map(|t| t.traced()).collect();
            names.join(",")
        };
        let results = match &self.results[..] {
            [] => String::new(),
            [one] => format!(" {}", one.traced()),
            many => format!(" ({})", names(many)),
        };
        format!("({}){results}", names(&self.params))
    }
}

/// A function that a module imports.
pub struct Import {
    pub module: String,
    pub name: String,
    pub signature: Signature,
}

/// What a module holds. A page's engine names what failed by itself, and so
/// reads less of it.
#[derive(Default)]
#[cfg_attr(
    any(target_family = "wasm", not(feature = "wasmtime")),
    expect(dead_code)
)]
pub struct Contents {
    /// The functions it imports, in order.
    pub imports: Vec<Import>,
    /// The module and the name of its first import of anything else, which
    /// nothing can give it.
    pub other: Option<(String, String)>,
    /// Each function it exports, by name.
    pub exports: BTreeMap<String, Signature>,
    /// The pages its memory starts with, when it has one.
    pub(crate) memory: Option<u32>,
    /// What its memory is exported as, or would be.
    pub(crate) memory_name: String,
    /// Whether it has a memory that it does not export.
    hidden: bool,
    /// The type of each function, the imported ones first.
    pub(crate) functions: Vec<Signature>,
    /// The functions that its name section names.
    pub(crate) names: BTreeMap<u32, String>,
    /// Its start function, as it is named when that fails.
    pub(crate) start: Option<String>,
    /// The first segment of its data that lies outside the memory it starts
    /// with.
    pub(crate) outside: Option<usize>,
    /// Where each section begins, where its contents do, and where it ends.
    sections: Vec<(u8, usize, usize, usize)>,
}

/// The bytes of a page of memory.
pub const PAGE: usize = 65536;

/// The most pages a memory has.
pub(crate) const MOST_PAGES: u32 = 65536;

/// The most functions and the largest table that are taken.
const MOST_ENTRIES: u32 = 1 << 27;

type Read<T> = Result<T, String>;

const FUNCTION: u8 = 0;
const TABLE: u8 = 1;
const MEMORY: u8 = 2;
const GLOBAL: u8 = 3;
const TAG: u8 = 4;

const NAMES: &str = "name";

/// What a module's sections say before it is known whether they fit together.
#[derive(Default)]
struct Decoded {
    types: Vec<Signature>,
    /// Whether some of them stand in a group, which are read and which
    /// `std::wasm` does not run.
    grouped: bool,
    /// The module, the name, the kind and, for a function, its type's index.
    imports: Vec<(String, String, u8, u32)>,
    functions: Vec<u32>,
    bodies: usize,
    exports: Vec<(String, u8, u32)>,
    globals: usize,
    tables: usize,
    memory: Option<u32>,
    imported_memory: bool,
    start: Option<u32>,
    /// Each segment of data, by where it goes from the start and how long it
    /// is, or `None` for one that only an instruction copies.
    data: Vec<Option<(u64, usize)>>,
    data_count: Option<u32>,
    names: Option<BTreeMap<u32, String>>,
}

/// Reads a module, or says why it is none.
pub(crate) fn read(data: &[u8]) -> Read<Contents> {
    if data.get(..4) != Some(b"\0asm") {
        return Err("invalid magic number".to_owned());
    }
    if data.get(4..8) != Some(&[1, 0, 0, 0]) {
        return Err("invalid version header".to_owned());
    }
    let mut found = Decoded::default();
    let mut sections = Vec::new();
    let mut last = 0;
    let mut r = Reader { data, at: 8 };
    while r.at < data.len() {
        let begins = r.at;
        let id = r.byte()?;
        let named = section_name(id);
        let size = r.u32();
        let size = size.map_err(|e| format!("get size of section {named}: {e}"))?;
        if !in_order(id, last) {
            return Err("invalid section order".to_owned());
        }
        if id != 0 {
            last = id;
        }
        let from = r.at;
        let read = r.section(id, size, &mut found);
        // The name of the section is not put before these.
        let read = read.map_err(|error| match error {
            Refused::Whole(error) => error,
            Refused::Of(error) => format!("section {named}: {error}"),
        });
        read?;
        let took = r.at - from;
        if took != size as usize {
            let what = format!("invalid section length: expected to be {size} but got {took}");
            return Err(format!("section {named}: {what}"));
        }
        sections.push((id, begins, from, r.at));
    }
    let (functions, bodies) = (found.functions.len(), found.bodies);
    if functions != bodies {
        let what = "function and code section have inconsistent lengths";
        return Err(format!("{what}: {functions} != {bodies}"));
    }
    found.contents(sections)
}

fn section_name(id: u8) -> &'static str {
    const NAMES: [&str; 14] = [
        "custom",
        "type",
        "import",
        "function",
        "table",
        "memory",
        "global",
        "export",
        "start",
        "element",
        "code",
        "data",
        "data_count",
        "tag",
    ];
    NAMES.get(usize::from(id)).copied().unwrap_or("unknown")
}

const DATA_COUNT: u8 = 12;
const TAGS: u8 = 13;

/// Whether a section may stand after the last one that is not custom.
fn in_order(id: u8, last: u8) -> bool {
    match (id, last) {
        (0, _) => true,
        (TAGS, _) => last <= 5,
        (_, TAGS) => id >= 6,
        (DATA_COUNT, _) => last <= 9,
        (13.., _) => false,
        (_, DATA_COUNT) => id >= 10,
        _ => id > last,
    }
}

impl Decoded {
    /// The type of the function at `index`, the imported ones first.
    fn signature(&self, index: u32) -> Option<&Signature> {
        let imported = self.imports.iter().filter(|import| import.2 == FUNCTION);
        let types = imported.map(|import| import.3);
        let mut types = types.chain(self.functions.iter().copied());
        self.types.get(types.nth(index as usize)? as usize)
    }

    fn imported(&self, kind: u8) -> usize {
        self.imports
            .iter()
            .filter(|import| import.2 == kind)
            .count()
    }

    /// Checks what is outside the bodies of functions and the expressions of
    /// constants, in the order that decides which mistake is named.
    fn check(&self) -> Read<()> {
        if let Some(start) = self.start {
            let what = format!("invalid start function: func[{start}]");
            let signature = self.signature(start);
            let signature = signature.ok_or_else(|| format!("{what} has an invalid type"))?;
            if *signature != Signature::default() {
                let signature = signature.joined();
                let must = "must have an empty (nullary) signature";
                return Err(format!("{what} {must}: {signature}"));
            }
        }
        // The text names a table, and it is the memory that there are two of.
        if self.memory.is_some() && self.imported_memory {
            return Err("at most one table allowed in module".to_owned());
        }
        for (index, (module, name, kind, of)) in self.imports.iter().enumerate() {
            if module.is_empty() {
                return Err(format!("import[{index}] has an empty module name"));
            }
            if *kind == FUNCTION && *of as usize >= self.types.len() {
                let what = format!("invalid import[{module:?}.{name:?}] function");
                return Err(format!("{what}: type index out of range"));
            }
        }
        let has_memory = self.memory.is_some() || self.imported_memory;
        if self.data.iter().any(Option::is_some) && !has_memory {
            return Err("unknown memory".to_owned());
        }
        let functions = self.imported(FUNCTION) + self.functions.len();
        for (name, kind, index) in &self.exports {
            let index = *index as usize;
            match *kind {
                FUNCTION if index >= functions => {
                    return Err(format!("unknown function for export[{name:?}]"));
                }
                GLOBAL if index >= self.imported(GLOBAL) + self.globals => {
                    return Err(format!("unknown global for export[{name:?}]"));
                }
                MEMORY if index > 0 || !has_memory => {
                    return Err(format!("memory for export[{name:?}] out of range"));
                }
                TABLE if index >= self.imported(TABLE) + self.tables => {
                    return Err(format!("table for export[{name:?}] out of range"));
                }
                TAG => return Err(format!("tag for export[{name:?}] out of range")),
                _ => {}
            }
        }
        for (index, of) in self.functions.iter().enumerate() {
            if *of as usize >= self.types.len() {
                let what = self.described(index, index + self.imported(FUNCTION));
                return Err(format!(
                    "invalid {what}: type section index {of} out of range"
                ));
            }
        }
        match self.data_count {
            Some(count) if count as usize != self.data.len() => Err(format!(
                "data count section ({count}) doesn't match the length of data section ({})",
                self.data.len()
            )),
            _ => Ok(()),
        }
    }

    /// A function in a message: its place, and what the one at `exported` is
    /// exported as.
    fn described(&self, index: usize, exported: usize) -> String {
        let exports = self.exports.iter();
        let exports =
            exports.filter(|(_, kind, index)| *kind == FUNCTION && *index as usize == exported);
        let mut names: Vec<_> = exports.map(|(name, ..)| format!("{name:?}")).collect();
        names.sort_unstable();
        match &names[..] {
            [] => format!("function[{index}]"),
            names => format!("function[{index}] export[{}]", names.join(",")),
        }
    }

    fn contents(self, sections: Vec<(u8, usize, usize, usize)>) -> Read<Contents> {
        self.check()?;
        if self.grouped {
            let what = "std::wasm cannot run this module: the module declares a type of the form";
            return Err(format!("{what} 0x4e, which std::wasm does not run"));
        }
        let functions = self.imported(FUNCTION) + self.functions.len();
        let functions = (0..functions).filter_map(|i| self.signature(i as u32).cloned());
        let functions: Vec<_> = functions.collect();
        // What it is exported as is looked up as if its index counted no
        // import.
        let start = self.start.map(|start| start as usize);
        let start = start.map(|start| self.described(start, start + self.imported(FUNCTION)));
        let size = u64::from(self.memory.unwrap_or(0)) * PAGE as u64;
        let outside = |segment: &Option<(u64, usize)>| matches!(segment, Some((at, length)) if at + *length as u64 > size);
        let exported = self.exports.iter().find(|export| export.1 == MEMORY);
        let exported = exported.map(|export| export.0.clone());
        let mut free = "memory".to_owned();
        while self.exports.iter().any(|export| export.0 == free) {
            free.push('_');
        }
        let mut contents = Contents {
            memory: self.memory,
            hidden: self.memory.is_some() && exported.is_none(),
            memory_name: exported.unwrap_or(free),
            start,
            outside: self.data.iter().position(outside),
            names: self.names.unwrap_or_default(),
            sections,
            ..Contents::default()
        };
        for (module, name, kind, of) in self.imports {
            match kind {
                FUNCTION => contents
                    .imports
                    .extend(self.types.get(of as usize).map(|of| {
                        let signature = of.clone();
                        Import {
                            module,
                            name,
                            signature,
                        }
                    })),
                _ => {
                    contents.other.get_or_insert((module, name));
                }
            }
        }
        for (name, kind, index) in self.exports {
            if kind == FUNCTION {
                let signature = functions.get(index as usize).cloned();
                contents.exports.extend(signature.map(|of| (name, of)));
            }
        }
        contents.functions = functions;
        Ok(contents)
    }
}

impl Contents {
    /// The module with its memory exported, when it has one that it does not
    /// export: wasmtime hands out only what a module exports.
    pub(crate) fn with_memory_exported(&self, data: &[u8]) -> Option<Vec<u8>> {
        const EXPORTS: u8 = 7;
        if !self.hidden {
            return None;
        }
        let name = &self.memory_name;
        let of = |id| self.sections.iter().find(move |section| section.0 == id);
        // The exports there are, without their count.
        let (count, exports) = match of(EXPORTS) {
            Some(&(_, _, from, to)) => {
                let mut r = Reader { data, at: from };
                (r.u32().ok()?, data.get(r.at..to)?)
            }
            None => (0, &[][..]),
        };
        let mut body = unsigned(count.checked_add(1)?);
        body.extend_from_slice(exports);
        body.extend(unsigned(u32::try_from(name.len()).ok()?));
        body.extend_from_slice(name.as_bytes());
        body.extend([MEMORY, 0]);
        // It goes where the old one was, or before the first section that
        // stands after one.
        let (from, to) = match of(EXPORTS) {
            Some(&(_, from, _, to)) => (from, to),
            None => {
                let after =
                    |section: &&(u8, usize, usize, usize)| section.0 > EXPORTS && section.0 != TAGS;
                let at = self.sections.iter().find(after);
                let at = at.map_or(data.len(), |section| section.1);
                (at, at)
            }
        };
        let mut whole = data.get(..from)?.to_vec();
        whole.push(EXPORTS);
        whole.extend(unsigned(u32::try_from(body.len()).ok()?));
        whole.extend(body);
        whole.extend_from_slice(data.get(to..)?);
        Some(whole)
    }
}

/// The module with a memory that has at most so many pages, or `None` when it
/// has that already. The engine of a page takes no other limit.
#[cfg_attr(
    all(feature = "wasmtime", not(target_family = "wasm")),
    allow(dead_code)
)]
pub(crate) fn limited(contents: &Contents, data: &[u8], pages: u32) -> Option<Vec<u8>> {
    const MEMORIES: u8 = 5;
    const HAS_MOST: u8 = 1;
    let &(_, begins, at, to) = contents.sections.iter().find(|x| x.0 == MEMORIES)?;
    let mut r = Reader { data, at };
    let (_, flags, least) = (r.u32().ok()?, r.byte().ok()?, r.u32().ok()?);
    let most = match flags & HAS_MOST {
        0 => MOST_PAGES,
        _ => r.u32().ok()?,
    };
    if most <= pages {
        return None;
    }
    let mut body = vec![1, flags | HAS_MOST];
    body.extend(unsigned(least));
    body.extend(unsigned(pages.max(least)));
    let mut whole = data.get(..begins)?.to_vec();
    whole.push(MEMORIES);
    whole.extend(unsigned(u32::try_from(body.len()).ok()?));
    whole.extend(body);
    whole.extend_from_slice(data.get(to..)?);
    Some(whole)
}

/// A number as the binary format writes it.
fn unsigned(mut n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out
}

/// Why a section is refused.
enum Refused {
    /// The error is the whole message.
    Whole(String),
    /// It stands after the section's name.
    Of(String),
}

impl From<String> for Refused {
    fn from(error: String) -> Refused {
        Refused::Of(error)
    }
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

/// What is wrong when the data has nothing more, and when it ends too soon.
const END: &str = "EOF";
const SHORT: &str = "unexpected EOF";

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Read<u8> {
        let byte = self.data.get(self.at).ok_or(END)?;
        self.at += 1;
        Ok(*byte)
    }

    /// So many bytes. A read that ends early leaves none.
    fn take(&mut self, count: usize) -> Read<&'a [u8]> {
        let left = self.data.get(self.at..).unwrap_or_default();
        match left.get(..count) {
            Some(bytes) => {
                self.at += count;
                Ok(bytes)
            }
            None => {
                self.at = self.data.len();
                Err(if left.is_empty() { END } else { SHORT }.to_owned())
            }
        }
    }

    fn u32(&mut self) -> Read<u32> {
        let mut n = 0;
        for shift in [0, 7, 14, 21, 28] {
            let b = self.byte()?;
            n |= u32::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                if shift == 28 && b & 0xf0 != 0 {
                    break;
                }
                return Ok(n);
            }
        }
        Err("overflows a 32-bit integer".to_owned())
    }

    /// A signed number of so many bits, up to 64.
    fn signed(&mut self, bits: u32) -> Read<i64> {
        let most = bits.div_ceil(7);
        let mut n: i128 = 0;
        let mut read = 0;
        loop {
            let b = self.byte().map_err(|e| format!("readByte failed: {e}"))?;
            if read < most {
                n |= i128::from(b & 0x7f) << (7 * read);
            }
            read += 1;
            if b & 0x80 == 0 {
                if b & 0x40 != 0 && read <= most {
                    n -= 1 << (7 * read);
                }
                break;
            }
            // One of 33 bits stops there.
            if bits == 33 && read == most {
                break;
            }
        }
        let range = -(1i128 << (bits - 1))..1i128 << (bits - 1);
        match i64::try_from(n) {
            Ok(n) if read <= most && range.contains(&i128::from(n)) => Ok(n),
            _ => Err(format!("overflows a {bits}-bit integer")),
        }
    }

    fn size(&mut self) -> Read<u32> {
        self.u32().map_err(|e| format!("get size of vector: {e}"))
    }

    fn text(&mut self, what: &str) -> Read<String> {
        let size = self.u32();
        let size = size.map_err(|e| format!("failed to read {what} size: {e}"))?;
        if size == 0 {
            return Ok(String::new());
        }
        let bytes = self.take(size as usize);
        let bytes = bytes.map_err(|e| format!("failed to read {what}: {e}"))?;
        let text = std::str::from_utf8(bytes);
        let text = text.map_err(|_| format!("{what} is not valid UTF-8"))?;
        Ok(text.to_owned())
    }

    /// The type of a reference, after its first byte. A nullable one of
    /// anything is written shorter.
    fn heap_type(&mut self, prefix: u8) -> Read<Type> {
        let heap = self.signed(33);
        let heap = heap.map_err(|e| format!("read ref heap type: {e}"))?;
        Ok(match heap {
            -16 if prefix == 0x63 => Type::FUNCREF,
            -17 if prefix == 0x63 => Type::EXTERNREF,
            -16 | -17 | -23 | 0.. => Type(prefix),
            _ => return Err(format!("unknown abstract heap type: {heap}")),
        })
    }

    fn value_type(&mut self) -> Read<Type> {
        match self.byte()? {
            prefix @ (0x63 | 0x64) => self.heap_type(prefix),
            b @ (0x7b..=0x7f | 0x70 | 0x6f | 0x69) => Ok(Type(b)),
            b => Err(format!("invalid value type: {b}")),
        }
    }

    fn value_types(&mut self, count: u32) -> Read<Vec<Type>> {
        (0..count).map(|_| self.value_type()).collect()
    }

    fn section(&mut self, id: u8, size: u32, found: &mut Decoded) -> Result<(), Refused> {
        match id {
            0 => self.custom(size, found)?,
            1 => self.types(found)?,
            2 => self.imports(found).map_err(Refused::Whole)?,
            3 => {
                for _ in 0..self.size()? {
                    let of = self.u32().map_err(|e| format!("get type index: {e}"))?;
                    found.functions.push(of);
                }
            }
            4 => {
                let count = self.u32().map_err(|_| "error reading size".to_owned())?;
                for _ in 0..count {
                    self.table()?;
                    found.tables += 1;
                }
            }
            5 => {
                let count = self.u32().map_err(|_| "error reading size".to_owned())?;
                if count > 1 {
                    let what = "at most one memory allowed in module";
                    return Err(Refused::Of(format!("{what}, but read {count}")));
                }
                if count == 1 {
                    found.memory = Some(self.memory()?);
                }
            }
            6 => self.globals(found).map_err(Refused::Whole)?,
            7 => self.exports(found)?,
            8 => {
                let start = self.u32();
                let start = start.map_err(|e| format!("get function index: {e}"))?;
                found.start = Some(start);
            }
            9 => {
                for _ in 0..self.size()? {
                    self.element().map_err(|e| format!("read element: {e}"))?;
                }
            }
            10 => {
                for index in 0..self.size()? {
                    let body = self.body();
                    body.map_err(|e| format!("read {index}-th code segment: {e}"))?;
                    found.bodies += 1;
                }
            }
            11 => {
                for _ in 0..self.size()? {
                    let data = self.data();
                    let data = data.map_err(|e| format!("read data segment: {e}"))?;
                    found.data.push(data);
                }
            }
            DATA_COUNT => {
                let count = match self.u32() {
                    Err(end) if end == END => 0,
                    count => count?,
                };
                found.data_count = Some(count);
            }
            _ => {
                let why = disabled("exception-handling");
                let what = format!("tag section not supported as {why}");
                return Err(Refused::Whole(what));
            }
        }
        Ok(())
    }

    fn custom(&mut self, size: u32, found: &mut Decoded) -> Result<(), Refused> {
        let from = self.at;
        let name = self.text("custom section name")?;
        let Some(left) = (size as usize).checked_sub(self.at - from) else {
            return Err(Refused::Of(format!("malformed custom section {name}")));
        };
        if name == NAMES {
            if found.names.is_some() {
                return Err(Refused::Of(format!("redundant custom section {name}")));
            }
            found.names = Some(self.names(left)?);
            return Ok(());
        }
        if self.at == self.data.len() {
            // It reads nothing there, which is an end even when nothing was
            // asked for.
            let what = format!("failed to read custom section name[{name}]: {END}");
            return Err(Refused::Whole(what));
        }
        self.at = self.data.len().min(self.at.saturating_add(left));
        Ok(())
    }

    /// The names of the functions, from a name section with so many bytes
    /// left.
    fn names(&mut self, left: usize) -> Read<BTreeMap<u32, String>> {
        let mut functions = BTreeMap::new();
        let mut left = left as i64;
        while left > 0 {
            let from = self.at;
            let Ok(id) = self.byte() else {
                break;
            };
            let size = self.u32();
            let size =
                size.map_err(|e| format!("failed to read the size of subsection[{id}]: {e}"))?;
            left -= (self.at - from) as i64;
            let count = |r: &mut Reader| {
                let count = r.u32();
                count.map_err(|e| {
                    format!("failed to read the function count of subsection[{id}]: {e}")
                })
            };
            let index = |r: &mut Reader| {
                let index = r.u32();
                index.map_err(|e| {
                    format!("failed to read a function index in subsection[{id}]: {e}")
                })
            };
            match id {
                0 => {
                    self.text("module name")?;
                }
                1 => {
                    for _ in 0..count(self)? {
                        let index = index(self)?;
                        let name = self.text(&format!("function[{index}] name"))?;
                        functions.insert(index, name);
                    }
                }
                2 => {
                    for _ in 0..count(self)? {
                        let index = index(self)?;
                        self.locals(index)?;
                    }
                }
                _ => {
                    let skipped = self.take(size as usize);
                    // These are skipped and not read, so an end is an end.
                    skipped.map_err(|_| format!("failed to skip subsection[{id}]: {END}"))?;
                }
            }
            left -= i64::from(size);
        }
        Ok(functions)
    }

    /// The names of the locals of a function.
    fn locals(&mut self, function: u32) -> Read<()> {
        let failed = |what: &str, e| format!("failed to read {what} function[{function}]: {e}");
        let count = self.u32().map_err(|e| failed("the local count for", e))?;
        for _ in 0..count {
            let local = self.u32().map_err(|e| failed("a local index of", e))?;
            self.text(&format!("function[{function}] local[{local}] name"))?;
        }
        Ok(())
    }

    fn types(&mut self, found: &mut Decoded) -> Read<()> {
        for index in 0..self.size()? {
            let form = self
                .byte()
                .map_err(|e| format!("read {index}-th type: {e}"))?;
            if form != 0x4e {
                self.at -= 1;
                let signature = self.signature();
                found
                    .types
                    .push(signature.map_err(|e| format!("read {index}-th type: {e}"))?);
                continue;
            }
            found.grouped = true;
            let count = self.u32();
            let count = count.map_err(|e| format!("read rec group count: {e}"))?;
            for index in 0..count {
                let signature = self.signature();
                let signature =
                    signature.map_err(|e| format!("read {index}-th type in rec group: {e}"))?;
                found.types.push(signature);
            }
        }
        Ok(())
    }

    fn signature(&mut self) -> Read<Signature> {
        let form = self.byte().map_err(|e| format!("read leading byte: {e}"))?;
        if form != 0x60 {
            return Err(format!("invalid byte: {form:#x} != 0x60"));
        }
        let mut part = |count: &str, types: &str| {
            let count = self
                .u32()
                .map_err(|e| format!("could not read {count} count: {e}"))?;
            let read = self.value_types(count);
            read.map_err(|e| format!("could not read {types} types: {e}"))
        };
        Ok(Signature {
            params: part("parameter", "parameter")?,
            results: part("result", "result")?,
        })
    }

    fn imports(&mut self, found: &mut Decoded) -> Read<()> {
        for index in 0..self.size()? {
            let failed = |what: &str, e| format!("import[{index}] error decoding {what}: {e}");
            let module = self
                .text("import module")
                .map_err(|e| failed("module", e))?;
            let name = self.text("import name").map_err(|e| failed("name", e))?;
            let kind = self.byte().map_err(|e| failed("type", e))?;
            let of = match kind {
                FUNCTION => self.u32(),
                TABLE => self.table().map(|()| 0),
                MEMORY => self.memory().map(|_| 0),
                GLOBAL => self.global_type().map(|()| 0),
                TAG => {
                    let why = disabled("exception-handling");
                    Err(format!(
                        "tag imports require exception handling feature: {why}"
                    ))
                }
                _ => Err(format!(
                    "invalid byte: invalid byte for importdesc: {kind:#x}"
                )),
            };
            let of = of.map_err(|e| {
                let kind = match kind {
                    FUNCTION => "func".to_owned(),
                    TABLE => "table".to_owned(),
                    MEMORY => "memory".to_owned(),
                    GLOBAL => "global".to_owned(),
                    TAG => "tag".to_owned(),
                    _ => format!("{kind:#x}"),
                };
                format!("import[{index}] {kind}[{module}.{name}]: {e}")
            })?;
            found.imported_memory |= kind == MEMORY;
            found.imports.push((module, name, kind, of));
        }
        Ok(())
    }

    /// The least and the most of a table or a memory, and whether it is
    /// shared.
    fn limits(&mut self) -> Read<(u32, Option<u32>, bool)> {
        let flag = self.byte().map_err(|e| format!("read leading byte: {e}"))?;
        if flag > 3 {
            return Err(format!(
                "invalid byte for limits: {flag:#x} not in (0x00, 0x01, 0x02, 0x03)"
            ));
        }
        let least = self.u32().map_err(|e| format!("read min of limit: {e}"))?;
        let most = match flag & 1 {
            0 => None,
            _ => Some(self.u32().map_err(|e| format!("read max of limit: {e}"))?),
        };
        Ok((least, most, flag & 2 != 0))
    }

    fn table(&mut self) -> Read<()> {
        let mut of = self.byte().map_err(|e| format!("read leading byte: {e}"))?;
        let starts = of == 0x40;
        if starts {
            let reserved = self.byte();
            let reserved = reserved.map_err(|e| format!("read reserved byte after 0x40: {e}"))?;
            if reserved != 0 {
                return Err(format!(
                    "expected 0x00 after 0x40 table prefix, got 0x{reserved:02x}"
                ));
            }
            of = self
                .byte()
                .map_err(|e| format!("read table ref type: {e}"))?;
        }
        if let 0x63 | 0x64 = of {
            self.heap_type(of)?;
        }
        let (least, most, shared) = self.limits().map_err(|e| format!("read limits: {e}"))?;
        if least > MOST_ENTRIES {
            return Err(format!("table min must be at most {MOST_ENTRIES}"));
        }
        if most.is_some_and(|most| most < least) {
            return Err("table size minimum must not be greater than maximum".to_owned());
        }
        if shared {
            return Err("tables cannot be marked as shared".to_owned());
        }
        match starts {
            true => {
                let read = self.constant();
                read.map_err(|e| format!("read table init expr: {e}"))
                    .map(drop)
            }
            false => Ok(()),
        }
    }

    /// A memory's type. Answers the pages it starts with.
    fn memory(&mut self) -> Read<u32> {
        let (least, most, shared) = self.limits()?;
        if shared {
            return Err("shared memory requested but threads feature not enabled".to_owned());
        }
        let most = most.unwrap_or(MOST_PAGES);
        let over = |what: &str, pages: u32| {
            let (size, limit) = (bytes_of(pages), bytes_of(MOST_PAGES));
            format!("{what} {pages} pages ({size}) over limit of {MOST_PAGES} pages ({limit})")
        };
        match () {
            () if most > MOST_PAGES => Err(over("max", most)),
            () if least > MOST_PAGES => Err(over("min", least)),
            () if least > most => {
                let (a, b) = (bytes_of(least), bytes_of(most));
                Err(format!("min {least} pages ({a}) > max {most} pages ({b})"))
            }
            () => Ok(least),
        }
    }

    fn global_type(&mut self) -> Read<()> {
        let of = self.value_type();
        of.map_err(|e| format!("read value type: {e}"))?;
        let mutable = self.byte();
        match mutable.map_err(|e| format!("read mutablity: {e}"))? {
            0 | 1 => Ok(()),
            b => Err(format!(
                "invalid byte for mutability: {b:#x} != 0x00 or 0x01"
            )),
        }
    }

    fn globals(&mut self, found: &mut Decoded) -> Read<()> {
        for index in 0..self.size()? {
            let read = self.global_type().and_then(|()| self.constant());
            read.map_err(|e| format!("global[{index}]: {e}"))?;
            found.globals += 1;
        }
        Ok(())
    }

    fn exports(&mut self, found: &mut Decoded) -> Read<()> {
        let mut names = std::collections::BTreeSet::new();
        for index in 0..self.size()? {
            let export = self.export().map_err(|e| format!("read export: {e}"))?;
            if !names.insert(export.0.clone()) {
                return Err(format!("export[{index}] duplicates name {:?}", export.0));
            }
            found.exports.push(export);
        }
        Ok(())
    }

    fn export(&mut self) -> Read<(String, u8, u32)> {
        let name = self.text("export name")?;
        let kind = self.byte();
        let kind = kind.map_err(|e| format!("error decoding export kind: {e}"))?;
        if kind > TAG {
            return Err(format!(
                "invalid byte: invalid byte for exportdesc: {kind:#x}"
            ));
        }
        let index = self.u32();
        let index = index.map_err(|e| format!("error decoding export index: {e}"))?;
        Ok((name, kind, index))
    }

    /// The expression of a constant. Answers the last `i32.const` in it, which
    /// is all there is of an offset that needs no import.
    fn constant(&mut self) -> Read<u32> {
        let mut last = 0;
        loop {
            let code = self.byte();
            let code = code.map_err(|e| format!("read const expression opcode: {e}"))?;
            let read = match code {
                0x0b => return Ok(last),
                0x41 => self.signed(32).map(|n| last = n as u32),
                0x42 => self.signed(64).map(drop),
                0x43 => {
                    let read = self.take(4);
                    read.map_err(|e| format!("read f32 constant: {e}"))?;
                    Ok(())
                }
                0x44 => {
                    let read = self.take(8);
                    read.map_err(|e| format!("read f64 constant: {e}"))?;
                    Ok(())
                }
                0x23 | 0xd2 => self.u32().map(drop),
                0x6a..=0x6c | 0x7c..=0x7e => {
                    let of = if code < 0x70 { "i32" } else { "i64" };
                    let does = ["add", "sub", "mul"];
                    let does =
                        does.get(usize::from(code & 0xf) - if code < 0x70 { 0xa } else { 0xc });
                    let name = format!("{of}.{}", does.unwrap_or(&""));
                    return Err(format!(
                        "{name} is not supported in a constant expression as {}",
                        disabled("extended-const")
                    ));
                }
                0xd0 => {
                    let of = self.byte();
                    let of = of.map_err(|e| format!("read reference type for ref.null: {e}"))?;
                    if !matches!(of, 0x70 | 0x6f | 0x69) {
                        self.at -= 1;
                        let read = self.u32();
                        read.map_err(|_| format!("invalid type for ref.null: 0x{of:x}"))?;
                    }
                    Ok(())
                }
                0xfd => {
                    let code = self.byte();
                    let code =
                        code.map_err(|e| format!("read vector instruction opcode suffix: {e}"))?;
                    if code != 0x0c {
                        return Err(format!(
                            "invalid vector opcode for const expression: {code:#x}"
                        ));
                    }
                    let left = self.data.len() - self.at;
                    let what = "read vector const instruction immediates";
                    self.take(16).map_err(|e| match left {
                        0 => format!("{what}: {e}"),
                        left => format!("{what}: needs 16 bytes but was {left} bytes"),
                    })?;
                    Ok(())
                }
                code => {
                    return Err(format!(
                        "invalid byte for const expression op code: {code:#x}"
                    ))
                }
            };
            read.map_err(|e| format!("read value: {e}"))?;
        }
    }

    fn element(&mut self) -> Read<()> {
        let prefix = self
            .u32()
            .map_err(|e| format!("read element prefix: {e}"))?;
        if prefix > 7 {
            return Err(format!("invalid element segment prefix: 0x{prefix:x}"));
        }
        let (passive, second, expressions) = (prefix & 1 != 0, prefix & 2 != 0, prefix & 4 != 0);
        if !passive {
            if second {
                self.size()?;
            }
            let offset = self.constant();
            offset.map_err(|e| format!("read expr for offset: {e}"))?;
        }
        // The first form of each says nothing of what it holds.
        if passive || second {
            let of = self.byte();
            match expressions {
                false => {
                    let of = of.map_err(|e| format!("read element prefix: {e}"))?;
                    if of != 0 {
                        return Err(format!("element kind must be zero but was 0x{of:x}"));
                    }
                }
                true => match of.map_err(|e| format!("read element ref type: {e}"))? {
                    prefix @ (0x63 | 0x64) => {
                        self.heap_type(prefix)?;
                    }
                    0x70 | 0x6f => {}
                    of => return Err(format!("invalid ref type for element: 0x{of:x}")),
                },
            }
        }
        if expressions {
            let count = self.u32();
            let count =
                count.map_err(|e| format!("failed to get the size of constexpr vector: {e}"))?;
            return (0..count).try_for_each(|_| self.constant().map(drop));
        }
        for _ in 0..self.size()? {
            let index = self
                .u32()
                .map_err(|e| format!("read function index: {e}"))?;
            if index >= MOST_ENTRIES {
                return Err(format!("too large function index in Element init: {index}"));
            }
        }
        Ok(())
    }

    fn body(&mut self) -> Read<()> {
        let size = self.u32();
        let size = size.map_err(|e| format!("get the size of code: {e}"))?;
        let from = self.at;
        let groups = self.u32();
        let groups = groups.map_err(|e| format!("get the size locals: {e}"))?;
        let ends = from + size as usize;
        if self.at > ends {
            return Err(END.to_owned());
        }
        let mut count = 0u64;
        for _ in 0..groups {
            let n = self.u32().map_err(|e| format!("read n of locals: {e}"))?;
            count += u64::from(n);
            let of = self
                .byte()
                .map_err(|e| format!("read type of local: {e}"))?;
            match of {
                0x7b..=0x7f | 0x70 | 0x6f | 0x69 => {}
                0x63 | 0x64 => {
                    let heap = self.signed(33);
                    heap.map_err(|e| format!("read local ref heap type: {e}"))?;
                }
                of => return Err(format!("invalid local type: 0x{of:x}")),
            }
        }
        if count > u64::from(u32::MAX) {
            return Err(format!("too many locals: {count}"));
        }
        let left = ends.checked_sub(self.at).ok_or(END)?;
        let code = self.take(left).map_err(|e| format!("read body: {e}"))?;
        match code.last() {
            Some(0x0b) => Ok(()),
            _ => Err("expr not end with OpcodeEnd".to_owned()),
        }
    }

    /// A segment of data, as [`Decoded`] holds one.
    fn data(&mut self) -> Read<Option<(u64, usize)>> {
        let prefix = self.u32();
        let prefix = prefix.map_err(|e| format!("read data segment prefix: {e}"))?;
        if prefix > 2 {
            return Err(format!("invalid data segment prefix: 0x{prefix:x}"));
        }
        if prefix == 2 {
            let memory = self.u32().map_err(|e| format!("read memory index: {e}"))?;
            if memory != 0 {
                return Err(format!("memory index must be zero but was {memory}"));
            }
        }
        let at = match prefix {
            1 => None,
            _ => {
                let offset = self.constant();
                Some(offset.map_err(|e| format!("read offset expression: {e}"))?)
            }
        };
        let size = self.u32();
        let size = size.map_err(|e| format!("get the size of vector: {e}"))?;
        let bytes = self.take(size as usize);
        bytes.map_err(|e| format!("read bytes for init: {e}"))?;
        Ok(at.map(|at| (u64::from(at), size as usize)))
    }
}

fn disabled(feature: &str) -> String {
    format!("feature \"{feature}\" is disabled")
}

/// So many pages as a size. The count wraps around.
fn bytes_of(pages: u32) -> String {
    let mut size = pages.wrapping_mul(64);
    for unit in ["Ki", "Mi", "Gi"] {
        if size < 1024 {
            return format!("{size} {unit}");
        }
        size /= 1024;
    }
    let mut text = String::new();
    // A String takes all that is written to it.
    let _ = write!(text, "{size} Ti");
    text
}

#[cfg(test)]
mod tests;
