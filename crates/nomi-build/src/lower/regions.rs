//! Which functions become regions of the function that gives them away (crate
//! doc, "Regions").

use std::collections::HashMap;

use nomi_image::*;

use super::Builder;
use crate::input::{gap, Result};

/// What makes each temporary of a function that has one maker and no name, and
/// how often each is read.
struct Values<'a> {
    made: HashMap<Temp, &'a Instr>,
    reads: HashMap<Temp, usize>,
}

impl<'a> Values<'a> {
    fn of(func: &'a Func) -> Values<'a> {
        let mut made = HashMap::new();
        let mut reads = HashMap::new();
        // A debugger can give what has a name to a function of its own.
        let mut left_out: Vec<Temp> = func.vars.iter().map(|x| x.temp).collect();
        for block in &func.blocks {
            for instr in &block.instrs {
                for temp in temps(instr) {
                    *reads.entry(temp).or_default() += 1;
                }
                if let Some(dst) = written(instr) {
                    if made.insert(dst, instr).is_some() {
                        left_out.push(dst);
                    }
                    reads.entry(dst).and_modify(|n| *n -= 1);
                }
            }
            match &block.term {
                Some(Term::Branch(x)) => *reads.entry(x.cond).or_default() += 1,
                Some(Term::Return(x)) => *reads.entry(x.val).or_default() += 1,
                Some(Term::Jump(_)) | None => {}
            }
        }
        for temp in left_out {
            made.remove(&temp);
        }
        Values { made, reads }
    }

    /// What makes `temp`, when nothing but one instruction can read it.
    fn only(&self, temp: Temp) -> Option<&'a Instr> {
        let once = self.reads.get(&temp) == Some(&1);
        self.made.get(&temp).copied().filter(|_| once)
    }

    /// The functions that only the run of `iter` calls: those made for it, and
    /// those made for the stages before it that nothing else runs.
    fn called_by(&self, iter: &'a Iter) -> Vec<&'a FuncValue> {
        let mut out = Vec::new();
        let mut left = vec![iter];
        while let Some(iter) = left.pop() {
            let uses = iter.op.uses();
            let args = |of: std::ops::Range<usize>| iter.args.get(of).unwrap_or_default();
            out.extend(args(uses.calls).iter().filter_map(|x| match self.only(*x) {
                Some(Instr::FuncValue(x)) if !x.self_capture => Some(x),
                _ => None,
            }));
            left.extend(
                args(0..uses.walks)
                    .iter()
                    .filter_map(|x| match self.only(*x) {
                        Some(Instr::Iter(x)) => Some(x),
                        _ => None,
                    }),
            );
        }
        out
    }
}

impl Builder<'_> {
    /// Takes the body of each function into `func` that only a run of a
    /// sequence in `func` calls.
    pub(super) fn with_regions(&mut self, mut func: Func) -> Result<Func> {
        let instrs = || func.blocks.iter().flat_map(|x| x.instrs.iter());
        let makes = instrs().any(|x| matches!(x, Instr::FuncValue(_)));
        if !makes || !instrs().any(|x| matches!(x, Instr::Iter(_))) {
            return Ok(func);
        }
        let values = Values::of(&func);
        let mut blocks = func.blocks.to_vec();
        let mut calls: Vec<Taken> = Vec::new();
        let mut at = 0;
        while let Some(block) = blocks.get_mut(at) {
            let called = block.instrs.iter().enumerate().find_map(|(i, x)| match x {
                Instr::Iter(x) if x.op.uses().runs => {
                    let called = values.called_by(x);
                    (!called.is_empty()).then_some((i, x.pos, called))
                }
                _ => None,
            });
            if let Some((i, pos, called)) = called {
                let image = &mut self.pool.image;
                calls.extend(called.into_iter().map(|value| Taken {
                    at: BlockId(at as u32),
                    value: value.clone(),
                    pair: pair(image, value),
                }));
                let target = BlockId(blocks.len() as u32);
                let rest = cut(&mut blocks[at], i + 1, Jump { pos, target });
                blocks.push(rest);
            }
            at += 1;
        }
        if calls.is_empty() {
            return Ok(func);
        }
        func.blocks = blocks.into();
        let image = &mut self.pool.image;
        let (func, named) = image.inline(func, &calls).or_else(gap)?;
        // What shows a value there is an instruction of this function now.
        let named: HashMap<FuncId, Vec<Temp>> =
            calls.iter().map(|x| x.value.body).zip(named).collect();
        for (of, temp, ty) in std::mem::take(&mut self.shown) {
            match named.get(&of) {
                Some(named) => self.shows.push((named[temp.0 as usize], ty)),
                None => self.shown.push((of, temp, ty)),
            }
        }
        Ok(func)
    }
}

/// Has the function that `value` runs read the parts of its last argument from
/// two new temporaries, and answers those, when the argument is a tuple of two
/// and the function reads nothing but its parts. A part that it does not read
/// has none.
fn pair(image: &mut Image, value: &FuncValue) -> Option<[Temp; 2]> {
    let func = &image[value.body];
    let last = func.params.len().checked_sub(value.captures.len() + 1)?;
    let whole = func.params[last].temp;
    let type_of = |temp: Temp| func.types.get(temp.0 as usize).copied().flatten();
    let ty = &image[type_of(whole)?];
    if ty.kind != ValKind::Tuple || ty.elems.len() != 2 {
        return None;
    }
    let part = |instr: &Instr| match instr {
        Instr::Proj(x) if x.subj == whole && x.kind == ProjKind::Slot => {
            usize::try_from(x.idx).ok()
        }
        _ => None,
    };
    let named = func.vars.iter().any(|x| x.temp == whole);
    let ended = func.blocks.iter().any(|x| match &x.term {
        Some(Term::Branch(x)) => x.cond == whole,
        Some(Term::Return(x)) => x.val == whole,
        Some(Term::Jump(_)) | None => false,
    });
    let mut instrs = func.blocks.iter().flat_map(|x| x.instrs.iter());
    if named || ended || instrs.any(|x| part(x).is_none() && temps(x).contains(&whole)) {
        return None;
    }
    let mut types = func.types.to_vec();
    let mut parts = [Temp::NONE; 2];
    let blocks = func.blocks.iter().map(|block| {
        let instrs = block.instrs.iter().map(|instr| {
            let (Some(at), Instr::Proj(x)) = (part(instr), instr) else {
                return Some(instr.clone());
            };
            let from = parts.get_mut(at)?;
            if *from == Temp::NONE {
                *from = Temp(types.len() as u32);
                types.push(type_of(x.dst));
            }
            Some(Instr::Copy(Copy {
                pos: x.pos,
                dst: x.dst,
                src: *from,
            }))
        });
        Some(Block {
            instrs: instrs.collect::<Option<Vec<_>>>()?.into(),
            ..block.clone()
        })
    });
    let blocks: Vec<Block> = blocks.collect::<Option<_>>()?;
    let func = &mut image.funcs[value.body.0 as usize];
    func.blocks = blocks.into();
    func.next = Temp(types.len() as u32 - 1);
    func.types = types.into();
    Some(parts)
}

/// Ends `block` with `jump` before its instruction `from`. Answers a block of
/// the rest.
fn cut(block: &mut Block, from: usize, jump: Jump) -> Block {
    let (before, after) = block.instrs.split_at(from);
    let (before, after) = (before.to_vec(), after.to_vec());
    let is_before = |x: &&StmtMark| (x.index as usize) < from;
    let (first, rest): (Vec<_>, Vec<_>) = block.stmts.iter().partition(is_before);
    let first: Vec<StmtMark> = first.into_iter().cloned().collect();
    let rest = rest.into_iter().map(|x| StmtMark {
        index: x.index - from as u32,
        ..x.clone()
    });
    let rest = Block {
        instrs: after.into(),
        stmts: rest.collect::<Vec<_>>().into(),
        ..block.clone()
    };
    block.instrs = before.into();
    block.stmts = first.into();
    block.term = Some(Term::Jump(jump));
    rest
}
