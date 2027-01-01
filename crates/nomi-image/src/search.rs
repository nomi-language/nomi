//! What a reader of an image finds in it by name, and by the instruction that
//! wrote a temporary.

use std::collections::HashSet;

use crate::image::Image;
use crate::model::*;
use crate::wire::List;

impl Image {
    /// The functions of std's file `file` (`std/phrase.nomi`) that `is` says, by
    /// what names each. A file is known by the end of its path, since an image
    /// may have std's own directory before it.
    pub fn of_std(&self, file: &str, is: impl Fn(&Symbol) -> bool) -> HashSet<SymbolId> {
        let is_it = |module: &&Module| {
            let name = String::from_utf8_lossy(&self[module.name]).replace('\\', "/");
            let root = name.strip_suffix(file);
            root.is_some_and(|x| x.is_empty() || x.ends_with('/'))
        };
        let modules = self.modules.iter().filter(is_it);
        let symbols = modules.flat_map(|x| x.funcs.iter().filter_map(|&x| self[x].sym));
        symbols.filter(|&x| is(&self[x])).collect()
    }

    /// The String that `temp` is, when an instruction of `func` says it.
    pub fn string_at(&self, func: &Func, temp: Temp) -> Option<&str> {
        match func.writer_of(temp)? {
            Instr::Const(x) if x.kind == ConstKind::String => {
                std::str::from_utf8(&self[x.text]).ok()
            }
            _ => None,
        }
    }
}

/// The first instruction of these blocks that writes each temporary:
/// [`Func::defs`].
pub fn first_writers(blocks: &[Block], temps: usize) -> List<Option<InstrId>> {
    let mut out = vec![None; temps];
    let instrs = blocks.iter().flat_map(|b| b.instrs.iter());
    for (id, instr) in instrs.enumerate() {
        if let Some(def) = written(instr).and_then(|t| out.get_mut(t.0 as usize)) {
            def.get_or_insert(InstrId(id as u32));
        }
    }
    List::from(out)
}

/// The temporary that an instruction writes.
pub fn written(instr: &Instr) -> Option<Temp> {
    let t = match instr {
        Instr::Arith(i) => i.dst,
        Instr::Call(i) => i.dst,
        Instr::Concat(i) => i.dst,
        Instr::FuncValue(i) => i.dst,
        Instr::Assert(i) => i.dst,
        Instr::Iter(i) => i.dst,
        Instr::Compare(i) => i.dst,
        Instr::Const(i) => i.dst,
        Instr::Bind(i) => i.dst,
        Instr::Match(i) => i.dst,
        Instr::Not(i) => i.dst,
        Instr::Proj(i) => i.dst,
        Instr::Make(i) => i.dst,
        Instr::Slot(i) => i.slot,
        Instr::Ref(i) => i.dst,
        Instr::Copy(i) => i.dst,
        Instr::Render(i) => i.dst,
        Instr::Todo(i) => i.dst,
        Instr::CtlRead(i) => i.dst,
        Instr::Unreachable(i) => i.dst,
        Instr::Defer(_)
        | Instr::RunDefer(_)
        | Instr::Record(_)
        | Instr::NoMatch(_)
        | Instr::Store(_)
        | Instr::Try(_)
        | Instr::Subtests(_) => return None,
    };
    (t != Temp::NONE).then_some(t)
}

impl Func {
    /// The instruction that writes `temp`.
    pub fn writer_of(&self, temp: Temp) -> Option<&Instr> {
        self.instr(self.defs.get(temp.0 as usize).copied()??)
    }
}
