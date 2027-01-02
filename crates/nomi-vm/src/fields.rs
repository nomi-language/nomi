//! Reads a field where it is used. In `a.x * b.x` the multiplication reads
//! both fields out of their records, and no step writes either to a cell first.
//!
//! A read whose place the static type settles (`parts.rs`), of a record, or of
//! a List's element at a position from its start, that
//! something else reads after, is an operand ([`Operand::Field`]). When one
//! step of the same block reads the answer and nothing else does, that step
//! gets the operand, and the read is no step. Any other is a step that only
//! moves the operand's value to a cell. So a field of a field is an operand of
//! an operand, and the record between them is not held for it.
//!
//! The last read of a record stays a step, and so does the last read of a
//! field that an update replaces: each empties what it reads (`live.rs`). A
//! step that only looks at an operand would leave the record in its cell, and
//! a change to what the record holds would copy it meanwhile.
//!
//! A read moves down to the step that uses it only past steps that leave the
//! record as it is: none writes its cell or takes the record or a part of it.
//! That step itself may do neither, since it could do so before it reads the
//! field.

use std::collections::HashMap;

use nomi_image::{FuncId, Temp};

use crate::link::{Code, Link, Operand, Target};

/// A read that waits for the step that uses its answer.
struct Waiting {
    /// The step that it is.
    at: usize,
    operand: Temp,
    /// The cell of the record that it comes from.
    record: usize,
}

/// The cell whose value an operand is.
fn cell(operand: Temp) -> Option<usize> {
    match Operand::of(operand) {
        Operand::Cell(at) | Operand::Last(at) if operand != Temp::NONE => Some(at),
        _ => None,
    }
}

/// Makes operands of the fields that the function `id` reads, whose code this
/// is. The last reads are marked.
pub(crate) fn settle(code: &mut Code, id: FuncId) {
    // How often each cell is written and read. A call writes a parameter's.
    let (mut writes, mut reads) = (vec![0; code.cells], vec![0; code.cells]);
    writes.iter_mut().take(code.params + 1).for_each(|n| *n = 1);
    let count = |of: &mut Vec<usize>, cell: Option<usize>| {
        if let Some(count) = cell.and_then(|cell| of.get_mut(cell)) {
            *count += 1;
        }
    };
    for param in code.regions.iter().flat_map(|region| &region.params) {
        count(&mut writes, cell(*param));
    }
    for block in &mut code.blocks {
        for step in &mut block.steps {
            count(&mut writes, cell(step.dst));
            let read = &mut |operand: &mut Temp| count(&mut reads, cell(*operand));
            step.link.operands(read);
        }
        let read = &mut |operand: &mut Temp| count(&mut reads, cell(*operand));
        block.exit.operands(read);
    }
    let once = |cell: usize| [&writes, &reads].iter().all(|of| of.get(cell) == Some(&1));
    let fields = &mut code.fields;
    for block in &mut code.blocks {
        let mut waiting: HashMap<usize, Waiting> = HashMap::new();
        // The last step that changed what is in each cell.
        let mut changed: HashMap<usize, usize> = HashMap::new();
        let mut used = vec![false; block.steps.len()];
        // Gives an operand that reads the answer of a read the field itself,
        // and answers the cell of the record.
        let mut give = |operand: &mut Temp,
                        changed: &HashMap<usize, usize>,
                        waiting: &mut HashMap<usize, Waiting>| {
            let read = waiting.remove(&cell(*operand)?)?;
            let stands = changed.get(&read.record).is_none_or(|&at| at < read.at);
            stands.then(|| {
                *operand = read.operand;
                used[read.at] = true;
                read.record
            })
        };
        for (at, step) in block.steps.iter_mut().enumerate() {
            if step.link.takes() {
                step.link.operands(&mut |operand| {
                    if let Operand::Last(cell) = Operand::of(*operand) {
                        changed.insert(cell, at);
                    }
                });
            }
            if let Some(record) = step.link.takes_part_of().and_then(cell) {
                changed.insert(record, at);
            }
            let mut record = None;
            // What a function calls itself with is moved from cell to cell.
            let moves = matches!(&step.link, Link::Call(calling) if calling.tail
                && matches!(calling.target, Target::Direct(func) if func == id));
            if !moves {
                step.link.operands(&mut |operand| {
                    record = give(operand, &changed, &mut waiting).or(record);
                });
            }
            let subject = step.link.reads_field_of();
            // A constant is in no cell, and the read of one stays as it is.
            if let Some(record) = subject.and_then(|subject| record.or(cell(subject))) {
                let operand = Operand::field(fields.len());
                let read = std::mem::replace(&mut step.link, Link::Move(operand));
                if let Link::Proj(reading, _) = read {
                    fields.push(*reading);
                }
                if let Some(answer) = cell(step.dst).filter(|&cell| once(cell)) {
                    let read = Waiting {
                        at,
                        operand,
                        record,
                    };
                    waiting.insert(answer, read);
                }
            }
            if let Some(written) = cell(step.dst) {
                changed.insert(written, at);
            }
        }
        block.exit.operands(&mut |operand| {
            give(operand, &changed, &mut waiting);
        });
        let mut used = used.into_iter();
        block.steps.retain(|_| !used.next().unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, ProjKind, Temp, ValShape};

    use crate::concurrency::tests::printed;
    use crate::testing::{operands, Body, Build};

    const P: Temp = Temp(1);

    /// The linked code of a function of a `Point{x, y}`, and what a `main`
    /// prints that shows its answers for a point whose fields are in that
    /// order and for one that has them in the other.
    fn read(body: impl FnOnce(&mut Body<'_>)) -> (Vec<String>, String) {
        let mut b = Build::new();
        let [ty, reads] = ["m.Point", "reads"].map(|n| b.symbol(n));
        let id = b.func(reads, 1, false, body);
        b.struct_typed(id, P, ty, &["x", "y"]);
        let main = b.symbol("main");
        b.func(main, 0, false, |f| {
            let (x, y) = (f.int(7), f.int(4));
            for (names, values) in [(["x", "y"], [x, y]), (["y", "x"], [y, x])] {
                let point = f.structure(ty, &names, &values);
                let answer = f.call(reads, &[point]);
                f.show_debug(answer);
            }
            f.unit();
        });
        let program = b.program();
        (operands(&program, id), printed(&program))
    }

    /// Reads the record after the others do, so that no read of a field is
    /// its last.
    fn ends_with(f: &mut Body<'_>, answer: Temp) {
        f.equal(ValShape::Iface, P, P);
        f.ret(answer);
    }

    #[test]
    fn a_step_reads_the_fields_that_only_it_uses() {
        let (marked, printed) = read(|f| {
            let (x, y) = (f.field(P, "x"), f.field(P, "y"));
            let less = f.arith(ArithOp::Sub, x, y);
            ends_with(f, less);
        });
        assert_eq!(marked, ["1.Field 1.Field 4 1 1! 5 4!"]);
        assert_eq!(printed, "3\n3\n");
    }

    #[test]
    fn the_branch_of_a_block_reads_a_field() {
        let (marked, printed) = read(|f| {
            let (x, y) = (f.field(P, "x"), f.field(P, "y"));
            let less = f.less(x, y);
            let other = f.branch(less);
            f.unit();
            f.otherwise(other);
            let y = f.field(P, "y");
            ends_with(f, y);
        });
        assert_eq!(marked[0], "1.Field 1.Field");
        assert_eq!(printed, "4\n4\n");
    }

    #[test]
    fn a_field_that_is_read_twice_or_last_is_a_step() {
        let (marked, printed) = read(|f| {
            let (x, y) = (f.field(P, "x"), f.field(P, "y"));
            let less = f.arith(ArithOp::Sub, x, y);
            let less = f.arith(ArithOp::Sub, less, x);
            f.ret(less);
        });
        assert_eq!(marked, ["1.Field 2 1! 3 2 3! 4 4! 2! 5 5!"]);
        assert_eq!(printed, "-4\n-4\n");
    }

    #[test]
    fn a_field_is_read_before_its_record_is_given_away() {
        let (marked, printed) = read(|f| {
            let (x, y) = (f.field(P, "x"), f.field(P, "y"));
            let both = f.list(&[P, x]);
            let all = f.list(&[both, y]);
            f.ret(all);
        });
        assert_eq!(marked, ["1.Field 2 1.Field 3 1! 2! 4 4! 3! 5 5!"]);
        let all = |point| format!("[[{point}, 7], 4]\n");
        let want = [all("Point{x: 7, y: 4}"), all("Point{y: 4, x: 7}")];
        assert_eq!(printed, want.concat());
    }

    #[test]
    fn a_field_is_read_before_an_update_of_its_record() {
        let (marked, printed) = read(|f| {
            let y = f.field(P, "y");
            let next = f.update(P, &["x"], &[y]);
            f.ret(next);
        });
        assert_eq!(marked, ["1.Field 2 1! 2! 3 3!"]);
        assert_eq!(printed, "Point{x: 4, y: 4}\nPoint{y: 4, x: 4}\n");
    }

    /// The rest of a List is the last read of it here, so it is a step.
    #[test]
    fn an_element_of_a_list_is_read_where_it_stands() {
        let mut b = Build::new();
        let [reads, main] = ["reads", "main"].map(|n| b.symbol(n));
        let id = b.func(reads, 1, false, |f| {
            let (x, y) = (
                f.proj(ProjKind::Elem, P, "", 0),
                f.proj(ProjKind::Elem, P, "", 1),
            );
            let less = f.arith(ArithOp::Sub, x, y);
            let rest = f.proj(ProjKind::Suffix, P, "", 1);
            let both = f.list(&[less, rest]);
            f.ret(both);
        });
        b.func(main, 0, false, |f| {
            let items = [7, 4, 2].map(|n| f.int(n));
            let items = f.list(&items);
            for _ in 0..2 {
                let answer = f.call(reads, &[items]);
                f.show_debug(answer);
            }
            f.unit();
        });
        let program = b.program();
        let want = ["1.Elem 1.Elem 4 1! 5 4! 5! 6 6!"];
        assert_eq!(operands(&program, id), want);
        assert_eq!(printed(&program), "[3, [4, 2]]\n[3, [4, 2]]\n");
    }

    /// The arguments are moved from cell to cell then (`again.rs`).
    #[test]
    fn a_call_of_the_function_itself_reads_no_field() {
        let mut b = Build::new();
        let [ty, reads, main] = ["m.Point", "reads", "main"].map(|n| b.symbol(n));
        let id = b.func(reads, 2, false, |f| {
            let y = f.field(P, "y");
            let is_y = f.equal(ValShape::Int, y, Temp(2));
            let other = f.branch(is_y);
            f.ret(Temp(2));
            f.otherwise(other);
            let y = f.field(P, "y");
            f.equal(ValShape::Iface, P, P);
            let four = f.int(4);
            let next = f.structure(ty, &["x", "y"], &[four, four]);
            f.tail(reads, &[next, y]);
        });
        b.struct_typed(id, P, ty, &["x", "y"]);
        b.func(main, 0, false, |f| {
            let (x, y) = (f.int(7), f.int(4));
            let point = f.structure(ty, &["x", "y"], &[x, y]);
            let answer = f.call(reads, &[point, x]);
            f.show_debug(answer);
            f.unit();
        });
        let program = b.program();
        let marked = operands(&program, id);
        assert_eq!(marked[0], "1.Field 2");
        assert_eq!(marked[2], "1.Field 5 1 1! 6 c c 7 7! 5! 8 8!");
        assert_eq!(printed(&program), "4\n");
    }

    #[test]
    fn a_read_of_a_constant_stays_as_it_is() {
        let mut b = Build::new();
        let [ty, reads] = ["m.Point", "reads"].map(|n| b.symbol(n));
        let mut one = Temp::NONE;
        let id = b.func(reads, 1, false, |f| {
            one = f.int(1);
            f.field(one, "x");
            let y = f.field(P, "y");
            ends_with(f, y);
        });
        b.struct_typed(id, P, ty, &["x", "y"]);
        b.struct_typed(id, one, ty, &["x", "y"]);
        assert_eq!(operands(&b.program(), id), ["c 2 1 1! 4 1.Field"]);
    }

    #[test]
    fn a_field_of_a_field_is_an_operand() {
        let mut b = Build::new();
        let names = ["m.Inner", "m.Outer", "reads", "main"];
        let [inner, outer, reads, main] = names.map(|n| b.symbol(n));
        let mut middle = Temp::NONE;
        let id = b.func(reads, 1, false, |f| {
            middle = f.field(P, "inner");
            let (n, one) = (f.field(middle, "n"), f.int(1));
            let more = f.arith(ArithOp::Add, n, one);
            ends_with(f, more);
        });
        b.struct_typed(id, P, outer, &["inner"]);
        b.struct_typed(id, middle, inner, &["n"]);
        b.func(main, 0, false, |f| {
            let n = f.int(41);
            let held = f.structure(inner, &["n"], &[n]);
            let holder = f.structure(outer, &["inner"], &[held]);
            let answer = f.call(reads, &[holder]);
            f.show_debug(answer);
            f.unit();
        });
        let program = b.program();
        assert_eq!(operands(&program, id)[0], "1.Field.Field c 4 1 1! 5 4!");
        assert_eq!(printed(&program), "42\n");
    }
}
