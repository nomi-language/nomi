//! The graph: one type per record the image holds, with its fields in the
//! order the image writes them, and what each means.

use crate::wire::{codes, record, tagged, List, Reader, Result, Wire, Writer};

// --- references -----------------------------------------------------------

/// An index into one of the image's lists. A reference that may be absent is
/// an `Option`, which the image writes as 0, and entry `i` as `i + 1`.
macro_rules! ids {
    ($($(#[$meta:meta])* $name:ident, $count:ident, $what:literal;)*) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);

        impl Wire for $name {
            const ZERO_IS_NONE: bool = true;

            fn read(r: &mut Reader) -> Result<Self> {
                let at = r.index(1, r.counts.$count, $what)?;
                Ok($name(r.placed(at, |x| &x.$count)))
            }

            fn write(&self, w: &mut Writer) {
                let id = match &mut w.named {
                    Some(named) => named.$count.of(self.0),
                    None => self.0,
                };
                w.uv(u64::from(id) + 1);
            }
        }
    )*};
}

ids! {
    /// A declaration, by its place in `Image::symbols`. Two declarations of
    /// one name are two symbols.
    SymbolId, symbols, "symbol";
    /// A type table. It has no entry: only a type's owner names one.
    TableId, tables, "table";
    /// A place in `Image::val_types`, whose first ten are the scalars every
    /// image shares.
    ValTypeId, val_types, "value type";
    /// A place in `Image::types`.
    TypeId, types, "type";
    /// A place in `Image::funcs`.
    FuncId, funcs, "function";
    /// An instruction, counted over its function's blocks in order. A
    /// deferred call is part of its `Defer` and has no number.
    InstrId, instrs, "instruction";
}

/// A string, by its place in `Image::strings`. Each string is there once, so
/// two ids are equal when their strings are. A string that is not there is the
/// empty one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StrId(pub u32);

impl Wire for StrId {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.index(0, r.counts.strings, "string")?;
        Ok(StrId(r.placed(at, |x| &x.strings)))
    }

    fn write(&self, w: &mut Writer) {
        let id = match &mut w.named {
            Some(named) => named.strings.of(self.0),
            None => self.0,
        };
        w.uv(u64::from(id));
    }
}

/// A place in `Image::modules`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModuleId(pub u32);

/// A temporary of a function, from 1 to `Func::next`, or `NONE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Temp(pub u32);

impl Temp {
    pub const NONE: Temp = Temp(0);
}

impl Wire for Temp {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.u32("temporary")?;
        Ok(Temp(r.placed(at, |x| &x.temps)))
    }

    fn write(&self, w: &mut Writer) {
        if let Some(named) = &mut w.named {
            named.temps.push(*self);
        }
        w.uv(u64::from(self.0));
    }
}

/// A place in `Func::blocks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u32);

impl Wire for BlockId {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.u32("block")?;
        Ok(BlockId(r.placed(at, |x| &x.blocks)))
    }

    fn write(&self, w: &mut Writer) {
        w.uv(u64::from(self.0));
    }
}

/// A source position. A point's end is its start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pos {
    pub file: StrId,
    pub line: i32,
    pub col: i32,
    pub end_line: i32,
    pub end_col: i32,
    /// The front end derived it (a `derive`'s code) rather than read it.
    pub synth: bool,
    /// It is in a standard library module's source, so a trap there is
    /// reported at the program's call into the stdlib.
    pub stdlib: bool,
}

// --- symbols, types -------------------------------------------------------

record! {
    /// A declaration's identity.
    Symbol {
        name: StrId,
        /// The linkage name, or "" for a symbol only its own module names.
        link: StrId,
        /// The impl function this declares, when it is one.
        imp: Option<ImplFunc>,
    }
}

record! {
    /// An impl's function, by the parts of its name.
    ImplFunc {
        ty: StrId,
        interface: StrId,
        func: StrId,
    }
}

record! {
    /// What a temporary holds, in Nomi's terms.
    ValType {
        kind: ValKind,
        /// The declaration of a nominal type.
        sym: Option<SymbolId>,
        /// The parts `kind` says it has.
        elems: List<ValTypeId>,
        /// A record's field names, parallel to `elems`.
        names: List<StrId>,
        /// A function type's result.
        result: Option<ValTypeId>,
        /// A distinct's inner type is written as a tuple of its parts.
        spread: bool,
        layout: Option<Layout>,
    }
}

codes! {
    ValKind {
        /// An erased position: the value describes itself at run time.
        Any = 1,
        Unit = 2,
        Bool = 3,
        Int = 4,
        Float = 5,
        Byte = 6,
        String = 7,
        Bytes = 8,
        Decimal = 9,
        /// `elems` are the type arguments.
        Struct = 10,
        /// `elems` are the type arguments.
        Enum = 11,
        /// `elems[0]` is the inner type and the rest the type arguments; a
        /// marker has none.
        Distinct = 12,
        Tuple = 13,
        /// An anonymous struct, its fields in sorted order.
        Record = 14,
        List = 15,
        Set = 16,
        Vector = 17,
        Map = 18,
        Range = 19,
        /// A lowered `Iter<T>`.
        Seq = 20,
        /// `elems` are the parameters.
        Func = 21,
        /// An interface value. `elems` are a conjunction's members.
        Iface = 22,
        /// An opaque host value.
        Handle = 23,
        /// `Infallible`, the type with no values.
        Never = 24,
    }
}

/// The scalars every image shares, which it refers to and does not hold.
const SHARED: [ValKind; 10] = [
    ValKind::Any,
    ValKind::Unit,
    ValKind::Bool,
    ValKind::Int,
    ValKind::Float,
    ValKind::Byte,
    ValKind::String,
    ValKind::Bytes,
    ValKind::Decimal,
    ValKind::Never,
];

impl ValTypeId {
    pub const ANY: ValTypeId = ValTypeId(0);
    pub const UNIT: ValTypeId = ValTypeId(1);
    pub const BOOL: ValTypeId = ValTypeId(2);
    pub const INT: ValTypeId = ValTypeId(3);
    pub const FLOAT: ValTypeId = ValTypeId(4);
    pub const BYTE: ValTypeId = ValTypeId(5);
    pub const STRING: ValTypeId = ValTypeId(6);
    pub const BYTES: ValTypeId = ValTypeId(7);
    pub const DECIMAL: ValTypeId = ValTypeId(8);
    pub const NEVER: ValTypeId = ValTypeId(9);
}

impl ValType {
    /// The scalars that open every image's `val_types`.
    pub fn shared() -> Vec<ValType> {
        let scalar = |&kind| ValType {
            kind,
            sym: None,
            elems: List::NIL,
            names: List::NIL,
            result: None,
            spread: false,
            layout: None,
        };
        SHARED.iter().map(scalar).collect()
    }
}

record! {
    /// A struct's fields or an enum's variants, in declaration order.
    Layout {
        fields: List<Field>,
        /// A variant's index is its tag.
        variants: List<Variant>,
    }
}

record! {
    Field {
        /// "" for a variant's positional payload.
        name: StrId,
        ty: ValTypeId,
    }
}

record! {
    Variant {
        name: StrId,
        form: VariantForm,
        fields: List<Field>,
        /// A positional payload is written as a tuple of its parts.
        spread: bool,
    }
}

codes! {
    VariantForm {
        Bare = 1,
        Positional = 2,
        Fields = 3,
        /// An `embeds` variant: its one payload is the value.
        Embedded = 4,
    }
}

record! {
    /// A type a slot or a cell names.
    Type {
        owner: Option<TableId>,
        /// For display. Two types may share it.
        name: StrId,
        form: TypeForm,
        val: Option<ValTypeId>,
        /// The types this enum's variants embed.
        embeds: List<TypeId>,
        /// The existentials this type has an impl of.
        conforms: List<TypeId>,
    }
}

codes! {
    TypeForm {
        Concrete = 0,
        Existential = 1,
    }
}

// --- modules --------------------------------------------------------------

record! {
    /// One compilation unit.
    Module {
        name: StrId,
        funcs: List<FuncId>,
        cells: List<Cell>,
        tests: List<TestCase>,
        /// The program boot this unit declares, which it may not hold.
        boot: Option<SymbolId>,
        /// Renders the payload of an `Err` that `fn main` returns.
        main_failure: Option<SymbolId>,
        /// Whether main's error type is std/process's `Exit`.
        main_exit: bool,
        boot_decl: BootDecl,
        /// The boots the test groups declare.
        test_boots: List<SymbolId>,
        /// The dispatch entries.
        impls: List<Impl>,
        /// Interface methods implemented for some type with no entry in
        /// `impls`.
        unretained_impls: List<SymbolId>,
        displays: List<DisplayImpl>,
        /// The hand-written `impl Debug`s.
        row_debugs: List<DisplayImpl>,
        /// The hand-written `impl Equatable`s.
        equates: List<DisplayImpl>,
        /// The hand-written `impl Hashable`s.
        hashes: List<DisplayImpl>,
    }
}

record! {
    /// Storage of the module that holds it.
    Cell {
        sym: SymbolId,
        ty: TypeId,
        /// Runs once, at the first `RefKind::Once` read.
        initializer: Option<FuncId>,
    }
}

record! {
    /// One `test`.
    TestCase {
        /// The name the report prints, with its groups' names.
        name: StrId,
        func: FuncId,
        group: TestGroup,
    }
}

record! {
    /// What a runner arranges around each case of a group.
    TestGroup {
        /// Started afresh for each case.
        boot: Option<SymbolId>,
        /// Answers the `Startup` the boot receives.
        startup: Option<SymbolId>,
        virtual_clock: bool,
        boot_line: u32,
        boot_text: StrId,
    }
}

record! {
    /// The entry boot a unit declares.
    BootDecl {
        boot: Option<SymbolId>,
        /// Renders the payload of an `Err` the boot returns.
        render: Option<SymbolId>,
        /// Whether that payload is std/process's `Exit`.
        exit: bool,
    }
}

record! {
    /// `func` implements interface method `method` for values of `ty`.
    Impl {
        method: SymbolId,
        ty: SymbolId,
        func: SymbolId,
    }
}

record! {
    /// `func` answers one interface (Display, Debug, Equatable or Hashable,
    /// by the list that holds this) for values of `ty`.
    DisplayImpl {
        ty: SymbolId,
        func: SymbolId,
    }
}

// --- functions ------------------------------------------------------------

/// A function's body and what a debugger reads of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Func {
    pub pos: Pos,
    pub label: StrId,
    pub name: StrId,
    pub sym: Option<SymbolId>,
    /// The last temporary allocated.
    pub next: Temp,
    pub params: List<Param>,
    /// What each temporary holds, indexed by the temporary.
    pub types: List<Option<ValTypeId>>,
    /// The first is the entry. A function whose body is a region of another
    /// has none, and its other temporaries and what a debugger reads of it are
    /// that one's (crate doc, "Regions").
    pub blocks: List<Block>,
    pub regions: List<Region>,
    /// The instruction the producer appended first that writes each
    /// temporary, indexed by the temporary. It need not be the first in
    /// block order.
    pub defs: List<Option<InstrId>>,
    pub vars: List<Var>,
    pub pipes: List<Pipe>,
}

impl Func {
    /// The instruction `defs` names.
    pub fn instr(&self, id: InstrId) -> Option<&Instr> {
        self.blocks
            .iter()
            .flat_map(|b| b.instrs.iter())
            .nth(id.0 as usize)
    }
}

impl Wire for Func {
    fn read(r: &mut Reader) -> Result<Self> {
        let pos = Wire::read(r)?;
        let label = Wire::read(r)?;
        let name = Wire::read(r)?;
        let sym = Wire::read(r)?;
        let next = Wire::read(r)?;
        let params = Wire::read(r)?;
        let types = Wire::read(r)?;
        let blocks = List::<Block>::read(r)?;
        r.counts.instrs = blocks.iter().map(|b| b.instrs.len()).sum();
        Ok(Func {
            pos,
            label,
            name,
            sym,
            next,
            params,
            types,
            blocks,
            regions: Wire::read(r)?,
            defs: Wire::read(r)?,
            vars: Wire::read(r)?,
            pipes: Wire::read(r)?,
        })
    }

    fn write(&self, w: &mut Writer) {
        self.pos.write(w);
        self.label.write(w);
        self.name.write(w);
        self.sym.write(w);
        self.next.write(w);
        self.params.write(w);
        self.types.write(w);
        self.blocks.write(w);
        self.regions.write(w);
        self.defs.write(w);
        self.vars.write(w);
        self.pipes.write(w);
    }
}

record! {
    /// A parameter: a declaration, and the temporary that a call fills.
    Param {
        sym: SymbolId,
        temp: Temp,
        shape: ValShape,
    }
}

record! {
    /// The body of a function that one call of this one runs (crate doc,
    /// "Regions").
    Region {
        /// The function whose body it is.
        func: FuncId,
        /// The block whose last instruction calls it. A jump ends that block.
        at: BlockId,
        /// Its entry, which nothing jumps to, and the first of its blocks.
        first: BlockId,
        /// How many blocks it has, those of the regions inside it counted.
        count: u32,
        /// The temporaries that its arguments go to. One that is none takes a
        /// value that the body does not read.
        params: List<Temp>,
        /// Its last argument is a tuple of two, and the last two of `params`
        /// are for its parts. The body reads nothing else of it.
        pair: bool,
    }
}

record! {
    /// Instructions that run in order, and what ends them.
    Block {
        pos: Pos,
        label: StrId,
        fault: Option<FaultEdge>,
        instrs: List<Instr>,
        term: Option<Term>,
        stmts: List<StmtMark>,
    }
}

record! {
    /// Where control goes when an instruction of the block faults.
    FaultEdge {
        block: BlockId,
        pos: Pos,
    }
}

record! {
    /// A statement starts at instruction `index` of its block, the
    /// terminator when that is the instruction count.
    StmtMark {
        index: u32,
        pos: Pos,
        kind: StmtKind,
    }
}

codes! {
    StmtKind {
        Statement = 0,
        /// A `case` arm or an `if` branch.
        Arm = 1,
        Iteration = 2,
        /// A stage of a `|>` pipeline.
        Stage = 3,
    }
}

record! {
    /// A name a debugger shows.
    Var {
        name: StrId,
        temp: Temp,
        /// The type as Nomi writes it.
        ty: StrId,
        scope: Pos,
        /// Where the name is bound, or a position with line 0.
        decl: Pos,
    }
}

record! {
    /// A pipeline a debugger shows stage by stage, its head first.
    Pipe {
        pos: Pos,
        stages: List<PipeStage>,
    }
}

record! {
    /// What a stage was written as, and what it came to.
    PipeStage {
        text: StrId,
        temp: Temp,
        pos: Pos,
    }
}

codes! {
    /// The coarse class of a value.
    ValShape {
        /// The producer does not know.
        Unknown = 0,
        Unit = 1,
        Bool = 2,
        Int = 3,
        Float = 4,
        Decimal = 5,
        String = 6,
        Struct = 7,
        Tuple = 8,
        Variant = 9,
        Distinct = 10,
        Container = 11,
        Func = 12,
        Iface = 13,
    }
}

// --- terminators ----------------------------------------------------------

tagged! {
    Term {
        1 => Jump,
        2 => Branch,
        3 => Return,
    }
}

record! {
    /// Goes to a block.
    Jump {
        pos: Pos,
        target: BlockId,
    }
}

record! {
    /// Goes to one of two blocks by a Bool.
    Branch {
        pos: Pos,
        cond: Temp,
        if_true: BlockId,
        if_false: BlockId,
    }
}

record! {
    /// Ends the function.
    Return {
        pos: Pos,
        val: Temp,
        has_val: bool,
        ctl: Ctl,
    }
}

codes! {
    /// What `break` and `continue` tell the iteration that called a
    /// callback.
    Ctl {
        /// An ordinary return.
        None = 0,
        /// No value; ask for more.
        Skip = 1,
        /// The value stands, then the source stops.
        EmitStop = 2,
        /// No value, and the source stops.
        Stop = 3,
    }
}

// --- instructions ---------------------------------------------------------

tagged! {
    Instr {
        1 => Arith,
        2 => Call,
        3 => Concat,
        4 => Defer,
        5 => RunDefer,
        6 => FuncValue,
        7 => Assert,
        8 => Record,
        9 => Iter,
        10 => Compare,
        11 => Const,
        12 => Bind,
        13 => Match,
        14 => NoMatch,
        15 => Not,
        16 => Proj,
        17 => Make,
        18 => Slot,
        19 => Store,
        20 => Ref,
        21 => Copy,
        22 => Render,
        23 => Try,
        24 => Todo,
        25 => Subtests,
        26 => CtlRead,
        27 => Unreachable,
    }
}

record! {
    /// One operation on numbers. Division, a remainder and a shift can fault.
    Arith {
        pos: Pos,
        dst: Temp,
        lhs: Temp,
        /// `NONE` for a unary operator.
        rhs: Temp,
        op: ArithOp,
        dom: Domain,
        /// Present exactly when `dom` is Int.
        over: Option<Overflow>,
    }
}

codes! {
    /// `And` to `Shr` are of Ints alone. `Shr` keeps the sign.
    ArithOp {
        Add = 1,
        Sub = 2,
        Mul = 3,
        Div = 4,
        /// `remainder`, a function in Nomi.
        Rem = 5,
        Neg = 6,
        And = 7,
        Or = 8,
        Xor = 9,
        Not = 10,
        Shl = 11,
        Shr = 12,
    }
}

codes! {
    /// Which numbers, since each kind has its own arithmetic.
    Domain {
        Int = 1,
        Float = 2,
        Decimal = 3,
    }
}

codes! {
    /// What an Int operation answers past 64 bits.
    Overflow {
        /// The exact answer, at any size: what an operator gives.
        Exact = 1,
        /// The exact answer's low 64 bits.
        Wraps = 2,
    }
}

record! {
    /// Runs a function with the values of `args`, which the compiler has put in
    /// the order of the parameters, with the defaults among them.
    Call {
        pos: Pos,
        dst: Temp,
        form: CalleeForm,
        callee: Option<SymbolId>,
        /// The function value an indirect call runs.
        func: Temp,
        /// The argument a dispatched call selects its impl by, else -1. A
        /// dispatched call with -1 is one that no value chooses the impl of. It
        /// is only in an image made for the effect walk.
        key_at: i64,
        args: List<Temp>,
        /// Its answer is the function's own, so the frame can go.
        tail: bool,
        /// The callee's body is the host's.
        crosses: bool,
    }
}

codes! {
    /// A call through a type parameter's bound is a dispatched call that no
    /// value chooses the impl of.
    CalleeForm {
        /// One declaration, which the compiler found.
        Direct = 1,
        /// An interface's function, whose impl a value chooses as the program
        /// runs.
        Dispatched = 2,
        /// A function value.
        Indirect = 3,
    }
}

record! {
    /// Joins Strings in order.
    Concat {
        pos: Pos,
        dst: Temp,
        parts: List<Temp>,
    }
}

/// Registers `call` to run when its scope ends, or at any exit from the
/// function before that. Its operands are read here, its answer is dropped, and
/// of several the last registered runs first.
#[derive(Clone, Debug, PartialEq)]
pub struct Defer {
    pub pos: Pos,
    /// Unique within the function.
    pub id: i64,
    /// The call runs only on an error exit: a fault, or a return of an `Err` or
    /// a `None`.
    pub on_error: bool,
    pub call: Call,
}

const DEFER_CALL: u8 = 1;
const DEFER_ON_ERROR: u8 = 2;

impl Wire for Defer {
    fn read(r: &mut Reader) -> Result<Self> {
        let pos = Wire::read(r)?;
        let id = Wire::read(r)?;
        let at = r.at();
        let on_error = match r.byte()? {
            DEFER_CALL => false,
            flags if flags == DEFER_CALL | DEFER_ON_ERROR => true,
            flags => return r.error(at, format!("Defer flags {flags}")),
        };
        Ok(Defer {
            pos,
            id,
            on_error,
            call: Wire::read(r)?,
        })
    }

    fn write(&self, w: &mut Writer) {
        self.pos.write(w);
        self.id.write(w);
        w.out
            .push(DEFER_CALL | if self.on_error { DEFER_ON_ERROR } else { 0 });
        self.call.write(w);
    }
}

record! {
    /// The end of the scope of the `Defer` with this `id`, when the code comes
    /// to it: runs its call. One for an error alone is dropped unless `val` is
    /// an `Err` or a `None`.
    RunDefer {
        pos: Pos,
        id: i64,
        /// What the function, or a callback that runs in it, returns as the
        /// scope ends. [`Temp::NONE`] when it does not return there.
        val: Temp,
    }
}

record! {
    /// Makes a closure. A capture is the value that a temporary has now, so
    /// nothing that runs later changes one.
    FuncValue {
        pos: Pos,
        dst: Temp,
        body: FuncId,
        /// The first capture is the closure itself, which `captures` does
        /// not hold.
        self_capture: bool,
        /// It keeps the app fields in force where it is made.
        keeps: bool,
        /// The body's trailing parameters.
        captures: List<Temp>,
    }
}

record! {
    /// Judges a subject. A failed one ends the test, and the report has the
    /// rows that `Record`s before it kept.
    Assert {
        pos: Pos,
        /// Written by `check` alone.
        dst: Temp,
        subj: Temp,
        kw: AssertKeyword,
        /// The assertion, as the source has it.
        text: StrId,
        /// The failure edge of `assert pattern = value`: it always fails.
        mismatch: bool,
        /// What `Assertable.failure` answered for the subject, or `NONE`.
        answer: Temp,
        binding: Option<AssertBinding>,
    }
}

codes! {
    /// What the subject is held to.
    AssertKeyword {
        Assert = 1,
        /// Holds when the subject does not.
        Refute = 2,
        /// `check`, which answers a `Result` and ends nothing.
        Check = 3,
    }
}

record! {
    /// The report's "defined as:" block.
    AssertBinding {
        name: StrId,
        expr: StrId,
        val: Temp,
        stages: List<AssertStage>,
    }
}

record! {
    /// A pipeline up to one of its stages, and what that came to.
    AssertStage {
        text: StrId,
        val: Temp,
    }
}

record! {
    /// A row of an assertion's report.
    Record {
        pos: Pos,
        val: Temp,
        kind: RecordKind,
        text: StrId,
        /// Leave the row out when its value reads as its text.
        suppress: bool,
        /// The assertion's text around a `"""` literal operand.
        before: StrId,
        after: StrId,
    }
}

codes! {
    /// Which block of the report the row is in.
    RecordKind {
        /// A part of the assertion.
        Operand = 1,
        /// A pipeline up to one of its stages.
        Stage = 2,
    }
}

record! {
    /// A function of `Iter`, which the engine runs itself. Its source, if it
    /// has one, is the first of `args`.
    Iter {
        pos: Pos,
        dst: Temp,
        op: IterOp,
        over: IterDomain,
        /// The callback answers a control signal (`Ctl`) with its value.
        sig: bool,
        args: List<Temp>,
    }
}

codes! {
    /// `From` to `Graphemes` make a sequence. `Map` to `Zip`, `Scan` and
    /// `Windows` take one and answer another, and run nothing yet. The rest
    /// take values from one.
    IterOp {
        /// A collection seen as a sequence.
        View = 1,
        From = 2,
        Repeat = 3,
        Iterate = 4,
        Graphemes = 5,
        Map = 6,
        Filter = 7,
        Take = 8,
        TakeWhile = 9,
        DropWhile = 10,
        Drop = 11,
        WithIndex = 12,
        Cycle = 13,
        Concat = 14,
        Chunks = 15,
        ChunkBy = 16,
        FlatMap = 17,
        /// `flat_map` whose callback answers a List.
        FlatMapList = 18,
        Zip = 19,
        ToList = 20,
        Count = 21,
        KnownCount = 22,
        Empty = 23,
        First = 24,
        Last = 25,
        Get = 26,
        Each = 27,
        Any = 28,
        All = 29,
        Find = 30,
        Reduce = 31,
        EachWhile = 32,
        ToSet = 33,
        ToVector = 34,
        ToMap = 35,
        GroupBy = 36,
        Reverse = 37,
        Join = 38,
        Partition = 39,
        SortWith = 40,
        SortBy = 41,
        Scan = 42,
        MapReduce = 43,
        Infinite = 44,
        Sort = 45,
        Windows = 46,
    }
}

/// What an [`IterOp`] does with its arguments. One that is neither walked nor
/// called is a value, which may end up anywhere.
pub struct IterUse {
    /// It walks its sequences now. Without that it answers a sequence, and does
    /// so when that one is walked.
    pub runs: bool,
    /// How many of its first arguments are sequences that it walks.
    pub walks: usize,
    /// Those of its arguments that are functions that it calls.
    pub calls: std::ops::Range<usize>,
}

impl IterOp {
    pub fn uses(self) -> IterUse {
        let stage = |walks, calls| IterUse {
            runs: false,
            walks,
            calls,
        };
        let run = |calls| IterUse {
            runs: true,
            walks: 1,
            calls,
        };
        match self {
            // A view is of a collection, or a type's own walk.
            IterOp::View | IterOp::From | IterOp::Repeat | IterOp::Graphemes => stage(0, 0..0),
            IterOp::Iterate => stage(0, 1..2),
            IterOp::Take
            | IterOp::Drop
            | IterOp::WithIndex
            | IterOp::Cycle
            | IterOp::Chunks
            | IterOp::Windows => stage(1, 0..0),
            IterOp::Concat | IterOp::Zip => stage(2, 0..0),
            IterOp::Map
            | IterOp::Filter
            | IterOp::TakeWhile
            | IterOp::DropWhile
            | IterOp::ChunkBy
            | IterOp::FlatMap
            | IterOp::FlatMapList => stage(1, 1..2),
            IterOp::Scan => stage(1, 2..3),
            IterOp::ToList
            | IterOp::Count
            | IterOp::KnownCount
            | IterOp::Empty
            | IterOp::First
            | IterOp::Last
            | IterOp::Get
            | IterOp::ToSet
            | IterOp::ToVector
            | IterOp::ToMap
            | IterOp::Reverse
            | IterOp::Join
            | IterOp::Infinite => run(0..0),
            IterOp::Each
            | IterOp::EachWhile
            | IterOp::Any
            | IterOp::All
            | IterOp::Find
            | IterOp::GroupBy
            | IterOp::Partition
            | IterOp::Sort
            | IterOp::SortWith => run(1..2),
            IterOp::SortBy => run(1..3),
            IterOp::Reduce | IterOp::MapReduce => run(2..3),
        }
    }
}

codes! {
    /// What the source operand is.
    IterDomain {
        /// A constructor, which has no source.
        Nothing = 0,
        Seq = 1,
        List = 2,
        EmptyList = 3,
        Map = 4,
        Set = 5,
        Vector = 6,
        Range = 7,
        Bytes = 8,
        /// A type with the program's own `impl Iter`.
        UserImpl = 9,
        IntRange = 10,
        CodepointRange = 11,
    }
}

record! {
    /// Asks how two values stand, and answers a Bool.
    Compare {
        pos: Pos,
        dst: Temp,
        op: CompareOp,
        shape: ValShape,
        lhs: Temp,
        rhs: Temp,
        /// `lhs` is a `Comparable` impl's `Ordering`, compared by rank with
        /// `Equal`, and there is no `rhs`.
        rank: bool,
    }
}

codes! {
    CompareOp {
        Eq = 1,
        Ne = 2,
        Lt = 3,
        Le = 4,
        Gt = 5,
        Ge = 6,
    }
}

/// A value with no operands. Which fields say it is `kind`'s to know.
#[derive(Clone, Debug, PartialEq)]
pub struct Const {
    pub pos: Pos,
    pub dst: Temp,
    pub kind: ConstKind,
    /// An Int, a Byte, a Bool (0 or 1), or an embedded file's size.
    pub num: i64,
    pub flt: f64,
    /// A String, a Decimal as it was written, or an embedded file's path.
    pub text: StrId,
    /// A marker's type, or an empty List's element type when it is known.
    pub typ: Option<SymbolId>,
    /// An Int past `i64`, in base 10; "" when `num` holds the value.
    pub big: StrId,
    /// An embedded file's SHA-256, present exactly when `kind` is
    /// `Embedded`.
    pub sum: Option<StrId>,
}

codes! {
    ConstKind {
        Unit = 1,
        Bool = 2,
        Int = 3,
        Float = 4,
        Decimal = 5,
        String = 6,
        /// The value of a distinct type with no inner type.
        Marker = 7,
        EmptyList = 8,
        Byte = 9,
        Embedded = 10,
    }
}

impl Wire for Const {
    fn read(r: &mut Reader) -> Result<Self> {
        let pos = Wire::read(r)?;
        let dst = Wire::read(r)?;
        let kind = Wire::read(r)?;
        Ok(Const {
            pos,
            dst,
            kind,
            num: Wire::read(r)?,
            flt: Wire::read(r)?,
            text: Wire::read(r)?,
            typ: Wire::read(r)?,
            big: Wire::read(r)?,
            sum: match kind {
                ConstKind::Embedded => Some(Wire::read(r)?),
                _ => None,
            },
        })
    }

    fn write(&self, w: &mut Writer) {
        self.pos.write(w);
        self.dst.write(w);
        self.kind.write(w);
        self.num.write(w);
        self.flt.write(w);
        self.text.write(w);
        self.typ.write(w);
        self.big.write(w);
        if let Some(sum) = self.sum {
            sum.write(w);
        }
    }
}

record! {
    /// Names a value.
    Bind {
        pos: Pos,
        dst: Temp,
        src: Temp,
        sym: SymbolId,
    }
}

record! {
    /// Asks one question of a pattern and answers a Bool.
    Match {
        pos: Pos,
        dst: Temp,
        subj: Temp,
        /// The literal or prefix to compare with.
        arg: Temp,
        kind: MatchKind,
        /// The enum of a `Variant` test.
        sym: Option<SymbolId>,
        /// Its variant's name.
        text: StrId,
        /// The length a list or vector test asks for.
        idx: i64,
        /// The embedded type of an `embeds` variant.
        embeds: Option<SymbolId>,
    }
}

codes! {
    /// The question.
    MatchKind {
        /// Whether it equals `arg`. Two Decimals of unlike scale can be equal.
        Lit = 1,
        /// Whether it is one variant of an enum.
        Variant = 2,
        /// Whether a List has exactly `idx` elements.
        ListLen = 3,
        /// Whether a List has `idx` elements or more: a pattern with a `..`. It
        /// is never asked for none, which every list has.
        ListMin = 4,
        /// Whether a String starts with `arg`.
        StrPrefix = 5,
        /// As `ListLen`, of a Vector.
        VectorLen = 6,
        /// As `ListMin`, of a Vector.
        VectorMin = 7,
    }
}

record! {
    /// No arm of a `case` matched.
    NoMatch {
        pos: Pos,
    }
}

record! {
    /// The other Bool.
    Not {
        pos: Pos,
        dst: Temp,
        val: Temp,
    }
}

record! {
    /// Reads a part of a value. A part that not every value has, such as an
    /// element or a payload, is read only behind the `Match` that found it.
    Proj {
        pos: Pos,
        dst: Temp,
        subj: Temp,
        kind: ProjKind,
        /// The field, enum or distinct `kind` reads by.
        sym: Option<SymbolId>,
        /// The field's or variant's name.
        text: StrId,
        idx: i64,
        /// The shape of the part.
        shape: ValShape,
        /// The payload field of a struct-shaped variant, or "".
        field: StrId,
        embeds: Option<SymbolId>,
        /// How many elements a slice leaves off the end.
        drop: i64,
    }
}

codes! {
    /// Which part.
    ProjKind {
        /// A declared field of a struct. `sym` is the field's own declaration.
        Field = 1,
        /// A field of an anonymous struct, by its name.
        RecordField = 2,
        /// A tuple's component.
        Slot = 3,
        /// A payload of a variant already known.
        Payload = 4,
        /// A field every variant of an enum has.
        EnumField = 5,
        /// A distinct's inner value.
        Inner = 6,
        /// A List's element.
        Elem = 7,
        /// A List from `idx` on, or its last `-idx` elements.
        Suffix = 8,
        /// A String from byte `idx` on.
        StrSuffix = 9,
        /// A Vector's element, from the end when `idx` is negative.
        VectorElem = 10,
        /// A Vector from `idx` on, without its last `drop` elements. It shares
        /// the whole one's elements.
        VectorSlice = 11,
        /// The same of a List, whose cells are made again.
        ListSlice = 12,
    }
}

record! {
    /// Builds a value.
    Make {
        pos: Pos,
        dst: Temp,
        kind: MakeKind,
        typ: Option<SymbolId>,
        /// The variant's name.
        text: StrId,
        /// The fields' names, parallel to `ops` (after its base, for an
        /// `Update`).
        names: List<StrId>,
        /// A `Map`'s alternate key and value.
        ops: List<Temp>,
        /// The List a `List` is built on, or `NONE`.
        tail: Temp,
        /// A `Range` holds its end.
        incl: bool,
        embeds: Option<SymbolId>,
    }
}

codes! {
    /// What is built.
    MakeKind {
        /// The fields are in the order of the declaration.
        Struct = 1,
        Record = 2,
        Variant = 3,
        Distinct = 4,
        Tuple = 5,
        /// The elements, on `tail`.
        List = 6,
        Set = 7,
        Vector = 8,
        /// In the order of the source, in which they were computed.
        Map = 9,
        /// Either operand may be `NONE`.
        Range = 10,
        /// A copy of `ops[0]` with the named fields replaced.
        Update = 11,
        /// A value boxed with the type its impls are recorded under.
        Existential = 12,
    }
}

record! {
    /// Declares a temporary that more than one block writes. Nothing reads it
    /// before one has.
    Slot {
        pos: Pos,
        slot: Temp,
        ty: TypeId,
    }
}

record! {
    /// Changes the app fields in force.
    Store {
        pos: Pos,
        kind: StoreKind,
        sym: SymbolId,
        src: Temp,
    }
}

codes! {
    StoreKind {
        /// Gives one field a value, for the rest of the block.
        AppField = 0,
        /// Restores the app fields a `RefKind::Scope` read.
        Scope = 1,
    }
}

record! {
    /// Reads what a declaration names.
    Ref {
        pos: Pos,
        dst: Temp,
        kind: RefKind,
        sym: SymbolId,
        /// A function value that keeps the app fields in force here.
        keeps: bool,
    }
}

codes! {
    RefKind {
        /// A parameter.
        Local = 1,
        /// A `once`, which the first read of it computes.
        Once = 2,
        /// A field of the application, as it is in force here.
        AppField = 3,
        /// A function as a value.
        Func = 4,
        /// A type as a value.
        TypeWitness = 5,
        /// The app fields in force, for a `StoreKind::Scope` to restore.
        Scope = 6,
    }
}

record! {
    /// Gives one temporary what another has, as each arm of an `if` gives its
    /// value to the temporary of the whole.
    Copy {
        pos: Pos,
        dst: Temp,
        src: Temp,
    }
}

record! {
    /// Renders a value as a String.
    Render {
        pos: Pos,
        dst: Temp,
        src: Temp,
        kind: RenderKind,
        /// The operand is a `Display` interface value, whose own type
        /// selects the impl.
        erased: bool,
        /// The impls of the nominal values nested in the operand.
        impls: List<PartImpl>,
    }
}

codes! {
    RenderKind {
        /// An assertion report's row.
        Row = 1,
        /// `${...}`, `io.print` and `Display.to_string`. A String reads as
        /// itself.
        Display = 2,
        /// `Debug.inspect`, `dbg` and `io.inspect`.
        Debug = 3,
    }
}

record! {
    /// The impl that renders each part of one type. Where a part stands says
    /// its type first, since a value of an `embeds` enum is the embedded one.
    PartImpl {
        ty: StrId,
        /// The instance of a generic type, or "".
        inst: StrId,
        func: SymbolId,
    }
}

record! {
    /// Goes on when `src` is an `Ok` or a `Some`. Else the function returns it,
    /// or the test fails of it, with `text` in the report.
    Try {
        pos: Pos,
        src: Temp,
        text: StrId,
    }
}

record! {
    /// A `todo` that is reached: always a fault. `dst` has the type its place
    /// asks for and is never written.
    Todo {
        pos: Pos,
        dst: Temp,
        reason: StrId,
    }
}

record! {
    /// Runs the rows of a `subtests` table: `row` with each. A failed assertion
    /// ends its row alone, and the failed rows are one failure after the last.
    Subtests {
        pos: Pos,
        rows: Temp,
        row: Temp,
        text: StrId,
        /// The function that names a row, or `NONE`.
        name: Temp,
        name_line: u32,
        name_text: StrId,
    }
}

record! {
    /// Reads a part of a signaling callback's answer.
    CtlRead {
        pos: Pos,
        dst: Temp,
        src: Temp,
        part: CtlPart,
    }
}

codes! {
    CtlPart {
        /// The `Ctl`, as an Int.
        Code = 1,
        Value = 2,
    }
}

record! {
    /// An `unreachable` that is reached: always a fault, with a `dst` as
    /// `Todo`'s.
    Unreachable {
        pos: Pos,
        dst: Temp,
        reason: StrId,
    }
}
