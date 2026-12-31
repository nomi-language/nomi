//! Whether a program reads what is held at a tick, as a game does (`ReadsInput`
//! in vmhost/display.go). The picture of a game has no grid and no slider.

use nomi_check::arena::FileId;
use nomi_check::program::{Means, Program};
use nomi_check::source::Sources;
use nomi_syntax::ast::{FieldAccess, NodeKind, StructPatternField};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

const CANVAS: &str = "std/canvas";

/// Whether a file that is not std's reads a field of std::canvas's `Input`, in
/// an access or in a pattern that does not pass over it, or calls
/// `canvas.next_input`. A program that hands its `Input` on without a look at
/// it does neither.
pub fn is_read(program: &Program, sources: &Sources) -> bool {
    let Some(canvas) = sources.ids().find(|&x| &*sources[x].module == CANVAS) else {
        return false;
    };
    let of_input = |x: &NodeKind| matches!(x, NodeKind::StructDef(x) if &*x.name == "Input");
    let input = sources[canvas].tree.iter().find(|x| of_input(&x.kind));
    let Some(input) = input.map(|x| x.head.span) else {
        return false;
    };
    let reads = |file: FileId, pos: Pos| match program.uses.get(&(file, pos)).map(|x| x.means) {
        Some(Means::Field { file, pos, .. }) => {
            file == canvas && (input.start..input.end).contains(&pos)
        }
        Some(Means::Decl(x)) => {
            let decl = &program.decls[x];
            decl.file == canvas && program.text(decl.name) == "next_input"
        }
        _ => false,
    };
    let mut is_read = false;
    for file in sources.ids().filter(|&x| !sources.is_std(x)) {
        walk(sources[file].tree.view(), &mut |_, shape| {
            let at = if let Some(x) = cast::<FieldAccess>(shape) {
                Some(x.field.head.pos)
            } else if let Some(x) = cast::<StructPatternField>(shape) {
                let is_passed = |x: &NodeKind| matches!(x, NodeKind::WildcardPattern(_));
                let is_passed = x.pattern.as_ref().is_some_and(|x| is_passed(&x.kind));
                (!is_passed).then_some(x.name_pos)
            } else {
                None
            };
            is_read = is_read || at.is_some_and(|at| reads(file, at));
            !is_read
        });
    }
    is_read
}
