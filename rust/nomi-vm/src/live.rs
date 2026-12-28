//! Marks each operand that is the last read of its cell, so that the step
//! takes the value out of the cell. A collection that nothing else holds is
//! then the step's own, and a change to it is made in place.
//!
//! What a block needs of the cells when it starts follows from what it reads
//! before it writes, and from what the blocks it goes on to need. Those facts
//! are worked out together until none changes, so a value that the next pass
//! of a loop reads is needed at the jump back. A read is the last when no
//! path from it comes to another read of the cell with no write between. An
//! instruction that reads a cell twice takes the value with the later read.
//!
//! What a function gives away is no longer its cells': a closure holds its
//! own captures and a deferred call its own arguments, both read where they
//! are made. A step is never run twice, whether the task waits in it, gives
//! its turn to another or is canceled, and a fault or a cancel leaves the
//! function, so neither reads a cell after a step has taken from it. A
//! function with a fault edge would, and none of its reads is marked. The
//! image format has such edges and the compiler makes none.
//!
//! A step that only looks at an operand leaves it in the cell, marked or not,
//! and there it stays until the cell is written again or the call ends.

use nomi_image::Temp;

use crate::link::{Exit, Link, Operand, Steps};

/// A set of cells.
#[derive(Clone, PartialEq, Eq)]
struct Cells(Vec<u64>);

impl Cells {
    fn none(cells: usize) -> Cells {
        Cells(vec![0; cells.div_ceil(64)])
    }

    /// Adds a cell. Answers whether it is new.
    fn add(&mut self, cell: usize) -> bool {
        let Some(word) = self.0.get_mut(cell / 64) else {
            return false;
        };
        let bit = 1 << (cell % 64);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }

    fn remove(&mut self, cell: usize) {
        if let Some(word) = self.0.get_mut(cell / 64) {
            *word &= !(1 << (cell % 64));
        }
    }

    fn add_all(&mut self, others: &Cells) {
        for (word, other) in self.0.iter_mut().zip(&others.0) {
            *word |= other;
        }
    }
}

/// The cell an operand reads.
fn cell(operand: Temp) -> Option<usize> {
    match Operand::of(operand) {
        Operand::Cell(at) if operand != Temp::NONE => Some(at),
        _ => None,
    }
}

/// What sees each operand of a step.
type See<'a> = dyn FnMut(&mut Temp) + 'a;

/// Adds the cells that `reader` reads to those `needed` after it. `last` is
/// given each operand that is the last read of its cell.
fn read<R>(
    reader: &mut R,
    operands: impl Fn(&mut R, &mut See),
    needed: &mut Cells,
    last: &impl Fn(&mut Temp),
) {
    let mut reads = Vec::new();
    operands(reader, &mut |operand| reads.push((cell(*operand), false)));
    for (cell, is_last) in reads.iter_mut().rev() {
        *is_last = cell.is_some_and(|cell| needed.add(cell));
    }
    let mut reads = reads.iter();
    operands(reader, &mut |operand| {
        if let Some((_, true)) = reads.next() {
            last(operand);
        }
    });
}

/// Goes through a block from its end. `needed` holds the cells that are read
/// after it, and then those that are read from its start on.
fn back(block: &mut Steps, needed: &mut Cells, last: impl Fn(&mut Temp)) {
    let exit = |exit: &mut Exit, mut see: &mut See| exit.operands(&mut see);
    let link = |link: &mut Link, mut see: &mut See| link.operands(&mut see);
    read(&mut block.exit, exit, needed, &last);
    for step in block.steps.iter_mut().rev() {
        needed.remove(step.dst.0 as usize);
        read(&mut step.link, link, needed, &last);
    }
}

/// The cells that are read after a block, by what each block needs.
fn after(block: &mut Steps, needs: &[Cells], cells: usize) -> Cells {
    let mut after = Cells::none(cells);
    for target in block.exit.targets() {
        if let Some(needs) = needs.get(target.0 as usize) {
            after.add_all(needs);
        }
    }
    after
}

/// Marks the last reads of a function's cells.
pub(crate) fn mark(blocks: &mut [Steps], cells: usize) {
    let mut needs = vec![Cells::none(cells); blocks.len()];
    let mut changed = true;
    while changed {
        changed = false;
        for (at, block) in blocks.iter_mut().enumerate().rev() {
            let mut needed = after(block, &needs, cells);
            back(block, &mut needed, |_| {});
            if needed != needs[at] {
                needs[at] = needed;
                changed = true;
            }
        }
    }
    for block in blocks {
        let mut needed = after(block, &needs, cells);
        back(block, &mut needed, |operand| {
            *operand = Operand::last(*operand)
        });
    }
}

#[cfg(test)]
mod tests;
