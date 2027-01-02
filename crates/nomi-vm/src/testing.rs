//! Small programs for tests, built as the graph the compiler would make.

use nomi_image::*;
use nomi_rt::{Halt, Shared, Value, OPTION};

use crate::drive::Drive;
use crate::frame::{Ready, Stack};
use crate::intrinsics::BLOCK_END;
use crate::link::{Code, Link, Operand};
use crate::machine::Stopped;
use crate::output::Output;
use crate::parts::Projection;
use crate::program::Program;
use crate::schedule::{Clock, MainLine, Stop};
use crate::task::{Due, Own, Run, Task, Who};
use crate::world::{locked, Host, World};

/// What a program printed, which is text.
pub(crate) fn utf8(octets: Vec<u8>) -> String {
    String::from_utf8(octets).unwrap()
}

/// A program of one module, whose functions are declared before any body
/// names them.
pub(crate) struct Build {
    image: Image,
    module: Module,
}

impl Build {
    pub(crate) fn new() -> Build {
        Build {
            image: Image {
                strings: vec![Box::default()],
                symbols: Vec::new(),
                tables: 0,
                val_types: ValType::shared(),
                types: Vec::new(),
                funcs: Vec::new(),
                modules: Vec::new(),
                entry: Some(ModuleId(0)),
                host_keys: Vec::new(),
                has_main: true,
                root: StrId(0),
                exports: Vec::new(),
                host_fns: Vec::new(),
                locales: StrId(0),
                files: Vec::new(),
            },
            module: Module {
                name: StrId(0),
                funcs: List::NIL,
                cells: List::NIL,
                tests: List::NIL,
                boot: None,
                main_failure: None,
                main_exit: false,
                boot_decl: BootDecl {
                    boot: None,
                    render: None,
                    exit: false,
                },
                test_boots: List::NIL,
                impls: List::NIL,
                unretained_impls: List::NIL,
                displays: List::NIL,
                row_debugs: List::NIL,
                equates: List::NIL,
                hashes: List::NIL,
            },
        }
    }

    fn str(&mut self, text: &str) -> StrId {
        let strings = &mut self.image.strings;
        let at = strings.iter().position(|s| **s == *text.as_bytes());
        StrId(at.unwrap_or_else(|| {
            strings.push(text.as_bytes().into());
            strings.len() - 1
        }) as u32)
    }

    pub(crate) fn symbol(&mut self, name: &str) -> SymbolId {
        let name = self.str(name);
        let symbols = &mut self.image.symbols;
        symbols.push(Symbol {
            name,
            link: StrId(0),
            imp: None,
        });
        SymbolId(symbols.len() as u32 - 1)
    }

    /// A function of the impl of `interface` for `ty`.
    pub(crate) fn method(&mut self, ty: &str, interface: &str, name: &str) -> SymbolId {
        let imp = ImplFunc {
            ty: self.str(ty),
            interface: self.str(interface),
            func: self.str(name),
        };
        let sym = self.symbol(name);
        self.image.symbols[sym.0 as usize].imp = Some(imp);
        sym
    }

    /// Defines the function `sym` names. Its parameters are the first
    /// temporaries, and it stands in the standard library when `stdlib` is
    /// set.
    pub(crate) fn func(
        &mut self,
        sym: SymbolId,
        params: u32,
        stdlib: bool,
        body: impl FnOnce(&mut Body<'_>),
    ) -> FuncId {
        let mut writer = Body {
            build: self,
            stdlib,
            line: 1,
            next: params,
            blocks: vec![(Vec::new(), None)],
            at: 0,
            defs: Vec::new(),
            marks: Vec::new(),
            vars: Vec::new(),
        };
        body(&mut writer);
        let (marks, vars) = (
            std::mem::take(&mut writer.marks),
            std::mem::take(&mut writer.vars),
        );
        let (pos, next) = (writer.pos(), Temp(writer.next));
        let mut defs = vec![None; next.0 as usize + 1];
        for (temp, block, index) in std::mem::take(&mut writer.defs) {
            let before: usize = writer.blocks[..block].iter().map(|b| b.0.len()).sum();
            defs[temp.0 as usize] = Some(InstrId((before + index) as u32));
        }
        let blocks: Vec<Block> = std::mem::take(&mut writer.blocks)
            .into_iter()
            .enumerate()
            .map(|(at, (instrs, term))| Block {
                pos,
                label: StrId(0),
                fault: None,
                instrs: instrs.into(),
                term,
                stmts: marks
                    .iter()
                    .filter(|(block, _)| *block == at)
                    .map(|(_, mark)| mark.clone())
                    .collect::<Vec<_>>()
                    .into(),
            })
            .collect();
        let params: Vec<Param> = (1..=params)
            .map(|temp| Param {
                sym,
                temp: Temp(temp),
                shape: ValShape::Unknown,
            })
            .collect();
        let name = self.image[sym].name;
        self.image.funcs.push(Func {
            pos,
            label: name,
            name,
            sym: Some(sym),
            next,
            params: params.into(),
            types: vec![None; next.0 as usize + 1].into(),
            blocks: blocks.into(),
            regions: List::NIL,
            defs: defs.into(),
            vars: vars.into(),
            pipes: List::NIL,
        });
        let id = FuncId(self.image.funcs.len() as u32 - 1);
        push(&mut self.module.funcs, id);
        id
    }

    /// Makes regions of `home` of these functions, which the `Iter` that ends
    /// its block `at` calls.
    pub(crate) fn inline(&mut self, home: FuncId, at: BlockId, bodies: &[FuncId]) {
        let func = self.image[home].clone();
        let instrs = func.blocks.iter().flat_map(|block| block.instrs.iter());
        let values = instrs.filter_map(|instr| match instr {
            Instr::FuncValue(value) if bodies.contains(&value.body) => Some(Taken {
                at,
                value: value.clone(),
                pair: None,
            }),
            _ => None,
        });
        let calls: Vec<_> = values.collect();
        assert_eq!(calls.len(), bodies.len());
        let (func, _) = self.image.inline(func, &calls).unwrap();
        self.image.funcs[home.0 as usize] = func;
    }

    pub(crate) fn symbol_of(&self, func: FuncId) -> SymbolId {
        self.image[func].sym.unwrap()
    }

    /// Gives a temporary of `func` the type Unit.
    pub(crate) fn unit_typed(&mut self, func: FuncId, temp: Temp) {
        let types = &self.image.val_types;
        let unit = types.iter().position(|t| t.kind == ValKind::Unit).unwrap();
        self.typed(func, temp, unit);
    }

    /// Gives a temporary of `func` the struct type `ty`, whose fields are
    /// these.
    pub(crate) fn struct_typed(&mut self, func: FuncId, temp: Temp, ty: SymbolId, fields: &[&str]) {
        let any = ValTypeId(0);
        let field = |name: &&str| Field {
            name: self.str(name),
            ty: any,
        };
        let fields: Vec<Field> = fields.iter().map(field).collect();
        let types = &mut self.image.val_types;
        types.push(ValType {
            kind: ValKind::Struct,
            sym: Some(ty),
            elems: List::NIL,
            names: List::NIL,
            result: None,
            spread: false,
            layout: Some(Layout {
                fields: fields.into(),
                variants: List::NIL,
            }),
        });
        let declared = types.len() - 1;
        self.typed(func, temp, declared);
    }

    fn typed(&mut self, func: FuncId, temp: Temp, ty: usize) {
        let func = &mut self.image.funcs[func.0 as usize];
        let mut of = func.types.to_vec();
        of[temp.0 as usize] = Some(ValTypeId(ty as u32));
        func.types = of.into();
    }

    /// Declares the module-level binding `sym`, which `initializer`
    /// computes.
    pub(crate) fn once(&mut self, sym: SymbolId, initializer: FuncId) {
        let name = self.image[sym].name;
        self.image.types.push(Type {
            owner: None,
            name,
            form: TypeForm::Concrete,
            val: None,
            embeds: List::NIL,
            conforms: List::NIL,
        });
        let ty = TypeId(self.image.types.len() as u32 - 1);
        let initializer = Some(initializer);
        push(
            &mut self.module.cells,
            Cell {
                sym,
                ty,
                initializer,
            },
        );
    }

    /// Declares `func` as the `Equatable` impl of `ty`.
    pub(crate) fn equates(&mut self, ty: SymbolId, func: SymbolId) {
        push(&mut self.module.equates, DisplayImpl { ty, func });
    }

    /// Declares `func` as the `Hashable` impl of `ty`.
    pub(crate) fn hashes(&mut self, ty: SymbolId, func: SymbolId) {
        push(&mut self.module.hashes, DisplayImpl { ty, func });
    }

    /// Declares `func` as the hand-written `Debug` impl of `ty`.
    pub(crate) fn debugs(&mut self, ty: SymbolId, func: SymbolId) {
        push(&mut self.module.row_debugs, DisplayImpl { ty, func });
    }

    /// Declares a test of the function `sym`. `boot` is its group's, and the
    /// function that answers what the boot is given.
    pub(crate) fn test(&mut self, name: &str, sym: SymbolId, boot: Option<[SymbolId; 2]>) {
        let funcs = &self.image.funcs;
        let func = funcs.iter().position(|f| f.sym == Some(sym)).unwrap();
        let group = TestGroup {
            boot: boot.map(|[boot, _]| boot),
            startup: boot.map(|[_, startup]| startup),
            virtual_clock: false,
            boot_line: 2,
            boot_text: self.str("start()"),
        };
        let test = TestCase {
            name: self.str(name),
            func: FuncId(func as u32),
            group,
        };
        push(&mut self.module.tests, test);
        if let Some([boot, _]) = boot {
            push(&mut self.module.test_boots, boot);
        }
    }

    /// Declares `func` as the program's boot.
    pub(crate) fn boot(&mut self, func: SymbolId) {
        self.module.boot = Some(func);
        self.module.boot_decl.boot = Some(func);
    }

    /// Runs what `body` writes, and answers what it printed. A failure's
    /// text is the last line.
    pub(crate) fn printed(mut self, body: impl FnOnce(&mut Body<'_>)) -> String {
        let start = self.symbol("start");
        let start = self.func(start, 0, false, |f| {
            body(f);
            f.unit();
        });
        let program = self.program();
        let mut calls = Calls::new(&program, 100_000);
        let end = calls.call(start, Vec::new());
        let mut out = calls.printed();
        match end {
            Ok(_) => {}
            Err(Stop::Halt(Halt::Fault(fault))) => out.push_str(&fault.to_string()),
            Err(stop) => panic!("{stop:?} after {out}"),
        }
        out
    }

    pub(crate) fn program(mut self) -> Shared<Program> {
        self.image.modules.push(self.module);
        Shared::new(Program::new(self.image).unwrap())
    }
}

/// Calls that the main line of one run makes, by a virtual clock.
pub(crate) struct Calls {
    world: Shared<World>,
    kept: Shared<std::sync::Mutex<Output>>,
    own: Own,
}

impl Calls {
    pub(crate) fn new(program: &Shared<Program>, steps: u64) -> Calls {
        let (kept, sink) = Output::kept();
        let host = Host {
            output: Some(sink),
            ..Host::default()
        };
        let world = World::new(program.clone(), steps, Clock::Virtual.into(), host);
        Calls {
            world: Shared::new(world),
            kept,
            own: Own::default(),
        }
    }

    /// Runs a function to its answer.
    pub(crate) fn call(&mut self, func: FuncId, args: Vec<Value>) -> Result<Value, Stop> {
        let mut line = MainLine::new(self.world.clone());
        line.own = std::mem::take(&mut self.own);
        let call = Ready::Nomi(func.into(), args);
        let script = async move { (line.finish(call).await, line.own) };
        let drive = Drive::start(self.world.clone(), script);
        drive.finish(1);
        let (answer, own) = drive.take().unwrap();
        self.own = own;
        answer
    }

    /// What was printed to standard output since the last time.
    pub(crate) fn printed(&self) -> String {
        utf8(std::mem::take(&mut locked(&self.kept).stdout))
    }
}

/// Runs `func` a step at a time, and shows `look` the run between them, and
/// once more when it is over.
pub(crate) fn stepped(
    program: &Shared<Program>,
    func: FuncId,
    args: Vec<Value>,
    mut look: impl FnMut(&mut Run),
) -> Result<Value, Halt> {
    let world = World::new(program.clone(), 0, Clock::Virtual.into(), Host::default());
    let mut run = Run {
        era: 0,
        task: Shared::new(Task::new(0, Who::Main, Shared::default())),
        member_of: None,
        stack: Stack::default(),
        own: Own::default(),
        due: Due::Start(Ready::Nomi(func.into(), args)),
        turn: 0,
    };
    loop {
        let stopped = run.slice(&world, 1).0;
        look(&mut run);
        match stopped {
            Stopped::Ended(answer) => return answer,
            Stopped::Quota(due) => run.due = due,
            Stopped::Parked(_) | Stopped::Halted(_) => panic!("it waits"),
        }
    }
}

/// The operands of each step of a function's linked code and of the end of
/// each block, a block to a line. `c` is a constant, a number a cell, and a
/// number with `!` the last read of the cell, and `1.Field` a part of what is
/// in the cell 1. `takes` before a number is a
/// field that the step takes out of the record in the cell. The cell that a
/// step writes comes after what it reads.
pub(crate) fn operands(program: &Program, func: FuncId) -> Vec<String> {
    let mut code = Code::link(program, func).unwrap();
    let fields = code.fields;
    let blocks = code.blocks.iter_mut().map(|block| {
        let mut line = Vec::new();
        let see = |line: &mut Vec<String>, temp: &Temp| line.push(shown(&fields, *temp));
        for step in &mut block.steps {
            if let Link::Proj(_, true) = step.link {
                line.push("takes".to_owned());
            }
            step.link.operands(&mut |temp| see(&mut line, temp));
            if step.dst != Temp::NONE {
                see(&mut line, &step.dst);
            }
        }
        block.exit.operands(&mut |temp| see(&mut line, temp));
        line.join(" ")
    });
    blocks.collect()
}

fn shown(fields: &[Projection], operand: Temp) -> String {
    match Operand::of(operand) {
        Operand::Constant(_) => "c".to_owned(),
        Operand::Cell(at) => at.to_string(),
        Operand::Last(at) => format!("{at}!"),
        Operand::Field(at) => {
            let Proj { subj, kind, .. } = fields[at].proj;
            format!("{}.{kind:?}", shown(fields, subj))
        }
    }
}

fn direct(pos: Pos, dst: Temp, callee: SymbolId, args: &[Temp]) -> Call {
    Call {
        pos,
        dst,
        form: CalleeForm::Direct,
        callee: Some(callee),
        func: Temp::NONE,
        key_at: -1,
        args: args.to_vec().into(),
        tail: false,
        crosses: false,
    }
}

fn push<T: Clone>(list: &mut List<T>, item: T) {
    let mut items = list.to_vec();
    items.push(item);
    *list = items.into();
}

/// Writes one function's blocks, in order from the entry.
pub(crate) struct Body<'a> {
    build: &'a mut Build,
    stdlib: bool,
    /// The line of what is written next.
    pub(crate) line: i32,
    next: u32,
    blocks: Vec<(Vec<Instr>, Option<Term>)>,
    /// The block being written.
    at: usize,
    /// Where each temporary is written: a block, and a place in it.
    defs: Vec<(Temp, usize, usize)>,
    /// The statements, each with its block.
    marks: Vec<(usize, StmtMark)>,
    vars: Vec<Var>,
}

impl Body<'_> {
    fn pos(&self) -> Pos {
        Pos {
            line: self.line,
            stdlib: self.stdlib,
            ..Pos::default()
        }
    }

    /// Starts a statement on a line of its own.
    pub(crate) fn statement(&mut self) {
        self.line += 1;
        let mark = StmtMark {
            index: self.blocks[self.at].0.len() as u32,
            pos: self.pos(),
            kind: StmtKind::Statement,
        };
        self.marks.push((self.at, mark));
    }

    /// Names a temporary on the lines after this one.
    pub(crate) fn name(&mut self, name: &str, temp: Temp) {
        let scope = Pos {
            line: self.line + 1,
            end_line: i32::MAX,
            ..Pos::default()
        };
        self.vars.push(Var {
            name: self.build.str(name),
            temp,
            ty: StrId(0),
            scope,
            decl: Pos::default(),
        });
    }

    /// A temporary that nothing writes.
    pub(crate) fn temp(&mut self) -> Temp {
        self.next += 1;
        Temp(self.next)
    }

    fn emit(&mut self, instr: impl FnOnce(Pos, Temp) -> Instr) -> Temp {
        self.next += 1;
        let dst = Temp(self.next);
        let instr = instr(self.pos(), dst);
        self.defs.push((dst, self.at, self.blocks[self.at].0.len()));
        self.blocks[self.at].0.push(instr);
        dst
    }

    fn end(&mut self, term: Term) {
        self.blocks[self.at].1 = Some(term);
    }

    fn constant(&mut self, kind: ConstKind, num: i64, text: StrId) -> Temp {
        self.emit(|pos, dst| {
            Instr::Const(Const {
                pos,
                dst,
                kind,
                num,
                flt: 0.0,
                text,
                typ: None,
                big: StrId(0),
                sum: None,
            })
        })
    }

    pub(crate) fn int(&mut self, num: i64) -> Temp {
        self.constant(ConstKind::Int, num, StrId(0))
    }

    pub(crate) fn text(&mut self, text: &str) -> Temp {
        let text = self.build.str(text);
        self.constant(ConstKind::String, 0, text)
    }

    pub(crate) fn arith(&mut self, op: ArithOp, lhs: Temp, rhs: Temp) -> Temp {
        self.emit(|pos, dst| {
            Instr::Arith(Arith {
                pos,
                dst,
                lhs,
                rhs,
                op,
                dom: Domain::Int,
                over: Some(Overflow::Exact),
            })
        })
    }

    pub(crate) fn bool(&mut self, value: bool) -> Temp {
        self.constant(ConstKind::Bool, value.into(), StrId(0))
    }

    pub(crate) fn equal(&mut self, shape: ValShape, lhs: Temp, rhs: Temp) -> Temp {
        self.compare(CompareOp::Eq, shape, lhs, rhs)
    }

    pub(crate) fn less(&mut self, lhs: Temp, rhs: Temp) -> Temp {
        self.compare(CompareOp::Lt, ValShape::Int, lhs, rhs)
    }

    fn compare(&mut self, op: CompareOp, shape: ValShape, lhs: Temp, rhs: Temp) -> Temp {
        self.emit(|pos, dst| {
            Instr::Compare(Compare {
                pos,
                dst,
                op,
                shape,
                lhs,
                rhs,
                rank: false,
            })
        })
    }

    fn calls(&mut self, callee: SymbolId, args: &[Temp], tail: bool, crosses: bool) -> Temp {
        self.emit(|pos, dst| {
            Instr::Call(Call {
                tail,
                crosses,
                ..direct(pos, dst, callee, args)
            })
        })
    }

    /// Calls a function value.
    pub(crate) fn indirect(&mut self, func: Temp, args: &[Temp]) -> Temp {
        self.emit(|pos, dst| {
            Instr::Call(Call {
                form: CalleeForm::Indirect,
                callee: None,
                func,
                ..direct(pos, dst, SymbolId(0), args)
            })
        })
    }

    /// Registers a call that runs when the function ends.
    pub(crate) fn defer(&mut self, id: i64, on_error: bool, callee: SymbolId, args: &[Temp]) {
        self.defers(id, on_error, callee, args, false);
    }

    fn defers(&mut self, id: i64, on_error: bool, to: SymbolId, args: &[Temp], crosses: bool) {
        self.emit(|pos, _| {
            let call = Call {
                crosses,
                ..direct(pos, Temp::NONE, to, args)
            };
            Instr::Defer(Defer {
                pos,
                id,
                on_error,
                call,
            })
        });
    }

    /// Opens a `concurrent` block, which [`Body::run_defer`] ends, and answers
    /// its scope.
    pub(crate) fn block(&mut self, id: i64) -> Temp {
        let block = self.intrinsic("concurrent", &[]);
        let end = self.build.symbol(BLOCK_END);
        self.defers(id, false, end, &[block], true);
        self.intrinsic("concurrent.scope", &[block])
    }

    /// A `Duration` of so many nanoseconds.
    pub(crate) fn duration(&mut self, nanoseconds: Temp) -> Temp {
        let ty = self.build.symbol("duration.Duration");
        self.structure(ty, &["nanoseconds"], &[nanoseconds])
    }

    /// Ends the scope of the last `defer`.
    pub(crate) fn run_defer(&mut self, id: i64) {
        self.returns_as_ends(id, Temp::NONE);
    }

    /// Ends it where the function returns `val`.
    pub(crate) fn returns_as_ends(&mut self, id: i64, val: Temp) {
        self.emit(|pos, _| Instr::RunDefer(RunDefer { pos, id, val }));
    }

    /// The function `sym` as a value, with its last parameters given. The
    /// first of those is the value itself when `recursive` is set.
    pub(crate) fn function(&mut self, sym: SymbolId, recursive: bool, captures: &[Temp]) -> Temp {
        let funcs = &self.build.image.funcs;
        let body = funcs.iter().position(|f| f.sym == Some(sym)).unwrap();
        self.emit(|pos, dst| {
            Instr::FuncValue(FuncValue {
                pos,
                dst,
                body: FuncId(body as u32),
                self_capture: recursive,
                keeps: false,
                captures: captures.to_vec().into(),
            })
        })
    }

    fn reference(&mut self, kind: RefKind, sym: SymbolId, keeps: bool) -> Temp {
        self.emit(|pos, dst| {
            Instr::Ref(Ref {
                pos,
                dst,
                kind,
                sym,
                keeps,
            })
        })
    }

    /// The function `sym` as a value, which a later one may define.
    pub(crate) fn named(&mut self, sym: SymbolId) -> Temp {
        self.reference(RefKind::Func, sym, false)
    }

    /// The function `sym` as a value that keeps the app fields.
    pub(crate) fn keeping(&mut self, sym: SymbolId) -> Temp {
        self.reference(RefKind::Func, sym, true)
    }

    pub(crate) fn app_field(&mut self, name: &str) -> Temp {
        let sym = self.build.symbol(name);
        self.reference(RefKind::AppField, sym, false)
    }

    /// The app fields in force, for [`Body::restore`].
    pub(crate) fn saved(&mut self) -> Temp {
        self.reference(RefKind::Scope, SymbolId(0), false)
    }

    pub(crate) fn restore(&mut self, src: Temp) {
        self.store(StoreKind::Scope, SymbolId(0), src);
    }

    /// Replaces an app field for the rest of the function.
    pub(crate) fn replace(&mut self, name: &str, src: Temp) {
        let sym = self.build.symbol(name);
        self.store(StoreKind::AppField, sym, src);
    }

    fn store(&mut self, kind: StoreKind, sym: SymbolId, src: Temp) {
        self.emit(|pos, _| {
            Instr::Store(Store {
                pos,
                kind,
                sym,
                src,
            })
        });
    }

    pub(crate) fn iter(&mut self, op: IterOp, over: IterDomain, args: &[Temp]) -> Temp {
        self.iteration(op, over, false, args)
    }

    /// An operation over a sequence whose function can answer with a
    /// control signal.
    pub(crate) fn signaled(&mut self, op: IterOp, args: &[Temp]) -> Temp {
        self.iteration(op, IterDomain::Seq, true, args)
    }

    fn iteration(&mut self, op: IterOp, over: IterDomain, sig: bool, args: &[Temp]) -> Temp {
        self.emit(|pos, dst| {
            Instr::Iter(Iter {
                pos,
                dst,
                op,
                over,
                sig,
                args: args.to_vec().into(),
            })
        })
    }

    /// One part of a callback's answer.
    pub(crate) fn part(&mut self, src: Temp, part: CtlPart) -> Temp {
        self.emit(|pos, dst| {
            Instr::CtlRead(CtlRead {
                pos,
                dst,
                src,
                part,
            })
        })
    }

    pub(crate) fn call(&mut self, callee: SymbolId, args: &[Temp]) -> Temp {
        self.calls(callee, args, false, false)
    }

    /// Calls a function the engine answers itself.
    pub(crate) fn intrinsic(&mut self, name: &str, args: &[Temp]) -> Temp {
        let callee = self.build.symbol(name);
        self.calls(callee, args, false, true)
    }

    /// Returns a call's answer, made in tail position.
    pub(crate) fn tail(&mut self, callee: SymbolId, args: &[Temp]) {
        let answer = self.calls(callee, args, true, false);
        self.ret(answer);
    }

    pub(crate) fn once(&mut self, sym: SymbolId) -> Temp {
        self.reference(RefKind::Once, sym, false)
    }

    fn make(
        &mut self,
        kind: MakeKind,
        typ: Option<SymbolId>,
        names: &[&str],
        ops: &[Temp],
    ) -> Temp {
        let names: Vec<StrId> = names.iter().map(|n| self.build.str(n)).collect();
        self.emit(|pos, dst| {
            Instr::Make(Make {
                pos,
                dst,
                kind,
                typ,
                text: StrId(0),
                names: names.into(),
                ops: ops.to_vec().into(),
                tail: Temp::NONE,
                incl: false,
                embeds: None,
            })
        })
    }

    pub(crate) fn structure(&mut self, ty: SymbolId, names: &[&str], ops: &[Temp]) -> Temp {
        self.make(MakeKind::Struct, Some(ty), names, ops)
    }

    /// The record `base` with these fields replaced.
    pub(crate) fn update(&mut self, base: Temp, names: &[&str], values: &[Temp]) -> Temp {
        self.make(MakeKind::Update, None, names, &[&[base], values].concat())
    }

    pub(crate) fn list(&mut self, ops: &[Temp]) -> Temp {
        self.make(MakeKind::List, None, &[], ops)
    }

    /// A Vector, Set or Range of the operands, or a Map of them as a key and
    /// its value in turn.
    pub(crate) fn collection(&mut self, kind: MakeKind, ops: &[Temp]) -> Temp {
        self.make(kind, None, &[], ops)
    }

    pub(crate) fn range(&mut self, start: Temp, stop: Temp, inclusive: bool) -> Temp {
        let range = self.collection(MakeKind::Range, &[start, stop]);
        if let Some(Instr::Make(make)) = self.blocks[self.at].0.last_mut() {
            make.incl = inclusive;
        }
        range
    }

    /// A row of the next assertion's report.
    pub(crate) fn observe(&mut self, val: Temp, text: &str) {
        let end = self.line;
        self.record(RecordKind::Operand, val, text, end, ["", ""]);
    }

    /// The row of a `\"\"\"` literal that ends on the line `end`, with the
    /// assertion's text around it.
    pub(crate) fn observe_block(&mut self, val: Temp, text: &str, end: i32, around: [&str; 2]) {
        self.record(RecordKind::Operand, val, text, end, around);
    }

    /// A stage of the next `check`'s pipe.
    pub(crate) fn stage(&mut self, val: Temp, text: &str) {
        let end = self.line;
        self.record(RecordKind::Stage, val, text, end, ["", ""]);
    }

    fn record(&mut self, kind: RecordKind, val: Temp, text: &str, end: i32, around: [&str; 2]) {
        let text = self.build.str(text);
        let [before, after] = around.map(|part| self.build.str(part));
        self.emit(|pos, _| {
            Instr::Record(Record {
                pos: Pos {
                    end_line: end,
                    ..pos
                },
                val,
                kind,
                text,
                suppress: true,
                before,
                after,
            })
        });
    }

    /// Judges a subject. [`Body::adjust`] says more of the assertion.
    pub(crate) fn assert(&mut self, kw: AssertKeyword, subj: Temp, text: &str) -> Temp {
        let text = self.build.str(text);
        self.emit(|pos, dst| {
            Instr::Assert(Assert {
                pos,
                dst,
                subj,
                kw,
                text,
                mismatch: false,
                answer: Temp::NONE,
                binding: None,
            })
        })
    }

    /// Changes the assertion written last.
    pub(crate) fn adjust(&mut self, change: impl FnOnce(&mut Assert)) {
        match self.blocks[self.at].0.last_mut() {
            Some(Instr::Assert(assert)) => change(assert),
            other => panic!("{other:?} is no assertion"),
        }
    }

    /// Where the name `name` was defined, for [`Body::adjust`].
    pub(crate) fn binding(&mut self, name: &str, expr: &str, val: Temp) -> AssertBinding {
        AssertBinding {
            name: self.build.str(name),
            expr: self.build.str(expr),
            val,
            stages: List::NIL,
        }
    }

    /// Runs the function `row` on each element of a sequence, under what
    /// `name` answers for it.
    pub(crate) fn subtests(&mut self, rows: Temp, row: Temp, name: Option<Temp>) {
        let text = self.build.str("rows");
        let name_text = self.build.str("name(row)");
        self.emit(|pos, _| {
            Instr::Subtests(Subtests {
                pos,
                rows,
                row,
                text,
                name: name.unwrap_or(Temp::NONE),
                name_line: pos.line as u32,
                name_text,
            })
        });
    }

    /// Returns a None or an Err, and goes on after a Some or an Ok.
    pub(crate) fn attempt(&mut self, src: Temp, text: &str) {
        let text = self.build.str(text);
        self.emit(|pos, _| Instr::Try(Try { pos, src, text }));
    }

    /// The Some of the value there is.
    pub(crate) fn option(&mut self, value: Option<Temp>) -> Temp {
        let one = self.list(value.as_slice());
        self.intrinsic("List.first", &[one])
    }

    pub(crate) fn err(&mut self, value: Temp) -> Temp {
        let none = self.option(None);
        self.intrinsic("Option.to_result", &[none, value])
    }

    /// The `Ok` of a value, by way of the `Some` of it.
    pub(crate) fn ok(&mut self, value: Temp) -> Temp {
        let some = self.option(Some(value));
        self.intrinsic("Option.to_result", &[some, value])
    }

    pub(crate) fn field(&mut self, subj: Temp, name: &str) -> Temp {
        self.proj(ProjKind::Field, subj, name, 0)
    }

    /// The element of a List at `idx`.
    pub(crate) fn elem(&mut self, subj: Temp, idx: i64) -> Temp {
        self.proj(ProjKind::Elem, subj, "", idx)
    }

    pub(crate) fn proj(&mut self, kind: ProjKind, subj: Temp, name: &str, idx: i64) -> Temp {
        let text = self.build.str(name);
        self.emit(|pos, dst| {
            Instr::Proj(Proj {
                pos,
                dst,
                subj,
                kind,
                sym: None,
                text,
                idx,
                shape: ValShape::Unknown,
                field: StrId(0),
                embeds: None,
                drop: 0,
            })
        })
    }

    /// Whether an Option is a Some.
    pub(crate) fn is_some(&mut self, subj: Temp) -> Temp {
        let (sym, text) = (Some(self.build.symbol(OPTION)), self.build.str("Some"));
        self.emit(|pos, dst| {
            Instr::Match(Match {
                pos,
                dst,
                subj,
                arg: Temp::NONE,
                kind: MatchKind::Variant,
                sym,
                text,
                idx: 0,
                embeds: None,
            })
        })
    }

    /// The Display of a value, where `impls` are its parts' own.
    pub(crate) fn display(&mut self, src: Temp, impls: &[(&str, SymbolId)]) -> Temp {
        let impls: Vec<PartImpl> = impls
            .iter()
            .map(|&(ty, func)| PartImpl {
                ty: self.build.str(ty),
                inst: StrId(0),
                func,
            })
            .collect();
        self.emit(|pos, dst| {
            Instr::Render(Render {
                pos,
                dst,
                src,
                kind: RenderKind::Display,
                erased: false,
                impls: impls.into(),
            })
        })
    }

    /// Prints a value's Debug.
    pub(crate) fn show_debug(&mut self, value: Temp) {
        let text = self.emit(|pos, dst| {
            Instr::Render(Render {
                pos,
                dst,
                src: value,
                kind: RenderKind::Debug,
                erased: true,
                impls: List::NIL,
            })
        });
        self.intrinsic("io.print", &[text]);
    }

    /// Prints a value's Display.
    pub(crate) fn show(&mut self, value: Temp) {
        let text = self.display(value, &[]);
        self.intrinsic("io.print", &[text]);
    }

    /// How two Ints stand, as an Ordering.
    pub(crate) fn order(&mut self, a: Temp, b: Temp) -> Temp {
        let ends = [a, b].map(|n| self.intrinsic("int.Int.to_decimal", &[n]));
        self.intrinsic("decimal.Decimal.compare", &ends)
    }

    pub(crate) fn concat(&mut self, parts: &[Temp]) -> Temp {
        self.emit(|pos, dst| {
            Instr::Concat(Concat {
                pos,
                dst,
                parts: parts.to_vec().into(),
            })
        })
    }

    /// Fails with `reason`.
    pub(crate) fn unreachable(&mut self, reason: &str) -> Temp {
        let reason = self.build.str(reason);
        self.emit(|pos, dst| Instr::Unreachable(Unreachable { pos, dst, reason }))
    }

    pub(crate) fn ret(&mut self, val: Temp) {
        self.answer(Ctl::None, Some(val));
    }

    /// Returns a callback's answer: an element, or that there is none, or
    /// no more.
    pub(crate) fn answer(&mut self, ctl: Ctl, val: Option<Temp>) {
        self.end(Term::Return(Return {
            pos: self.pos(),
            val: val.unwrap_or(Temp::NONE),
            has_val: val.is_some(),
            ctl,
        }));
    }

    /// Returns no value.
    pub(crate) fn unit(&mut self) {
        self.answer(Ctl::None, None);
    }

    /// Ends the block on a Bool. What follows is written where it is true,
    /// up to `otherwise`.
    pub(crate) fn branch(&mut self, cond: Temp) -> BlockId {
        let first = self.blocks.len() as u32;
        self.end(Term::Branch(Branch {
            pos: self.pos(),
            cond,
            if_true: BlockId(first),
            if_false: BlockId(first + 1),
        }));
        self.blocks.extend([(Vec::new(), None), (Vec::new(), None)]);
        self.at = first as usize;
        BlockId(first + 1)
    }

    pub(crate) fn otherwise(&mut self, block: BlockId) {
        self.at = block.0 as usize;
    }

    /// Goes on in a block of its own, which [`Body::jump`] can come back to.
    pub(crate) fn again(&mut self) -> BlockId {
        let next = BlockId(self.blocks.len() as u32);
        self.jump(next);
        self.blocks.push((Vec::new(), None));
        self.at = next.0 as usize;
        next
    }

    /// Ends the block by going to another.
    pub(crate) fn jump(&mut self, target: BlockId) {
        let pos = self.pos();
        self.end(Term::Jump(Jump { pos, target }));
    }

    /// Writes a value to a temporary that can have one already.
    pub(crate) fn set(&mut self, dst: Temp, src: Temp) {
        self.emit(|pos, _| Instr::Copy(Copy { pos, dst, src }));
    }
}
