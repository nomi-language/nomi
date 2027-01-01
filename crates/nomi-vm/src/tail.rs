//! Which calls replace the frame that makes them: `ir.TailTransfers`.
//!
//! The compiler marks each call written in tail position. Whether nothing is
//! left to do after one is a fact of the graph: its value reaches a plain
//! return unchanged.

use std::collections::HashSet;

use nomi_image::{Block, BlockId, Call, Ctl, Func, Instr, Temp, Term};

/// Answers whether each call of a function transfers.
pub(crate) struct Transfers<'a> {
    func: &'a Func,
    /// Those of the function and its regions that have a deferred call that
    /// runs only on an error. Whether that one runs depends on what the callee
    /// answers, so no call there transfers.
    on_error: HashSet<Option<usize>>,
}

impl<'a> Transfers<'a> {
    pub(crate) fn new(func: &'a Func) -> Transfers<'a> {
        let defers = |block: &&(BlockId, &Block)| {
            let mut instrs = block.1.instrs.iter();
            instrs.any(|i| matches!(i, Instr::Defer(d) if d.on_error))
        };
        let blocks = (0..).map(BlockId).zip(func.blocks.iter());
        let blocks: Vec<_> = blocks.collect();
        let blocks = blocks.iter().filter(defers);
        Transfers {
            func,
            on_error: blocks.map(|(at, _)| func.region_of(*at)).collect(),
        }
    }

    /// Whether `call`, the instruction `index` of block `block`, transfers.
    pub(crate) fn at(&self, call: &Call, block: BlockId, index: usize) -> bool {
        call.tail
            && !call.crosses
            && call.dst != Temp::NONE
            && (self.on_error.is_empty() || !self.on_error.contains(&self.func.region_of(block)))
            && self.returned(block, index + 1, call.dst).is_some()
    }

    /// `Some` when the value in `temp`, written just before instruction
    /// `from` of `block`, reaches a plain return unchanged.
    fn returned(&self, block: BlockId, mut from: usize, temp: Temp) -> Option<()> {
        let mut holds = HashSet::from([temp]);
        let mut seen = HashSet::from([block]);
        let mut at: &Block = self.func.blocks.get(block.0 as usize)?;
        loop {
            // A fault in the callee would have to land in this frame.
            if at.fault.is_some() {
                return None;
            }
            for instr in at.instrs.get(from..)? {
                match instr {
                    Instr::Copy(copy) if holds.contains(&copy.src) => {
                        holds.insert(copy.dst);
                    }
                    Instr::Slot(_) | Instr::RunDefer(_) => {}
                    _ => return None,
                }
            }
            match at.term.as_ref()? {
                Term::Return(ret) => {
                    let plain = ret.ctl == Ctl::None && (!ret.has_val || holds.contains(&ret.val));
                    return plain.then_some(());
                }
                Term::Jump(jump) if seen.insert(jump.target) => {
                    at = self.func.blocks.get(jump.target.0 as usize)?;
                    from = 0;
                }
                Term::Jump(_) | Term::Branch(_) => return None,
            }
        }
    }
}
