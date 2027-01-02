//! What a function that calls itself last does in the place of the call: a
//! Nomi loop.
//!
//! The frame is the callee's already, so the call only gives the parameters'
//! cells their next values and starts the first block again. The moves are
//! settled when the function links: a parameter that keeps its value has none,
//! and each of the others is written once nothing reads what it had.

use std::collections::HashSet;

use nomi_image::Temp;

use crate::link::Operand;

/// The function's call of itself.
pub(crate) struct Again {
    pub(crate) moves: Box<[Move]>,
    /// The cells to free what they hold: those that do when the arguments are
    /// read, but for the parameters, which hold the next values.
    pub(crate) frees: Box<[u32]>,
}

impl Again {
    /// What a call with these arguments does, when these cells hold something
    /// to free after the arguments are read.
    pub(crate) fn new(args: &[Temp], holding: &[u32]) -> Again {
        let others = holding.iter().filter(|&&cell| cell as usize > args.len());
        Again {
            moves: moves(args),
            frees: others.copied().collect(),
        }
    }
}

/// One parameter's next value.
pub(crate) struct Move {
    pub(crate) from: Temp,
    /// The parameter's cell.
    pub(crate) to: u32,
}

/// The cell that no step reads, where a value waits whose own cell is written
/// first.
const SPARE: Temp = Temp::NONE;

fn cell(operand: Temp) -> Option<u32> {
    match Operand::of(operand) {
        Operand::Cell(at) | Operand::Last(at) => Some(at as u32),
        // No call of the function itself has a field (`fields.rs`).
        Operand::Constant(_) | Operand::Field(_) => None,
    }
}

/// The moves that give the parameters these arguments. Nothing of the frame
/// is read after them but the parameters.
fn moves(args: &[Temp]) -> Box<[Move]> {
    let (kept, mut left): (Vec<_>, Vec<_>) = args
        .iter()
        .zip(1..)
        .map(|(&from, to)| Move { from, to })
        .partition(|m| cell(m.from) == Some(m.to));
    let mut moves = Vec::new();
    while let Some(first) = left.first() {
        let is_read = |at| left.iter().any(|m| cell(m.from) == Some(at));
        if let Some(next) = left.iter().position(|m| !is_read(m.to)) {
            moves.push(left.remove(next));
            continue;
        }
        // Each cell is read by a move of another. One value waits.
        let waits = Temp(first.to);
        for m in &mut left {
            if cell(m.from) == cell(waits) {
                m.from = SPARE;
            }
        }
        moves.push(Move {
            from: waits,
            to: SPARE.0,
        });
    }
    // The last read of a cell takes its value, unless the parameter keeps it.
    let mut read: HashSet<u32> = kept.iter().map(|m| m.to).collect();
    for m in moves.iter_mut().rev() {
        if let Some(at) = cell(m.from) {
            m.from = match read.insert(at) {
                true => Operand::last(Temp(at)),
                false => Temp(at),
            };
        }
    }
    moves.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The moves of these arguments, as `to<from`, with `!` for a read that
    /// takes the value. A negative number is a constant.
    fn show(args: &[i32]) -> String {
        let operand = |&n: &i32| match u32::try_from(n) {
            Ok(at) => Temp(at),
            Err(_) => Operand::constant(0),
        };
        let args: Vec<Temp> = args.iter().map(operand).collect();
        let moves = moves(&args);
        let shown = moves.iter().map(|m| {
            let from = match Operand::of(m.from) {
                Operand::Constant(_) => "c".to_owned(),
                Operand::Cell(at) => at.to_string(),
                Operand::Last(at) => format!("{at}!"),
                Operand::Field(at) => format!("field {at}"),
            };
            format!("{}<{from}", m.to)
        });
        shown.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_parameter_that_keeps_its_value_is_not_moved() {
        assert_eq!(show(&[1, 2, 3]), "");
        assert_eq!(show(&[4, 2, 5]), "1<4! 3<5!");
        // The second reads the first, which keeps its value.
        assert_eq!(show(&[1, 1]), "2<1");
    }

    #[test]
    fn a_parameter_is_written_after_the_last_read_of_it() {
        assert_eq!(show(&[2, 3, -1]), "1<2! 2<3! 3<c");
        assert_eq!(show(&[4, 1]), "2<1! 1<4!");
        assert_eq!(show(&[4, 4]), "1<4 2<4!");
    }

    #[test]
    fn parameters_that_trade_places_go_by_the_spare_cell() {
        assert_eq!(show(&[2, 1]), "0<1! 1<2! 2<0!");
        assert_eq!(show(&[2, 3, 1, 1]), "4<1 0<1! 1<2! 2<3! 3<0!");
    }
}
