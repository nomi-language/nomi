//! Which calls replace the frame that makes them: `ir.TailTransfers`
//! (internal/ir/tail.go).
//!
//! The compiler marks each call written in tail position. Whether nothing is
//! left to do after one is a fact of the graph: its value reaches a plain
//! return unchanged.

use std::collections::HashSet;

use nomi_image::{Block, BlockId, Call, Ctl, Func, Instr, Temp, Term};

/// Answers whether each call of a function transfers.
pub(crate) struct Transfers<'a> {
    func: &'a Func,
    /// Whether the function has a deferred call that runs only on an error.
    /// Whether that one runs depends on what the callee answers, so no call
    /// transfers.
    on_error: bool,
}

impl<'a> Transfers<'a> {
    pub(crate) fn new(func: &'a Func) -> Transfers<'a> {
        let mut instrs = func.blocks.iter().flat_map(|b| b.instrs.iter());
        Transfers {
            func,
            on_error: instrs.any(|i| matches!(i, Instr::Defer(d) if d.on_error)),
        }
    }

    /// Whether `call`, the instruction `index` of block `block`, transfers.
    pub(crate) fn at(&self, call: &Call, block: BlockId, index: usize) -> bool {
        !self.on_error
            && call.tail
            && !call.crosses
            && call.dst != Temp::NONE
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
