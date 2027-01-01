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
        let mut calls: Vec<(BlockId, FuncValue)> = Vec::new();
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
                let called = called.into_iter().cloned();
                calls.extend(called.map(|x| (BlockId(at as u32), x)));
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
            calls.iter().map(|(_, x)| x.body).zip(named).collect();
        for (of, temp, ty) in std::mem::take(&mut self.shown) {
            match named.get(&of) {
                Some(named) => self.shows.push((named[temp.0 as usize], ty)),
                None => self.shown.push((of, temp, ty)),
            }
        }
        Ok(func)
    }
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
