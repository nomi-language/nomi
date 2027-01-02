//! Which cells can hold something to free where a call of a function ends: at
//! each return, and at each call that replaces the frame. A frame that ends
//! there looks at those cells and at no others.
//!
//! A parameter's cell holds something from the start, and any other from when
//! a step writes it. A last read empties the cell when its step takes the
//! value ([`Link::takes`]). What a step only looks at stays. A cell that some
//! path to an end fills and does not empty is looked at there. So a cell that
//! the pass is not sure of is in the list, where it costs a look.
//!
//! A value that a list leaves out would stay on the stack, after its frame,
//! until another call writes the cell. A change that wants it alone would copy
//! it meanwhile. A build with debug assertions looks at every cell of a frame
//! that ends, and stops when one that the list does not have holds something.
//!
//! The end of a region frees only what the region's own cells hold. What calls
//! it again writes them anew.
//!
//! A call that ends any other way frees every cell it has (`Stack::pop`):
//! through a fault, a `try`, a failed assertion, or after what it deferred.

use crate::link::{Code, Exit, Link, Operand, Step, Steps};
use crate::live::Places;
use crate::region::{Flow, Inlined};
use nomi_image::Temp;

/// The cells that may hold something to free.
#[derive(Clone)]
struct Holding<'a> {
    cells: Places,
    /// The cells of a type that has something to free.
    owns: &'a Places,
    /// Those that the region here has for itself, when it is one.
    region: Option<&'a [u32]>,
}

impl Holding<'_> {
    /// Takes note that the step's answer is in its cell.
    fn write(&mut self, dst: Temp) {
        let cell = dst.0 as usize;
        if self.owns.has(cell) {
            self.cells.add(cell);
        }
    }

    /// Takes note that the operand's value is taken, when nothing reads the
    /// cell after.
    fn take(&mut self, operand: Temp) {
        if let Operand::Last(at) = Operand::of(operand) {
            self.cells.remove(at);
        }
    }

    /// What the function or the region frees when it ends here.
    fn list(&self) -> Box<[u32]> {
        let cells = self.cells.iter().map(|cell| cell as u32);
        let own = |cell: &u32| {
            self.region
                .is_none_or(|own| own.binary_search(cell).is_ok())
        };
        cells.filter(own).collect()
    }

    /// Goes past a step. One that ends the frame is given the cells that hold
    /// something then.
    fn step(&mut self, step: &mut Step) {
        if step.link.takes() {
            step.link.operands(&mut |operand| self.take(*operand));
        }
        match &mut step.link {
            Link::Call(calling) if calling.tail => calling.frees = self.list(),
            link if link.ends_the_run() => self.cells.clear(),
            _ => {}
        }
        self.write(step.dst);
    }

    fn block(&mut self, block: &mut Steps) {
        block.steps.iter_mut().for_each(|step| self.step(step));
        if let Exit::Return(value, _, frees) | Exit::Yields(value, _, frees) = &mut block.exit {
            value.iter().for_each(|value| self.take(*value));
            *frees = self.list();
            let freed = frees.iter().map(|cell| *cell as usize);
            freed.for_each(|cell| self.cells.remove(cell));
        }
    }
}

/// Gives each return of the function, and each call that replaces its frame,
/// the cells to free there. The last reads are marked.
pub(crate) fn settle(code: &mut Code, flow: &Flow) {
    code.settle_regions();
    let regions = &code.regions;
    let mut start = Places::none(code.cells);
    let mut owns = start.clone();
    for cell in code.owns.iter().map(|&cell| cell as usize) {
        owns.add(cell);
        if cell <= code.params {
            start.add(cell);
        }
    }
    // What the cells hold when each block starts, or `None` before a path to
    // it is found.
    let mut starts = vec![None; code.blocks.len()];
    if let Some(first) = starts.first_mut() {
        *first = Some(start);
    }
    let mut left = vec![0];
    while let Some(at) = left.pop() {
        let (Some(block), Some(Some(cells))) = (code.blocks.get_mut(at), starts.get(at)) else {
            continue;
        };
        let inside = flow.region(at).and_then(|region| regions.get(region));
        let mut holding = Holding {
            cells: cells.clone(),
            owns: &owns,
            region: inside.map(|region| &*region.cells),
        };
        let starts_at = |region: &&Inlined| region.first.0 as usize == at;
        for region in regions.iter().filter(starts_at) {
            region.params.iter().for_each(|param| holding.write(*param));
        }
        holding.block(block);
        for target in flow.next(at) {
            let to = target.0 as usize;
            let Some(known) = starts.get_mut(to) else {
                continue;
            };
            let more = match known {
                Some(known) => known.add_all(&holding.cells),
                None => {
                    *known = Some(holding.cells.clone());
                    true
                }
            };
            if more {
                left.push(to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, FuncId, SymbolId, ValShape};
    use nomi_num::Decimal;
    use nomi_rt::{Halt, Shared, Value};

    use super::*;
    use crate::program::Program;
    use crate::testing::{stepped, Body, Build};

    /// The cells to free at each return of a function, and at each call that
    /// replaces its frame.
    fn freed(program: &Program, func: FuncId) -> Vec<Vec<u32>> {
        let code = Code::link(program, func).unwrap();
        let blocks = code.blocks.iter().flat_map(|block| {
            let calls = block.steps.iter().filter_map(|step| match &step.link {
                Link::Call(calling) if calling.tail => Some(calling.frees.to_vec()),
                _ => None,
            });
            let returns = match &block.exit {
                Exit::Return(_, _, frees) => Some(frees.to_vec()),
                _ => None,
            };
            calls.chain(returns)
        });
        blocks.collect()
    }

    /// Calls `leaves`, a function of `body`, with a value that nothing else
    /// holds but this test, then `other` with its answer, and then `after`. Checks that nothing holds the
    /// value when `after` runs, or when the run is over if it never does.
    /// Answers what `leaves` frees at its ends, and how the run ended.
    fn freed_by(
        body: impl FnOnce(&mut Body<'_>, [SymbolId; 3]),
    ) -> (Vec<Vec<u32>>, Result<String, String>) {
        let mut b = Build::new();
        let names = ["leaves", "after", "other", "start"];
        let [leaves, after, other, start] = names.map(|n| b.symbol(n));
        let [last, _] = [(after, 0), (other, 1)].map(|(sym, params)| {
            b.func(sym, params, false, |f| {
                let (one, two) = (f.int(1), f.int(2));
                let three = f.arith(ArithOp::Add, one, two);
                f.ret(three);
            })
        });
        let id = b.func(leaves, 1, false, |f| body(f, [leaves, after, other]));
        let start = b.func(start, 1, false, |f| {
            let answer = f.call(leaves, &[Temp(1)]);
            f.call(other, &[answer]);
            let answer = f.call(after, &[]);
            f.ret(answer);
        });
        let program = b.program();
        let probe = Shared::new(Decimal::parse_lexeme("1.5").unwrap());
        let held = || Shared::strong_count(&probe) - 1;
        let (mut then, mut at_end) = (None, 0);
        let args = vec![Value::Decimal(probe.clone())];
        let ended = stepped(&program, start, args, |run| {
            if run.stack.nomi().is_some_and(|at| at.func == last) {
                then = then.or(Some(held()));
            }
            at_end = held();
        });
        assert_eq!(then.unwrap_or(at_end), 0);
        let ended = ended.map(|value| format!("{value:?}"));
        let ended = ended.map_err(|halt| match halt {
            Halt::Fault(fault) => fault.to_string(),
            halt => format!("{halt:?}"),
        });
        (freed(&program, id), ended)
    }

    /// Looks at the value and leaves it in its cell.
    fn looks(f: &mut Body<'_>, value: Temp) -> Temp {
        f.equal(ValShape::Decimal, value, value)
    }

    const DONE: &str = "3";

    #[test]
    fn a_return_frees_what_was_only_looked_at() {
        let (frees, ended) = freed_by(|f, _| {
            let same = looks(f, Temp(1));
            f.ret(same);
        });
        assert_eq!(frees, [[1]]);
        assert_eq!(ended.as_deref(), Ok(DONE));
    }

    #[test]
    fn a_return_looks_at_no_cell_that_was_taken_from() {
        let (frees, ended) = freed_by(|f, _| {
            let taken = f.list(&[Temp(1)]);
            f.ret(taken);
        });
        assert_eq!(frees, [[0u32; 0]]);
        assert_eq!(ended.as_deref(), Ok(DONE));
    }

    #[test]
    fn an_early_return_frees_what_the_other_path_takes() {
        for early in [true, false] {
            let (frees, ended) = freed_by(|f, _| {
                let early = f.bool(early);
                let on = f.branch(early);
                let one = f.int(1);
                f.ret(one);
                f.otherwise(on);
                f.ret(Temp(1));
            });
            assert_eq!(frees, [vec![1], vec![]]);
            assert_eq!(ended.as_deref(), Ok(DONE));
        }
    }

    #[test]
    fn a_value_that_one_path_leaves_is_freed_where_the_paths_meet() {
        for takes in [true, false] {
            let (frees, ended) = freed_by(|f, _| {
                let takes = f.bool(takes);
                let other = f.branch(takes);
                f.list(&[Temp(1)]);
                let on = f.again();
                f.otherwise(other);
                looks(f, Temp(1));
                f.jump(on);
                f.otherwise(on);
                let one = f.int(1);
                let last = f.list(&[one]);
                f.ret(last);
            });
            // The List is the cell 2, and the answer of the comparison, whose
            // type the test does not give, the cell 3.
            assert_eq!(frees, [[1, 2, 3]]);
            assert_eq!(ended.as_deref(), Ok(DONE));
        }
    }

    #[test]
    fn a_tail_call_frees_what_it_does_not_pass_on() {
        let (frees, ended) = freed_by(|f, [_, after, _]| {
            looks(f, Temp(1));
            f.tail(after, &[]);
        });
        assert_eq!(frees[0], [1, 2]);
        assert_eq!(ended.as_deref(), Ok(DONE));
    }

    #[test]
    fn a_call_of_itself_frees_what_the_last_pass_made() {
        let (frees, ended) = freed_by(|f, [leaves, after, _]| {
            let one = f.int(1);
            let again = f.equal(ValShape::Iface, Temp(1), one);
            let first = f.branch(again);
            f.tail(after, &[]);
            f.otherwise(first);
            f.list(&[Temp(1)]);
            f.tail(leaves, &[one]);
        });
        // The comparison's answer is the cell 2, and the List the cell 4.
        assert_eq!(frees[2..], [[2, 4], [2, 4]]);
        assert_eq!(ended.as_deref(), Ok(DONE));
    }

    #[test]
    fn a_try_that_leaves_frees_every_cell() {
        let (_, ended) = freed_by(|f, _| {
            let none = f.option(None);
            f.attempt(none, "none");
            f.ret(Temp(1));
        });
        assert_eq!(ended.as_deref(), Ok(DONE));
    }

    #[test]
    fn a_return_after_a_deferred_call_frees_every_cell() {
        let (_, ended) = freed_by(|f, [.., other]| {
            let one = f.int(1);
            f.defer(1, false, other, &[one]);
            let same = looks(f, Temp(1));
            f.ret(same);
        });
        assert_eq!(ended.as_deref(), Ok(DONE));
    }

    #[test]
    fn a_fault_frees_every_cell() {
        let (_, ended) = freed_by(|f, _| {
            looks(f, Temp(1));
            let never = f.unreachable("here");
            f.ret(never);
        });
        assert_eq!(ended, Err("line 1: unreachable: here".to_owned()));
    }
}
