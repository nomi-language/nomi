//! The image: its header, its sections and what a runner needs beside the
//! modules.

use std::borrow::Cow;
use std::ops::Index;

use crate::model::*;
use crate::wire::{record, Counts, DecodeError, Reader, Result, Wire, Writer};

/// The one version [`decode`] reads and [`encode`] writes.
pub const FORMAT_VERSION: u64 = 65;

const MAGIC: &[u8] = b"NOMIIR\0";

/// A decoded program: the modules, the lists they index, and what starts the
/// program.
///
/// Every id an image holds indexes the image's own lists, and [`encode`]
/// relies on that. `image[id]` reads the entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Each distinct string once. They are octets: text a Nomi program holds is
    /// UTF-8, and a file name is whatever its system allows.
    pub strings: Vec<Box<[u8]>>,
    pub symbols: Vec<Symbol>,
    /// How many type tables the types name as their owners. A table holds
    /// nothing else.
    pub tables: u32,
    /// The shared scalars (`ValTypeId::ANY` and the rest), then the image's
    /// own.
    pub val_types: Vec<ValType>,
    pub types: Vec<Type>,
    pub funcs: Vec<Func>,
    /// The program's own units, then the stdlib modules and generic
    /// instances it links.
    pub modules: Vec<Module>,
    pub entry: Option<ModuleId>,
    /// The keys of the program's own `host fn` bodies, sorted.
    pub host_keys: Vec<StrId>,
    /// Whether the entry declares `fn main`.
    pub has_main: bool,
    /// The project root std/compiler's hosts resolve imports against.
    pub root: StrId,
    /// The `export fn`s, in declaration order.
    pub exports: Vec<Export>,
    /// The `host fn`s, in declaration order. Only an image for a host that
    /// calls exported functions holds them.
    pub host_fns: Vec<HostFn>,
    /// The CLDR data the program carries, or "".
    pub locales: StrId,
    /// The files region's table, in the order the region holds them.
    pub files: Vec<FileEntry>,
}

record! {
    /// One exported function: each argument's JSON text goes through its
    /// parameter's `decode`, and the result through `encode`.
    Export {
        name: StrId,
        func: FuncId,
        params: Vec<ExportParam>,
        /// The result type as Nomi writes it, or "" for Unit, which has no
        /// `encode`.
        result: StrId,
        encode: Option<FuncId>,
    }
}

record! {
    ExportParam {
        name: StrId,
        ty: StrId,
        /// Takes JSON text and answers a `Result<ty, String>`.
        decode: FuncId,
    }
}

record! {
    /// One `host fn`, as a host that answers it in JSON calls it.
    HostFn {
        /// The key the host answers it under.
        key: StrId,
        name: StrId,
        params: Vec<HostFnParam>,
        /// The result type as Nomi writes it, or "" for Unit, which has no
        /// `decode`.
        result: StrId,
        decode: Option<FuncId>,
        /// Why the signature cannot cross as JSON, or "" when it can.
        no_json: StrId,
    }
}

record! {
    HostFnParam {
        name: StrId,
        ty: StrId,
        /// Absent when the signature cannot cross as JSON.
        encode: Option<FuncId>,
    }
}

/// One embedded file's contents in the files region.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    /// The SHA-256 in lowercase hex.
    pub sum: StrId,
    pub size: u64,
    /// Where it starts in the region: the sizes before it. The format does
    /// not hold it.
    pub offset: u64,
}

impl Image {
    /// How many bytes the files region has.
    pub fn region_size(&self) -> u64 {
        self.files.last().map_or(0, |f| f.offset + f.size)
    }

    /// The text of each string, by its id. One that is not UTF-8 is a file
    /// name, which only a `todo` prints. The locale data is no text that
    /// anything prints, and is megabytes long, so what is here for it is "".
    pub fn texts(&self) -> impl Iterator<Item = Cow<'_, str>> {
        let strings = self.strings.iter().enumerate();
        strings.map(|(id, x)| match id == self.locales.0 as usize {
            true => "".into(),
            false => String::from_utf8_lossy(x),
        })
    }
}

macro_rules! indexed {
    ($($id:ident => $list:ident: $entry:ty,)*) => {$(
        impl Index<$id> for Image {
            type Output = $entry;

            fn index(&self, id: $id) -> &$entry {
                &self.$list[id.0 as usize]
            }
        }
    )*};
}

indexed! {
    StrId => strings: [u8],
    SymbolId => symbols: Symbol,
    ValTypeId => val_types: ValType,
    TypeId => types: Type,
    FuncId => funcs: Func,
    ModuleId => modules: Module,
}

/// The magic, version, checksum and length that open an image.
struct Header {
    version: u64,
    crc: u32,
    /// Where the body starts and ends.
    start: usize,
    end: usize,
}

fn header(image: &[u8]) -> Result<Header> {
    if !image.starts_with(MAGIC) {
        return Err(DecodeError {
            offset: 0,
            message: "not a Nomi IR image".into(),
        });
    }
    let mut r = Reader::new(image, MAGIC.len(), Counts::default());
    let version = r.uv()?;
    let crc = u32::from_le_bytes(r.fixed("checksum")?);
    let len = r.uv()?;
    let start = r.at();
    r.bytes(len, "image")?;
    Ok(Header {
        version,
        crc,
        start,
        end: r.at(),
    })
}

/// An image as its code, which [`decode`] reads, and its files region.
pub fn split_image(image: &[u8]) -> Result<(&[u8], &[u8])> {
    Ok(image.split_at(header(image)?.end))
}

/// Reads an image's code. `bytes` is the code alone or the whole image,
/// whose files region is then checked for its length and not read.
pub fn decode(bytes: &[u8]) -> Result<Image> {
    let head = header(bytes)?;
    if head.version != FORMAT_VERSION {
        return Err(DecodeError {
            offset: MAGIC.len(),
            message: format!(
                "format version {}, this build reads {FORMAT_VERSION}",
                head.version
            ),
        });
    }
    let code = &bytes[..head.end];
    if crc32(&code[head.start..]) != head.crc {
        return Err(DecodeError {
            offset: head.start,
            message: "checksum mismatch".into(),
        });
    }
    let image = body(code, head.start)?;
    let region = (bytes.len() - head.end) as u64;
    let files = image.region_size();
    if region != 0 && region != files {
        return Err(DecodeError {
            offset: head.end,
            message: format!("{region} bytes follow the code, and its files region is {files}"),
        });
    }
    Ok(image)
}

fn body(code: &[u8], start: usize) -> Result<Image> {
    let mut r = Reader::new(code, start, Counts::default());
    let strings = Vec::<Box<[u8]>>::read(&mut r)?;
    r.counts.strings = strings.len();
    let symbols = Vec::<Symbol>::read(&mut r)?;
    r.counts.symbols = symbols.len();
    let tables = r.u32("table count")?;
    r.counts.tables = tables as usize;
    // Each record takes bytes of its own, so a count past them is a lie.
    let mut count = |what: &str| -> Result<usize> {
        let at = r.at();
        let n = r.uv()?;
        if n > r.left() as u64 {
            return r.error(at, format!("{n} {what} with {} bytes left", r.left()));
        }
        Ok(n as usize)
    };
    let own_val_types = count("value types")?;
    let own_types = count("types")?;
    let own_funcs = count("functions")?;
    let mut val_types = ValType::shared();
    r.counts.val_types = val_types.len() + own_val_types;
    r.counts.types = own_types;
    r.counts.funcs = own_funcs;

    val_types.extend(section(&mut r, "value types", |s| {
        records(s, own_val_types)
    })?);
    let types = section(&mut r, "types", |s| records(s, own_types))?;
    let funcs = section(&mut r, "functions", |s| records(s, own_funcs))?;
    let image = section(&mut r, "modules", |s| {
        let modules = Vec::<Module>::read(s)?;
        Ok(Image {
            strings,
            symbols,
            tables,
            val_types,
            types,
            funcs,
            entry: read_entry(s, modules.len())?,
            modules,
            host_keys: Wire::read(s)?,
            has_main: Wire::read(s)?,
            root: Wire::read(s)?,
            exports: Wire::read(s)?,
            host_fns: Wire::read(s)?,
            locales: Wire::read(s)?,
            files: read_files(s)?,
        })
    })?;
    r.finish("image")?;
    Ok(image)
}

/// Reads one section: its length, then what `read` reads, which must be all
/// of it.
fn section<T>(
    r: &mut Reader,
    what: &str,
    read: impl FnOnce(&mut Reader) -> Result<T>,
) -> Result<T> {
    let len = r.uv()?;
    let start = r.at();
    r.bytes(len, what)?;
    let mut s = r.section(start);
    let out = read(&mut s)?;
    s.finish(what)?;
    Ok(out)
}

fn records<T: Wire>(s: &mut Reader, n: usize) -> Result<Vec<T>> {
    (0..n).map(|_| T::read(s)).collect()
}

fn read_entry(s: &mut Reader, modules: usize) -> Result<Option<ModuleId>> {
    let at = s.at();
    match s.sv()? {
        -1 => Ok(None),
        i if i >= 0 && i < modules as i64 => Ok(Some(ModuleId(i as u32))),
        i => s.error(at, format!("entry {i} outside {modules} modules")),
    }
}

fn read_files(s: &mut Reader) -> Result<Vec<FileEntry>> {
    let mut offset = 0u64;
    let mut files = Vec::new();
    for _ in 0..s.uv()? {
        let sum = Wire::read(s)?;
        let at = s.at();
        let size = s.uv()?;
        let end = offset.checked_add(size).filter(|&n| n <= i64::MAX as u64);
        let Some(end) = end else {
            return s.error(at, format!("an embedded file of {size} bytes"));
        };
        files.push(FileEntry { sum, size, offset });
        offset = end;
    }
    Ok(files)
}

/// Writes an image's code. The files region is not part of it.
pub fn encode(image: &Image) -> Vec<u8> {
    let mut body = Writer::default();
    image.strings.write(&mut body);
    image.symbols.write(&mut body);
    image.tables.write(&mut body);
    let own_val_types = &image.val_types[ValType::shared().len()..];
    body.uv(own_val_types.len() as u64);
    body.uv(image.types.len() as u64);
    body.uv(image.funcs.len() as u64);
    write_section(&mut body, |s| own_val_types.iter().for_each(|t| t.write(s)));
    write_section(&mut body, |s| image.types.iter().for_each(|t| t.write(s)));
    write_section(&mut body, |s| image.funcs.iter().for_each(|f| f.write(s)));
    write_section(&mut body, |s| {
        image.modules.write(s);
        s.sv(image.entry.map_or(-1, |m| i64::from(m.0)));
        image.host_keys.write(s);
        image.has_main.write(s);
        image.root.write(s);
        image.exports.write(s);
        image.host_fns.write(s);
        image.locales.write(s);
        s.uv(image.files.len() as u64);
        for f in &image.files {
            f.sum.write(s);
            s.uv(f.size);
        }
    });

    let mut out = Writer::default();
    out.out.extend_from_slice(MAGIC);
    out.uv(FORMAT_VERSION);
    out.out.extend(crc32(&body.out).to_le_bytes());
    out.uv(body.out.len() as u64);
    out.out.extend(body.out);
    out.out
}

fn write_section(body: &mut Writer, write: impl FnOnce(&mut Writer)) {
    let mut s = Writer::default();
    write(&mut s);
    body.uv(s.out.len() as u64);
    body.out.extend(s.out);
}

/// CRC-32/ISO-HDLC, the one that zip and PNG have. It takes eight bytes at a
/// time, since an image carries megabytes of locale data.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    /// What a byte does to the sum with that many zero bytes after it.
    const TABLES: [[u32; 256]; 8] = {
        let mut tables = [[0; 256]; 8];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut bit = 0;
            while bit < 8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                bit += 1;
            }
            tables[0][i] = c;
            i += 1;
        }
        let mut after = 1;
        while after < 8 {
            let mut i = 0;
            while i < 256 {
                let c = tables[after - 1][i];
                tables[after][i] = tables[0][(c & 0xff) as usize] ^ (c >> 8);
                i += 1;
            }
            after += 1;
        }
        tables
    };
    let (eights, rest) = bytes.as_chunks::<8>();
    let sum = eights.iter().fold(!0, |c: u32, eight| {
        let c = u64::from_le_bytes(*eight) ^ u64::from(c);
        let each = TABLES.iter().rev().zip(c.to_le_bytes());
        each.fold(0, |sum, (table, b)| sum ^ table[usize::from(b)])
    });
    let one = |c: u32, &b: &u8| TABLES[0][usize::from(c as u8 ^ b)] ^ (c >> 8);
    !rest.iter().fold(sum, one)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_of;
    use crate::wire::List;

    const NAME: StrId = StrId(1);
    const SYM: SymbolId = SymbolId(0);
    const FUNC: FuncId = FuncId(0);

    fn pos(line: i32) -> Pos {
        Pos {
            file: StrId((line % 2) as u32),
            line,
            col: 7,
            end_line: line + 1,
            end_col: 3,
            synth: line % 3 == 0,
            stdlib: line % 5 == 0,
        }
    }

    /// One of each instruction.
    fn instrs() -> Vec<Instr> {
        let (a, b, c) = (Temp(1), Temp(2), Temp(300));
        let call = Call {
            pos: pos(2),
            dst: a,
            form: CalleeForm::Dispatched,
            callee: Some(SYM),
            func: Temp::NONE,
            key_at: -1,
            args: vec![b, c].into(),
            tail: true,
            crosses: false,
        };
        let embedded = Const {
            pos: pos(12),
            dst: a,
            kind: ConstKind::Embedded,
            num: i64::MIN,
            flt: -0.5,
            text: NAME,
            typ: None,
            big: StrId(0),
            sum: Some(NAME),
        };
        #[rustfmt::skip]
        let all = vec![
            Instr::Arith(Arith { pos: pos(1), dst: a, lhs: b, rhs: c, op: ArithOp::Shr, dom: Domain::Float, over: None }),
            Instr::Call(call.clone()),
            Instr::Concat(Concat { pos: pos(3), dst: a, parts: List::NIL }),
            Instr::Defer(Defer { pos: pos(4), id: 1, on_error: true, call }),
            Instr::RunDefer(RunDefer { pos: pos(5), id: 1, val: b }),
            Instr::FuncValue(FuncValue { pos: pos(6), dst: a, body: FUNC, self_capture: true, keeps: false, captures: vec![b].into() }),
            Instr::Assert(Assert {
                pos: pos(7), dst: a, subj: b, kw: AssertKeyword::Check, text: NAME, mismatch: false, answer: c,
                binding: Some(AssertBinding {
                    name: NAME, expr: NAME, val: b, stages: vec![AssertStage { text: NAME, val: c }].into(),
                }),
            }),
            Instr::Record(Record { pos: pos(8), val: a, kind: RecordKind::Stage, text: NAME, suppress: true, before: NAME, after: StrId(0) }),
            Instr::Iter(Iter { pos: pos(9), dst: a, op: IterOp::Windows, over: IterDomain::Nothing, sig: true, args: vec![].into() }),
            Instr::Compare(Compare { pos: pos(10), dst: a, op: CompareOp::Ge, shape: ValShape::Iface, lhs: b, rhs: c, rank: true }),
            Instr::Const(embedded.clone()),
            Instr::Const(Const { kind: ConstKind::Marker, typ: Some(SYM), sum: None, ..embedded }),
            Instr::Bind(Bind { pos: pos(13), dst: a, src: b, sym: SYM }),
            Instr::Match(Match { pos: pos(14), dst: a, subj: b, arg: c, kind: MatchKind::VectorMin, sym: Some(SYM), text: NAME, idx: 2, embeds: None }),
            Instr::NoMatch(NoMatch { pos: pos(15) }),
            Instr::Not(Not { pos: pos(16), dst: a, val: b }),
            Instr::Proj(Proj {
                pos: pos(17), dst: a, subj: b, kind: ProjKind::ListSlice, sym: None, text: NAME, idx: -1,
                shape: ValShape::Unknown, field: NAME, embeds: Some(SYM), drop: 3,
            }),
            Instr::Make(Make {
                pos: pos(18), dst: a, kind: MakeKind::Update, typ: Some(SYM), text: NAME, names: vec![NAME].into(),
                ops: vec![b, c].into(), tail: Temp::NONE, incl: true, embeds: None,
            }),
            Instr::Slot(Slot { pos: pos(19), slot: a, ty: TypeId(0) }),
            Instr::Store(Store { pos: pos(20), kind: StoreKind::AppField, sym: SYM, src: b }),
            Instr::Ref(Ref { pos: pos(21), dst: a, kind: RefKind::Scope, sym: SYM, keeps: true }),
            Instr::Copy(Copy { pos: pos(22), dst: a, src: b }),
            Instr::Render(Render {
                pos: pos(23), dst: a, src: b, kind: RenderKind::Debug, erased: true,
                impls: vec![PartImpl { ty: NAME, inst: StrId(0), func: SYM }].into(),
            }),
            Instr::Try(Try { pos: pos(24), src: a, text: NAME }),
            Instr::Todo(Todo { pos: pos(25), dst: a, reason: NAME }),
            Instr::Subtests(Subtests { pos: pos(26), rows: a, row: b, text: NAME, name: c, name_line: 9, name_text: NAME }),
            Instr::CtlRead(CtlRead { pos: pos(27), dst: a, src: b, part: CtlPart::Value }),
            Instr::Unreachable(Unreachable { pos: pos(28), dst: a, reason: NAME }),
        ];
        all
    }

    /// An image that holds every record there is, with a files region of
    /// eight bytes.
    fn sample() -> Image {
        let block = |term| Block {
            pos: pos(1),
            label: NAME,
            fault: None,
            instrs: List::NIL,
            term,
            stmts: List::NIL,
        };
        let entry = Block {
            fault: Some(FaultEdge {
                block: BlockId(1),
                pos: pos(4),
            }),
            instrs: instrs().into(),
            stmts: vec![StmtMark {
                index: 2,
                pos: pos(5),
                kind: StmtKind::Statement,
            }]
            .into(),
            ..block(Some(Term::Branch(Branch {
                pos: pos(6),
                cond: Temp(1),
                if_true: BlockId(1),
                if_false: BlockId(2),
            })))
        };
        let func = Func {
            pos: pos(1),
            label: NAME,
            name: NAME,
            sym: Some(SYM),
            next: Temp(300),
            params: vec![Param {
                sym: SYM,
                temp: Temp(1),
                shape: ValShape::Int,
            }]
            .into(),
            types: vec![None, Some(ValTypeId::INT), Some(ValTypeId(10))].into(),
            blocks: vec![
                entry,
                block(Some(Term::Jump(Jump {
                    pos: pos(7),
                    target: BlockId(2),
                }))),
                block(Some(Term::Return(Return {
                    pos: pos(8),
                    val: Temp(1),
                    has_val: true,
                    ctl: Ctl::EmitStop,
                }))),
                block(None),
            ]
            .into(),
            regions: vec![Region {
                func: FUNC,
                at: BlockId(0),
                first: BlockId(3),
                count: 1,
                params: vec![Temp(2)].into(),
                pair: false,
            }]
            .into(),
            defs: vec![None, Some(InstrId(27))].into(),
            vars: vec![Var {
                name: NAME,
                temp: Temp(1),
                ty: NAME,
                scope: Pos {
                    end_line: i32::MAX,
                    ..pos(1)
                },
                decl: Pos::default(),
            }]
            .into(),
            pipes: vec![Pipe {
                pos: pos(3),
                stages: vec![PipeStage {
                    text: NAME,
                    temp: Temp(2),
                    pos: pos(3),
                }]
                .into(),
            }]
            .into(),
        };
        let fields = || {
            List::from(vec![Field {
                name: NAME,
                ty: ValTypeId(10),
            }])
        };
        let own_val_type = ValType {
            kind: ValKind::Enum,
            sym: Some(SYM),
            elems: vec![ValTypeId::ANY].into(),
            names: vec![NAME].into(),
            result: Some(ValTypeId::NEVER),
            spread: true,
            layout: Some(Layout {
                fields: fields(),
                variants: vec![Variant {
                    name: NAME,
                    form: VariantForm::Fields,
                    fields: fields(),
                    spread: false,
                }]
                .into(),
            }),
        };
        let mut val_types = ValType::shared();
        val_types.push(own_val_type);
        let display = || {
            List::from(vec![DisplayImpl {
                ty: SYM,
                func: SymbolId(1),
            }])
        };
        let module = Module {
            name: NAME,
            funcs: vec![FUNC].into(),
            cells: vec![Cell {
                sym: SYM,
                ty: TypeId(0),
                initializer: Some(FUNC),
            }]
            .into(),
            tests: vec![TestCase {
                name: NAME,
                func: FUNC,
                group: TestGroup {
                    boot: Some(SYM),
                    startup: None,
                    virtual_clock: true,
                    boot_line: 200,
                    boot_text: NAME,
                },
            }]
            .into(),
            boot: Some(SYM),
            main_failure: None,
            main_exit: true,
            boot_decl: BootDecl {
                boot: None,
                render: Some(SYM),
                exit: false,
            },
            test_boots: vec![SYM].into(),
            impls: vec![Impl {
                method: SYM,
                ty: SYM,
                func: SYM,
            }]
            .into(),
            unretained_impls: List::NIL,
            displays: display(),
            row_debugs: vec![].into(),
            equates: display(),
            hashes: List::NIL,
        };
        Image {
            strings: vec![(*b"").into(), (*b"name").into(), (*b"\xff").into()],
            symbols: vec![
                Symbol {
                    name: NAME,
                    link: StrId(0),
                    imp: None,
                },
                Symbol {
                    name: NAME,
                    link: NAME,
                    imp: Some(ImplFunc {
                        ty: NAME,
                        interface: NAME,
                        func: NAME,
                    }),
                },
            ],
            tables: 1,
            val_types,
            types: vec![Type {
                owner: Some(TableId(0)),
                name: NAME,
                form: TypeForm::Existential,
                val: Some(ValTypeId(10)),
                embeds: vec![TypeId(0)].into(),
                conforms: vec![TypeId(0)].into(),
            }],
            funcs: vec![func],
            modules: vec![module],
            entry: Some(ModuleId(0)),
            host_keys: vec![NAME],
            has_main: true,
            root: NAME,
            exports: vec![Export {
                name: NAME,
                func: FUNC,
                params: vec![ExportParam {
                    name: NAME,
                    ty: NAME,
                    decode: FUNC,
                }],
                result: NAME,
                encode: Some(FUNC),
            }],
            host_fns: vec![HostFn {
                key: NAME,
                name: NAME,
                params: vec![HostFnParam {
                    name: NAME,
                    ty: NAME,
                    encode: None,
                }],
                result: StrId(0),
                decode: None,
                no_json: NAME,
            }],
            locales: StrId(2),
            files: vec![
                FileEntry {
                    sum: NAME,
                    size: 5,
                    offset: 0,
                },
                FileEntry {
                    sum: StrId(2),
                    size: 3,
                    offset: 5,
                },
            ],
        }
    }

    /// Gives a changed body the checksum its header must hold.
    fn reseal(code: &mut [u8]) {
        let head = header(code).unwrap();
        let sum = crc32(&code[head.start..head.end]).to_le_bytes();
        code[MAGIC.len() + 1..][..4].copy_from_slice(&sum);
    }

    fn message(bytes: &[u8]) -> String {
        decode(bytes).unwrap_err().message
    }

    #[test]
    fn a_crc_is_that_of_iso_hdlc() {
        // The check value that the algorithm is published with.
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        // Of bytes with more than one length after the last eight.
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414f_a339
        );
        assert_eq!(crc32(&[0; 32]), 0x190a_55ad);
        assert_eq!(crc32(b"a"), 0xe8b7_be43);
    }

    #[test]
    fn an_image_of_every_record_round_trips() {
        let image = sample();
        for kind in Instr::KINDS {
            assert!(
                image.funcs[0].blocks[0]
                    .instrs
                    .iter()
                    .any(|i| i.kind() == *kind),
                "the sample has no {kind}"
            );
        }
        let code = encode(&image);
        let read = decode(&code).unwrap();
        assert_eq!(read, image);
        assert_eq!(encode(&read), code);
    }

    /// The sample's function in an image that holds everything in another
    /// place, and says it is somewhere else in the source.
    fn moved(change: impl Fn(&mut Func)) -> Vec<u8> {
        let mut image = sample();
        image.strings.push((*b"a debugger's name").into());
        let func = &mut image.funcs[0];
        func.pos = pos(90);
        let mut blocks: Vec<Block> = func.blocks.iter().cloned().collect();
        let mut instrs: Vec<Instr> = blocks[0].instrs.iter().cloned().collect();
        for x in &mut instrs {
            match x {
                Instr::Const(x) => x.pos = pos(91),
                Instr::Subtests(x) => x.name_line = 92,
                _ => {}
            }
        }
        blocks[0].instrs = instrs.into();
        blocks[0].stmts = List::NIL;
        func.blocks = blocks.into();
        func.vars = vec![Var {
            name: StrId(3),
            temp: Temp(1),
            ty: NAME,
            scope: pos(93),
            decl: pos(93),
        }]
        .into();
        change(func);
        code_of(&image, FUNC)
    }

    #[test]
    fn code_that_only_moved_is_the_same() {
        let was = code_of(&sample(), FUNC);
        assert!(was == moved(|_| ()));
        assert!(was != moved(|x| x.next = Temp(301)));
        assert!(was != moved(|x| x.name = StrId(2)));

        // The name of a local says nothing, and a linkage name does.
        let mut image = sample();
        image.symbols[0].name = StrId(2);
        assert!(was == code_of(&image, FUNC));
        image.symbols[0].link = NAME;
        assert!(was != code_of(&image, FUNC));
    }

    #[test]
    fn a_header_that_is_not_one_is_an_error() {
        let code = encode(&sample());
        assert_eq!(message(b""), "not a Nomi IR image");
        assert_eq!(message(b"NOMIIR\x01"), "not a Nomi IR image");

        let mut version = code.clone();
        version[MAGIC.len()] += 1;
        assert_eq!(
            message(&version),
            format!(
                "format version {}, this build reads {FORMAT_VERSION}",
                FORMAT_VERSION + 1
            )
        );

        let mut body = code.clone();
        *body.last_mut().unwrap() ^= 1;
        assert_eq!(message(&body), "checksum mismatch");
    }

    #[test]
    fn a_truncated_image_is_an_error() {
        let code = encode(&sample());
        for n in 0..code.len() {
            assert!(decode(&code[..n]).is_err(), "the first {n} bytes decode");
            assert!(
                split_image(&code[..n]).is_err(),
                "the first {n} bytes split"
            );
        }
    }

    #[test]
    fn the_files_region_follows_the_code() {
        let image = sample();
        let code = encode(&image);
        let whole = [&code[..], b"fivebsix"].concat();
        assert_eq!(split_image(&whole), Ok((&code[..], &b"fivebsix"[..])));
        assert_eq!(decode(&whole).as_ref(), Ok(&image));
        assert_eq!(
            message(&whole[..whole.len() - 1]),
            "7 bytes follow the code, and its files region is 8"
        );
    }

    /// Every bit of the body flipped, one at a time, under a checksum that
    /// holds: what still decodes is another image, whose bytes these are.
    #[test]
    fn a_corrupt_body_is_an_error_or_another_image() {
        let code = encode(&sample());
        let start = header(&code).unwrap().start;
        let (mut refused, mut read) = (0, 0);
        for at in start..code.len() {
            for bit in 0..8 {
                let mut bytes = code.clone();
                bytes[at] ^= 1 << bit;
                reseal(&mut bytes);
                match decode(&bytes) {
                    Err(e) => {
                        assert!((start..=code.len()).contains(&e.offset), "{e}");
                        refused += 1;
                    }
                    Ok(image) => {
                        assert!(encode(&image) == bytes, "bit {bit} of byte {at}");
                        read += 1;
                    }
                }
            }
        }
        println!("{refused} refused, {read} read");
        assert!(refused > 0 && read > 0);
    }
}
