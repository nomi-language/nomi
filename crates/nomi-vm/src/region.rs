//! The regions of a linked function: the bodies of lambdas that its `Iter`
//! instructions call (nomi-image crate doc, "Regions").
//!
//! A region runs in a frame of its own, above the operation that calls it, as
//! any function does. So a debugger, a profile and a fault see it as one. Its
//! cells are the cells of the function that it is in. What the lambda captures
//! it reads there, and only its arguments are written. So its function value
//! holds nothing and is a constant ([`crate::function::region`]).

use nomi_image::{BlockId, Func, Region, Temp};

use nomi_rt::{Halt, Value};

use crate::frame::{put, unwritten};
use crate::item::Item;
use crate::link::{Code, Operand};

/// One region.
pub(crate) struct Inlined {
    pub(crate) first: BlockId,
    count: u32,
    /// The cells that its arguments go to, or `Temp::NONE` for one of a type
    /// with one value and a part of a pair that the region does not read.
    pub(crate) params: Box<[Temp]>,
    /// [`Region::pair`].
    pair: bool,
    /// The cells that only it writes and that can hold something to free,
    /// those of the regions inside it counted.
    pub(crate) cells: Box<[u32]>,
    /// As [`Code::app`], for what it replaces itself.
    pub(crate) app: Option<usize>,
}

impl Inlined {
    pub(crate) fn new(region: &Region, mut operand: impl FnMut(Temp) -> Temp) -> Inlined {
        let params = region.params.iter().map(|&param| {
            let param = operand(param);
            match Operand::of(param) {
                Operand::Constant(_) => Temp::NONE,
                _ => param,
            }
        });
        Inlined {
            first: region.first,
            count: region.count,
            params: params.collect(),
            pair: region.pair,
            cells: Box::default(),
            app: None,
        }
    }

    /// Puts the arguments of a call of it on the cells of its function. They
    /// come from the last to the first, and `given` says how many there are. The
    /// last is the tuple or each of its parts, when the region takes those.
    #[inline(always)]
    pub(crate) fn give(
        &self,
        cells: &mut [Option<Value>],
        given: usize,
        mut last: impl FnMut() -> Option<Value>,
    ) -> Result<(), Halt> {
        let mut params = &self.params[..];
        if given != params.len() {
            let pair = self.pair && given + 1 == params.len();
            let ([rest @ .., first, second], true) = (params, pair) else {
                return Err(Halt::malformed(format!(
                    "{given} arguments for a function of {} parameters",
                    params.len()
                )));
            };
            let parts = Item::Whole(last().ok_or_else(unwritten)?).parts()?;
            for (param, part) in [first, second].into_iter().zip(parts) {
                write(cells, *param, Some(part))?;
            }
            params = rest;
        }
        for &param in params.iter().rev() {
            write(cells, param, last())?;
        }
        Ok(())
    }

    pub(crate) fn holds(&self, block: u32) -> bool {
        let from = block.checked_sub(self.first.0);
        from.is_some_and(|from| from < self.count)
    }
}

/// Puts an argument on the cell of its parameter, when that has one.
#[inline(always)]
fn write(cells: &mut [Option<Value>], param: Temp, argument: Option<Value>) -> Result<(), Halt> {
    if param != Temp::NONE {
        let cell = cells.get_mut(param.0 as usize);
        put(cell.ok_or_else(unwritten)?, argument.ok_or_else(unwritten)?);
    }
    Ok(())
}

impl Code {
    /// Gives each region the cells that it has for itself, once every step
    /// that writes one is there.
    pub(crate) fn settle_regions(&mut self) {
        for region in &mut self.regions {
            let blocks = self.blocks.iter().zip(0..);
            let own = blocks.filter(|(_, at)| region.holds(*at));
            let written = own.flat_map(|(block, _)| block.steps.iter().map(|step| step.dst));
            let written = written.chain(region.params.iter().copied());
            let mut cells: Vec<u32> = written.map(|dst| dst.0).collect();
            cells.retain(|cell| self.owns.contains(cell));
            cells.sort_unstable();
            cells.dedup();
            region.cells = cells.into();
        }
    }
}

/// How control goes through the blocks of a linked function.
pub(crate) struct Flow {
    /// By block, where it can go next.
    next: Vec<Vec<BlockId>>,
    /// By block, the region that it is in.
    within: Vec<Option<usize>>,
    /// By region, the block whose last step calls it.
    callers: Vec<BlockId>,
}

impl Flow {
    pub(crate) fn new(func: &Func, code: &mut Code) -> Flow {
        let blocks = code.blocks.iter_mut();
        let ends = blocks.map(|block| block.exit.targets().map(|to| *to).collect());
        let mut next: Vec<Vec<BlockId>> = ends.collect();
        let all = || (0..func.blocks.len() as u32).map(BlockId);
        if !func.regions.is_empty() {
            let to = |at: BlockId| next.get(at.0 as usize).cloned().unwrap_or_default();
            let after = all().map(|at| nomi_image::after(&func.regions, at, to));
            next = after.collect();
        }
        Flow {
            next,
            within: all().map(|at| func.region_of(at)).collect(),
            callers: func.regions.iter().map(|region| region.at).collect(),
        }
    }

    pub(crate) fn next(&self, block: usize) -> &[BlockId] {
        self.next.get(block).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn region(&self, block: usize) -> Option<usize> {
        self.within.get(block).copied().flatten()
    }

    /// Where control can go when the region that the block is in ends there.
    /// Without one the function ends.
    pub(crate) fn leaves(&self, block: usize) -> &[BlockId] {
        let caller = self.region(block).and_then(|at| self.callers.get(at));
        caller.map_or(&[], |caller| self.next(caller.0 as usize))
    }
}

#[cfg(test)]
mod tests;
