//! What linking settles for each instruction beside what the instruction
//! says: the function a call reaches, a constant's value, how a construction
//! builds its record.
//!
//! A function links when it first runs. An instruction the engine does not
//! run links to the reason, and the run stops when it reaches it, so a
//! program that never does runs to its end.

use nomi_image::{
    BlockId, Call, CalleeForm, Const, ConstKind, Func, FuncId, Instr, ProjKind, Ref, RefKind,
    Render, RenderKind, Temp,
};
use nomi_num::{Decimal, Int};
use nomi_rt::{Function, Halt, List, Record, Shared, TypeDesc, Value};

use crate::intrinsics::{self, Intrinsic};
use crate::make::Plan;
use crate::program::Program;
use crate::render::Parts;
use crate::tail::Transfers;

/// One function's linked code.
pub(crate) struct Code {
    /// How many cells a frame holds: one for each temporary, by its number.
    pub(crate) temps: usize,
    pub(crate) params: Vec<Temp>,
    /// For each block, what linking settled for each of its instructions.
    pub(crate) blocks: Vec<Vec<Link>>,
}

pub(crate) enum Link {
    /// The instruction says everything.
    Plain,
    Value(Value),
    Make(Plan),
    /// A direct call, which replaces the frame when `tail` is set.
    Direct {
        func: FuncId,
        tail: bool,
    },
    /// A call whose receiver selects its function.
    Dispatched {
        tail: bool,
    },
    /// A call the engine answers itself.
    Native(Intrinsic),
    Render(Shared<Parts>),
    /// A module-level binding, by its place among the program's.
    Binding(usize),
    /// The parameter a name reads.
    Local(Temp),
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
            temps: func.types.len(),
            params: func.params.iter().map(|p| p.temp).collect(),
            blocks: func.blocks.iter().enumerate().map(block).collect(),
        })
    }
}

fn link(
    program: &Program,
    func: &Func,
    instr: &Instr,
    tail: impl Fn(&Call) -> bool,
) -> Result<Link, Halt> {
    Ok(match instr {
        Instr::Const(c) => Link::Value(constant(program, c)?),
        Instr::Make(make) => Link::Make(Plan::new(program, func, make)?),
        Instr::Call(call) => callee(program, call, tail(call))?,
        Instr::Render(render) => rendering(program, func, render)?,
        Instr::Ref(r) => reference(program, func, r)?,
        Instr::Proj(proj) => match proj.kind {
            ProjKind::VectorElem | ProjKind::VectorSlice => {
                return Err(Halt::unsupported(format!("proj {:?}", proj.kind)));
            }
            _ => Link::Plain,
        },
        Instr::Match(m) => match m.kind {
            nomi_image::MatchKind::VectorLen | nomi_image::MatchKind::VectorMin => {
                return Err(Halt::unsupported(format!("match {:?}", m.kind)));
            }
            _ => Link::Plain,
        },
        Instr::Arith(_)
        | Instr::Concat(_)
        | Instr::Compare(_)
        | Instr::Bind(_)
        | Instr::NoMatch(_)
        | Instr::Not(_)
        | Instr::Slot(_)
        | Instr::Copy(_)
        | Instr::Try(_)
        | Instr::Todo(_)
        | Instr::Unreachable(_) => Link::Plain,
        Instr::Defer(_)
        | Instr::RunDefer(_)
        | Instr::FuncValue(_)
        | Instr::Assert(_)
        | Instr::Record(_)
        | Instr::Iter(_)
        | Instr::Store(_)
        | Instr::Subtests(_)
        | Instr::CtlRead(_) => return Err(Halt::unsupported(format!("instr {}", instr.kind()))),
    })
}

fn constant(program: &Program, c: &Const) -> Result<Value, Halt> {
    let text = program.str(c.text);
    Ok(match c.kind {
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
        ConstKind::Embedded => return Err(Halt::unsupported("const Embedded")),
    })
}

/// The one value of a distinct type with no inner type.
pub(crate) fn marker(program: &Program, sym: nomi_image::SymbolId) -> Result<Value, Halt> {
    let desc = Shared::new(TypeDesc::marker(program.symbol(sym).clone()));
    let marker = Record::new(desc, Vec::new());
    marker
        .map(Value::from)
        .ok_or_else(|| Halt::malformed("a marker with fields"))
}

fn callee(program: &Program, call: &Call, tail: bool) -> Result<Link, Halt> {
    let sym = match (call.form, call.callee) {
        (CalleeForm::Indirect, _) => return Err(Halt::unsupported("call Indirect")),
        (_, None) => return Err(Halt::malformed("a call of nothing")),
        (_, Some(sym)) => sym,
    };
    if call.crosses {
        return intrinsics::find(program.symbol(sym)).map(Link::Native);
    }
    match call.form {
        CalleeForm::Direct => {
            let func = program.resolve(sym)?;
            Ok(Link::Direct { func, tail })
        }
        _ => Ok(Link::Dispatched { tail }),
    }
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
            let body = program.resolve(r.sym)?.0;
            let value = Value::Function(Shared::new(Function { body }));
            Ok(Link::Value(value))
        }
        RefKind::Once => program.binding(r.sym).map(Link::Binding),
        RefKind::Local => {
            let param = func.params.iter().find(|p| p.sym == r.sym);
            param.map(|p| Link::Local(p.temp)).ok_or_else(|| {
                let name = program.symbol(r.sym);
                Halt::malformed(format!("{} is no parameter", &**name))
            })
        }
        RefKind::AppField | RefKind::TypeWitness | RefKind::Scope => {
            Err(Halt::unsupported(format!("ref {:?}", r.kind)))
        }
    }
}
