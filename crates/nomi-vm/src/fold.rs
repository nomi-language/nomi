//! What each temporary of a function stands for once it is linked: a constant,
//! or a cell of the frame.
//!
//! A temporary that one instruction writes, and writes a constant or another
//! temporary to, needs no cell. What reads it reads the constant, or the other
//! temporary when that has one writer too. Every read of a temporary comes
//! after its writer, so nothing can change the other between the two. A
//! temporary of a type with one value is that value, since the compiler does
//! not write it.
//!
//! A tuple that only its own slots are read of, as `case (x, y)` makes one, is
//! never made. The read of a slot gives a name to what the slot was made from,
//! and that name is as good as any other.
//!
//! An `if` or a `case` that ends a function writes its answer in each arm and
//! goes on to a block that returns it. Each arm returns its own instead.
//!
//! The cells are numbered anew, the parameters' first, so a frame has none
//! that nothing uses and a call's arguments stand where they were given.

use std::collections::HashMap;

use nomi_image::{BlockId, Ctl, Temp};
use nomi_rt::Value;

use crate::link::{Code, Exit, Link, Operand, Step, Steps, NOWHERE};

pub(crate) struct Folding {
    temps: Vec<Named>,
    constants: Vec<Value>,
    blocks: Vec<Steps>,
    params: usize,
    /// How many cells are numbered, the one that nothing reads counted.
    cells: usize,
    /// Each temporary keeps its cell, and each step stays.
    whole: bool,
}

struct Named {
    means: Means,
    /// Its type's values are plain ([`Value::is_plain`]), or an Int's
    /// digits.
    is_scalar: bool,
    /// How many instructions write it. A call writes a parameter.
    writers: usize,
    cell: Option<usize>,
}

impl Named {
    /// Whether what its one writer gives it can be read in its place.
    fn is_named_once(&self) -> bool {
        self.writers == 1 && matches!(self.means, Means::Itself)
    }
}

#[derive(Clone, Copy)]
enum Means {
    Itself,
    /// The same as another temporary, by its number.
    Other(usize),
    Constant(usize),
}

impl Folding {
    /// `types` holds, for each temporary, the one value of its type when that
    /// has just one, and whether its type is a scalar's. `given` are those that
    /// the arguments of the function's regions go to. `whole` keeps a cell for
    /// each other temporary, and each step that writes one.
    pub(crate) fn new(
        types: Vec<(Option<Value>, bool)>,
        params: &[Temp],
        given: Vec<Temp>,
        blocks: Vec<Steps>,
        whole: bool,
    ) -> Folding {
        let mut folding = Folding {
            temps: Vec::new(),
            constants: Vec::new(),
            blocks: Vec::new(),
            params: params.len(),
            cells: params.len() + 1,
            whole,
        };
        for (only, is_scalar) in types {
            let means = match only {
                Some(value) => folding.constant(value),
                None => Means::Itself,
            };
            folding.temps.push(Named {
                means,
                is_scalar,
                writers: 0,
                cell: None,
            });
        }
        let given = given.into_iter().chain(params.iter().copied());
        let written = blocks.iter().flat_map(|b| b.steps.iter().map(|s| s.dst));
        for temp in given.chain(written) {
            if let Some(named) = folding.named(temp) {
                named.writers += 1;
            }
        }
        for (i, &param) in params.iter().enumerate() {
            if let Some(named) = folding.named(param) {
                named.cell = Some(i + 1);
            }
        }
        if whole {
            folding.blocks = blocks;
            return folding;
        }
        for step in blocks.iter().flat_map(|b| &b.steps) {
            if !folding.named(step.dst).is_some_and(|n| n.is_named_once()) {
                continue;
            }
            let means = match &step.link {
                Link::Value(value) => folding.constant(value.clone()),
                Link::Move(src) if folding.named(*src).is_some() => Means::Other(src.0 as usize),
                _ => continue,
            };
            if let Some(named) = folding.named(step.dst) {
                named.means = means;
            }
        }
        folding.blocks = blocks;
        while folding.unpack() {}
        folding
    }

    /// Takes out each tuple that only its own slots are read of. Answers
    /// whether there was one: another may be read through its slots.
    fn unpack(&mut self) -> bool {
        let mut blocks = std::mem::take(&mut self.blocks);
        let steps = || blocks.iter().flat_map(|b| &b.steps);
        let lasts = |temp: Temp| match self.temps.get(temp.0 as usize) {
            Some(named) => named.writers == 1 || matches!(named.means, Means::Constant(_)),
            None => false,
        };
        let mut tuples = HashMap::new();
        for step in steps() {
            // Nothing changes the parts between the tuple and a read of it.
            let slots = step.link.slots().filter(|_| lasts(step.dst));
            if let Some(slots) = slots.filter(|slots| slots.iter().all(|&slot| lasts(slot))) {
                tuples.insert(step.dst.0 as usize, slots.to_vec());
            }
        }
        if !tuples.is_empty() {
            let whole = |tuples: &mut HashMap<usize, Vec<Temp>>, temp: Temp| {
                if let Some(at) = self.stands_for(temp) {
                    tuples.remove(&at);
                }
            };
            for block in &mut blocks {
                for step in &mut block.steps {
                    let slot = step.link.slot_of().and_then(|(of, at)| {
                        let slots = tuples.get(&self.stands_for(of)?)?;
                        slots.get(at)
                    });
                    if slot.is_none() && !self.is_done(step) {
                        step.link.operands(&mut |temp| whole(&mut tuples, *temp));
                    }
                }
                block.exit.operands(&mut |temp| whole(&mut tuples, *temp));
            }
        }
        for block in &mut blocks {
            block.steps.retain_mut(|step| {
                if step.link.slots().is_some() {
                    return !tuples.contains_key(&(step.dst.0 as usize));
                }
                let slot = step.link.slot_of().and_then(|(of, at)| {
                    let slots = tuples.get(&self.stands_for(of)?)?;
                    slots.get(at)
                });
                if let Some(&slot) = slot {
                    step.link = Link::Move(slot);
                    if let Some(named) = self.named(step.dst).filter(|n| n.is_named_once()) {
                        named.means = Means::Other(slot.0 as usize);
                    }
                }
                true
            });
        }
        self.blocks = blocks;
        !tuples.is_empty()
    }

    /// The temporary whose cell the operand reads.
    fn stands_for(&self, temp: Temp) -> Option<usize> {
        self.temps.get(temp.0 as usize)?;
        match self.meaning(temp.0 as usize) {
            Means::Other(at) => Some(at),
            _ => None,
        }
    }

    fn constant(&mut self, value: Value) -> Means {
        self.constants.push(value);
        Means::Constant(self.constants.len() - 1)
    }

    fn named(&mut self, temp: Temp) -> Option<&mut Named> {
        let named = self.temps.get_mut(temp.0 as usize);
        named.filter(|_| temp != Temp::NONE)
    }

    /// The constant that a temporary stands for, or the temporary whose cell
    /// it reads.
    fn meaning(&self, temp: usize) -> Means {
        let mut at = temp;
        for _ in &self.temps {
            match self.temps[at].means {
                Means::Itself => break,
                Means::Constant(constant) => return Means::Constant(constant),
                Means::Other(other) => match self.temps[other] {
                    Named {
                        means: Means::Constant(constant),
                        ..
                    } => return Means::Constant(constant),
                    Named { writers: 1, .. } => at = other,
                    _ => break,
                },
            }
        }
        Means::Other(at)
    }

    /// The operand that reads a temporary.
    pub(crate) fn operand(&mut self, temp: Temp) -> Temp {
        if temp == Temp::NONE {
            return temp;
        }
        if self.named(temp).is_none() {
            return NOWHERE;
        }
        let of = match self.meaning(temp.0 as usize) {
            Means::Constant(constant) => return Operand::constant(constant),
            Means::Other(of) => of,
            Means::Itself => temp.0 as usize,
        };
        let next = self.cells;
        let cell = *self.temps[of].cell.get_or_insert(next);
        if cell == next {
            self.cells += 1;
        }
        Temp(cell as u32)
    }

    /// Whether running the step does no more than give a value a name that
    /// nothing reads by it.
    fn is_done(&self, step: &Step) -> bool {
        let names = matches!(step.link, Link::Value(_) | Link::Move(_));
        let at = step.dst.0 as usize;
        names
            && match self.temps.get(at) {
                Some(_) if step.dst != Temp::NONE => {
                    !matches!(self.meaning(at), Means::Other(of) if of == at)
                }
                _ => false,
            }
    }

    /// How many temporaries the function has, the one that is none counted.
    pub(crate) fn temps(&self) -> usize {
        self.temps.len()
    }

    pub(crate) fn fold(mut self) -> Code {
        let mut blocks = std::mem::take(&mut self.blocks);
        for block in &mut blocks {
            block.steps.retain(|step| !self.is_done(step));
            for step in &mut block.steps {
                step.link.operands(&mut |temp| *temp = self.operand(*temp));
                let dst = self.operand(step.dst);
                step.dst = match Operand::of(dst) {
                    Operand::Constant(_) => Temp::NONE,
                    _ => dst,
                };
            }
            block.exit.operands(&mut |temp| *temp = self.operand(*temp));
        }
        skip_empty(&mut blocks);
        if !self.whole {
            return_at_once(&mut blocks);
        }
        let owns = |named: &Named| named.cell.filter(|_| !named.is_scalar);
        let owning = self.temps.iter().filter_map(owns).map(|cell| cell as u32);
        Code {
            owns: owning.collect(),
            cells: self.cells,
            params: self.params,
            constants: self.constants,
            fields: Vec::new(),
            blocks,
            regions: Vec::new(),
            boot: false,
            outside: false,
            reads_unwritten: true,
            seen: Vec::new(),
            app: None,
        }
    }
}

/// Returns from a block that jumps to one that only returns, and the same of a
/// region's. What the block wrote last for the other to return is returned
/// from where it stood, since nothing reads it after that.
fn return_at_once(blocks: &mut [Steps]) {
    type Ends = fn(Option<Temp>, Ctl, Box<[u32]>) -> Exit;
    let returns = |block: &Steps| match block.exit {
        _ if !block.steps.is_empty() => None,
        Exit::Return(value, ctl, _) => Some((Exit::Return as Ends, value, ctl)),
        Exit::Yields(value, ctl, _) => Some((Exit::Yields as Ends, value, ctl)),
        _ => None,
    };
    let returns: Vec<_> = blocks.iter().map(returns).collect();
    for block in blocks {
        let Exit::Jump(to) = block.exit else { continue };
        let Some(&Some((ends, mut value, ctl))) = returns.get(to.0 as usize) else {
            continue;
        };
        let last = block.steps.last().map(|step| (&step.link, step.dst));
        if let Some((&Link::Move(from), dst)) = last {
            if value == Some(dst) {
                value = Some(from);
                block.steps.pop();
            }
        }
        block.exit = ends(value, ctl, Box::default());
    }
}

/// Sends a jump to a block that only jumps on to where that one goes.
fn skip_empty(blocks: &mut [Steps]) {
    let on: Vec<Option<BlockId>> = blocks
        .iter()
        .map(|block| match block.exit {
            Exit::Jump(to) if block.steps.is_empty() => Some(to),
            _ => None,
        })
        .collect();
    for block in blocks {
        for target in block.exit.targets() {
            // Blocks that only jump to each other go round as they did.
            for _ in &on {
                match on.get(target.0 as usize) {
                    Some(Some(to)) => *target = *to,
                    _ => break,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, MakeKind, ProjKind};

    use crate::testing::{operands, Build};

    #[test]
    fn a_name_for_a_constant_or_a_cell_is_not_stepped() {
        let mut b = Build::new();
        let named = b.symbol("named");
        let named = b.func(named, 1, false, |f| {
            let n = nomi_image::Temp(1);
            let (two, other) = (f.int(2), f.temp());
            f.set(other, n);
            let sum = f.arith(ArithOp::Add, other, two);
            f.ret(sum);
        });
        assert_eq!(operands(&b.program(), named), ["1! c 2 2!"]);
    }

    #[test]
    fn a_name_that_is_written_again_has_a_cell() {
        let mut b = Build::new();
        let named = b.symbol("named");
        let named = b.func(named, 1, false, |f| {
            let n = nomi_image::Temp(1);
            // The first name keeps what the second had before.
            let (first, second) = (f.temp(), f.temp());
            f.set(second, n);
            f.set(first, second);
            let two = f.int(2);
            f.set(second, two);
            let sum = f.arith(ArithOp::Add, first, second);
            f.ret(sum);
        });
        let want = ["1! 2 2! 3 c 2 3! 2! 4 4!"];
        assert_eq!(operands(&b.program(), named), want);
    }

    #[test]
    fn a_tuple_is_made_only_when_it_is_read_whole() {
        let mut b = Build::new();
        let [apart, whole] = ["apart", "whole"].map(|n| b.symbol(n));
        let apart = b.func(apart, 2, false, |f| {
            let (x, y) = (nomi_image::Temp(1), nomi_image::Temp(2));
            let (pair, name) = (f.collection(MakeKind::Tuple, &[x, y]), f.temp());
            f.set(name, pair);
            let nested = f.collection(MakeKind::Tuple, &[name, x]);
            let pair = f.proj(ProjKind::Slot, nested, "", 0);
            let [second, first] = [1, 0].map(|at| f.proj(ProjKind::Slot, pair, "", at));
            let sum = f.arith(ArithOp::Sub, second, first);
            f.ret(sum);
        });
        let whole = b.func(whole, 2, false, |f| {
            let (x, y) = (nomi_image::Temp(1), nomi_image::Temp(2));
            let pair = f.collection(MakeKind::Tuple, &[x, y]);
            f.proj(ProjKind::Slot, pair, "", 1);
            f.ret(pair);
        });
        let program = b.program();
        assert_eq!(operands(&program, apart), ["2! 1! 3 3!"]);
        assert_eq!(operands(&program, whole), ["1! 2! 3 3 4 3!"]);
    }

    /// Each arm of a branch writes the answer, and the block where they meet
    /// returns it. Only the one that does more than return is still gone to.
    #[test]
    fn an_arm_returns_its_own_answer() {
        for more in [false, true] {
            let mut b = Build::new();
            let arms = b.symbol("arms");
            let arms = b.func(arms, 2, false, |f| {
                let (x, y) = (nomi_image::Temp(1), nomi_image::Temp(2));
                let answer = f.temp();
                let less = f.less(x, y);
                let other = f.branch(less);
                f.set(answer, x);
                let meets = f.again();
                f.otherwise(other);
                let sum = f.arith(ArithOp::Add, x, y);
                f.set(answer, sum);
                f.jump(meets);
                f.otherwise(meets);
                if more {
                    f.list(&[y]);
                }
                f.ret(answer);
            });
            let want: &[&str] = match more {
                false => &["1 2", "1!", "1! 2! 5 5!", "4!"],
                true => &["1 2", "1! 4", "1! 2 5 5! 4", "2! 6 4!"],
            };
            assert_eq!(operands(&b.program(), arms), want);
        }
    }

    #[test]
    fn a_value_of_a_type_with_one_is_a_constant() {
        let mut b = Build::new();
        let nothing = b.symbol("nothing");
        let mut unwritten = nomi_image::Temp::NONE;
        let nothing = b.func(nothing, 0, false, |f| {
            unwritten = f.temp();
            f.ret(unwritten);
        });
        b.unit_typed(nothing, unwritten);
        assert_eq!(operands(&b.program(), nothing), ["c"]);
    }
}
