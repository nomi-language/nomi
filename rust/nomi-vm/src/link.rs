//! What linking settles for each instruction beside what the instruction
//! says: the function a call reaches, a constant's value, how a construction
//! builds its record.
//!
//! A function links when it first runs. An instruction the engine does not
//! run links to the reason, and the run stops when it reaches it, so a
//! program that never does runs to its end.

use nomi_image::{
    BlockId, Call, CalleeForm, Const, ConstKind, Func, FuncId, Instr, Ref, RefKind, Render,
    RenderKind, StoreKind, SymbolId, Temp, ValKind,
};
use nomi_num::{Decimal, Int};
use nomi_rt::{Halt, List, Record, Shared, Str, TypeDesc, Value};

use crate::function;
use crate::intrinsics::{self, Intrinsic, BLOCK_END};
use crate::make::Plan;
use crate::program::Program;
use crate::render::Parts;
use crate::tail::Transfers;
use crate::world::EmbeddedFile;

/// One function's linked code.
pub(crate) struct Code {
    /// What a frame's cells start as, one for each temporary by its number.
    /// The temporaries of a type with one value hold it, since the compiler
    /// writes no such value.
    pub(crate) temps: Vec<Option<Value>>,
    pub(crate) params: Vec<Temp>,
    /// For each block, what linking settled for each of its instructions.
    pub(crate) blocks: Vec<Vec<Link>>,
    /// It is a boot, whose deferred calls run when the program is over.
    pub(crate) boot: bool,
}

/// What a call reaches.
pub(crate) enum Target {
    Direct(FuncId),
    /// The function its receiver selects.
    Dispatched,
    /// The function value it names.
    Indirect,
    /// The engine itself.
    Native(Intrinsic),
}

pub(crate) enum Link {
    /// The instruction says everything.
    Plain,
    Value(Value),
    Make(Plan),
    /// A call, which replaces the frame when `tail` is set.
    Call {
        target: Target,
        tail: bool,
    },
    /// A `defer`. `block` says it is the end of a `concurrent` block.
    Defer {
        target: Target,
        block: bool,
    },
    Render(Shared<Parts>),
    /// A module-level binding, by its place among the program's.
    Binding(usize),
    /// The parameter a name reads.
    Local(Temp),
    /// A function as a value that keeps the app fields in force.
    Keeping(FuncId),
    /// Reads the app field of this name.
    AppField(Str),
    /// Replaces it.
    Replace(Str),
    /// Saves the app fields, or goes back to the ones saved.
    Saved,
    Embedded(EmbeddedFile),
    /// The run stops here.
    Stop(Halt),
}

impl Code {
    pub(crate) fn link(program: &Program, id: FuncId) -> Result<Code, Halt> {
        let func = &program.image[id];
        let transfers = Transfers::new(func);
        let block = |(b, block): (usize, &nomi_image::Block)| {
            let instr = |(i, instr): (usize, &Instr)| {
                let tail = |call: &Call| transfers.at(call, BlockId(b as u32), i);
                link(program, func, instr, tail).unwrap_or_else(Link::Stop)
            };
            block.instrs.iter().enumerate().map(instr).collect()
        };
        Ok(Code {
            temps: func
                .types
                .iter()
                .map(|&ty| only_value(program, ty))
                .collect(),
            params: func.params.iter().map(|p| p.temp).collect(),
            blocks: func.blocks.iter().enumerate().map(block).collect(),
            boot: program.is_boot(id),
        })
    }
}

/// The value of a type that has one (`boxNone` in internal/vm/values.go).
fn only_value(program: &Program, ty: Option<nomi_image::ValTypeId>) -> Option<Value> {
    let ty = &program.image[ty?];
    match ty.kind {
        ValKind::Unit => Some(Value::Unit),
        ValKind::Distinct if ty.elems.is_empty() => marker(program, ty.sym?).ok(),
        _ => None,
    }
}

fn link(
    program: &Program,
    func: &Func,
    instr: &Instr,
    tail: impl Fn(&Call) -> bool,
) -> Result<Link, Halt> {
    Ok(match instr {
        Instr::Const(c) => constant(program, c)?,
        Instr::Make(make) => Link::Make(Plan::new(program, func, make)?),
        Instr::Call(call) => Link::Call {
            target: target(program, call)?,
            tail: tail(call),
        },
        Instr::Defer(defer) => Link::Defer {
            target: target(program, &defer.call)?,
            block: defer
                .call
                .callee
                .is_some_and(|sym| **program.symbol(sym) == *BLOCK_END),
        },
        Instr::Store(store) => match store.kind {
            StoreKind::AppField => Link::Replace(app_field(program, store.sym)),
            StoreKind::Scope => Link::Saved,
        },
        Instr::Render(render) => rendering(program, func, render)?,
        Instr::Ref(r) => reference(program, func, r)?,
        Instr::Arith(_)
        | Instr::Concat(_)
        | Instr::Compare(_)
        | Instr::Bind(_)
        | Instr::FuncValue(_)
        | Instr::Match(_)
        | Instr::NoMatch(_)
        | Instr::Not(_)
        | Instr::Proj(_)
        | Instr::RunDefer(_)
        | Instr::Slot(_)
        | Instr::Copy(_)
        | Instr::Try(_)
        | Instr::Iter(_)
        | Instr::CtlRead(_)
        | Instr::Todo(_)
        | Instr::Assert(_)
        | Instr::Record(_)
        | Instr::Subtests(_)
        | Instr::Unreachable(_) => Link::Plain,
    })
}

fn constant(program: &Program, c: &Const) -> Result<Link, Halt> {
    let text = program.str(c.text);
    Ok(Link::Value(match c.kind {
        ConstKind::Unit => Value::Unit,
        ConstKind::Bool => Value::Bool(c.num != 0),
        ConstKind::Int => match &**program.str(c.big) {
            "" => Value::Int(c.num.into()),
            digits => match Int::parse(digits) {
                Some(n) => Value::Int(n),
                None => return Err(Halt::malformed(format!("Int constant {digits}"))),
            },
        },
        ConstKind::Float => Value::Float(c.flt),
        ConstKind::Byte => match u8::try_from(c.num) {
            Ok(b) => Value::Byte(b),
            Err(_) => return Err(Halt::malformed(format!("Byte constant {}", c.num))),
        },
        ConstKind::Decimal => match Decimal::parse_lexeme(text) {
            Some(d) => Value::Decimal(Shared::new(d)),
            None => return Err(Halt::malformed(format!("Decimal constant {}", &**text))),
        },
        ConstKind::String => Value::String(text.clone()),
        ConstKind::EmptyList => Value::List(List::EMPTY),
        ConstKind::Marker => match c.typ {
            Some(sym) => marker(program, sym)?,
            None => return Err(Halt::malformed("a marker of no type")),
        },
        ConstKind::Embedded => {
            return Ok(Link::Embedded(EmbeddedFile {
                path: text.clone(),
                size: c.num,
                sum: c
                    .sum
                    .map(|sum| program.str(sum).clone())
                    .unwrap_or_default(),
            }));
        }
    }))
}

/// The one value of a distinct type with no inner type.
pub(crate) fn marker(program: &Program, sym: nomi_image::SymbolId) -> Result<Value, Halt> {
    let desc = Shared::new(TypeDesc::marker(program.symbol(sym).clone()));
    let marker = Record::new(desc, Vec::new());
    marker
        .map(Value::from)
        .ok_or_else(|| Halt::malformed("a marker with fields"))
}

fn target(program: &Program, call: &Call) -> Result<Target, Halt> {
    let sym = match (call.form, call.callee) {
        (CalleeForm::Indirect, _) => return Ok(Target::Indirect),
        (_, None) => return Err(Halt::malformed("a call of nothing")),
        (_, Some(sym)) => sym,
    };
    if call.crosses {
        return intrinsics::find(program.symbol(sym)).map(Target::Native);
    }
    match call.form {
        CalleeForm::Direct => program.resolve(sym).map(Target::Direct),
        _ => Ok(Target::Dispatched),
    }
}

/// The name of the app field a symbol stands for.
fn app_field(program: &Program, sym: SymbolId) -> Str {
    let name = program.symbol(sym);
    name.strip_prefix('$')
        .map_or_else(|| name.clone(), Str::from)
}

fn rendering(program: &Program, func: &Func, render: &Render) -> Result<Link, Halt> {
    match render.kind {
        RenderKind::Row => Err(Halt::unsupported("render Row")),
        _ => {
            let at = program.temp_type(func, render.src);
            Ok(Link::Render(Shared::new(Parts::new(program, render, at))))
        }
    }
}

fn reference(program: &Program, func: &Func, r: &Ref) -> Result<Link, Halt> {
    match r.kind {
        RefKind::Func => {
            let body = program.resolve(r.sym)?;
            if r.keeps {
                return Ok(Link::Keeping(body));
            }
            function::value(program, body, false, Vec::new(), None).map(Link::Value)
        }
        RefKind::Once => program.binding(r.sym).map(Link::Binding),
        RefKind::Local => {
            let param = func.params.iter().find(|p| p.sym == r.sym);
            param.map(|p| Link::Local(p.temp)).ok_or_else(|| {
                let name = program.symbol(r.sym);
                Halt::malformed(format!("{} is no parameter", &**name))
            })
        }
        RefKind::AppField => Ok(Link::AppField(app_field(program, r.sym))),
        RefKind::Scope => Ok(Link::Saved),
        RefKind::TypeWitness => Err(Halt::unsupported(format!("ref {:?}", r.kind))),
    }
}
