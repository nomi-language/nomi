//! What a reader of an image finds in it by name, and by the instruction that
//! wrote a temporary.

use std::collections::HashSet;

use crate::image::Image;
use crate::model::*;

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

impl Func {
    /// The instruction that writes `temp`.
    pub fn writer_of(&self, temp: Temp) -> Option<&Instr> {
        self.instr(self.defs.get(temp.0 as usize).copied()??)
    }
}
