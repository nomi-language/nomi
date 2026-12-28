//! What each temporary of a function stands for once it is linked: a constant,
//! or a cell of the frame.
//!
//! A temporary that one instruction writes, and writes a constant or another
//! temporary to, needs no cell. What reads it reads the constant, or the
//! other temporary when that has one writer too. Every read of a temporary
//! comes after its writer (`Lint` in internal/ir holds the compiler to
//! that), so nothing can change the other between the two. A temporary of a
//! type with one value is that value, since the compiler does not write it.
//!
//! The cells are numbered anew, the parameters' first, so a frame has none
//! that nothing uses and a call's arguments stand where they were given.

use nomi_image::{BlockId, Temp};
use nomi_rt::Value;

use crate::link::{Code, Exit, Frees, Link, Operand, Step, Steps, NOWHERE};

pub(crate) struct Folding {
    temps: Vec<Named>,
    constants: Vec<Value>,
    blocks: Vec<Steps>,
    params: usize,
    /// How many cells are numbered, the one that nothing reads counted.
    cells: usize,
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

#[derive(Clone, Copy)]
enum Means {
    Itself,
    /// The same as another temporary, by its number.
    Other(usize),
    Constant(usize),
}

impl Folding {
    /// `types` holds, for each temporary, the one value of its type when that
    /// has just one, and whether its type is a scalar's.
    pub(crate) fn new(
        types: Vec<(Option<Value>, bool)>,
        params: &[Temp],
        blocks: Vec<Steps>,
    ) -> Folding {
        let mut folding = Folding {
            temps: Vec::new(),
            constants: Vec::new(),
            blocks: Vec::new(),
            params: params.len(),
            cells: params.len() + 1,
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
        let given = params.iter().copied();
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
        for step in blocks.iter().flat_map(|b| &b.steps) {
            let once =
                |named: &mut Named| named.writers == 1 && matches!(named.means, Means::Itself);
            if !folding.named(step.dst).is_some_and(once) {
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
        folding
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
    fn operand(&mut self, temp: Temp) -> Temp {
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
        let owns = |named: &Named| named.cell.filter(|_| !named.is_scalar);
        let owning = self.temps.iter().filter_map(owns).map(|cell| cell as u32);
        let (params, others) = owning.partition(|&cell| cell as usize <= self.params);
        Code {
            frees: Frees { params, others },
            cells: self.cells,
            params: self.params,
            constants: self.constants,
            blocks,
            boot: false,
            stdlib: false,
            reads_unwritten: true,
        }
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
    use nomi_image::ArithOp;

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
