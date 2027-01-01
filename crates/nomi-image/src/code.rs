//! What a function is, without where it is: what says that two functions of two
//! images are the same code.

use std::collections::{HashMap, HashSet};

use crate::image::Image;
use crate::model::*;
use crate::wire::{List, Wire, Writer};

/// Numbers the entries of one of the image's lists in the order that a
/// function's code names them.
#[derive(Default)]
pub(crate) struct Numbers {
    of: HashMap<u32, u32>,
    order: Vec<u32>,
    /// How many of `order` were taken by [`Numbers::next`].
    taken: usize,
}

impl Numbers {
    pub fn of(&mut self, id: u32) -> u32 {
        *self.of.entry(id).or_insert_with(|| {
            self.order.push(id);
            self.order.len() as u32 - 1
        })
    }

    /// The next entry that was named and whose content is not written.
    pub fn next(&mut self) -> Option<u32> {
        let id = self.order.get(self.taken).copied();
        self.taken += usize::from(id.is_some());
        id
    }

    /// Each entry that was named.
    pub fn all(&self) -> &[u32] {
        &self.order
    }

    pub fn has(&self, id: u32) -> bool {
        self.of.contains_key(&id)
    }

    /// Has [`Numbers::all`] in the order of the list.
    pub fn sort(&mut self) {
        self.order.sort_unstable();
    }
}

/// The entries that are named, for each list of the image.
#[derive(Default)]
pub(crate) struct Named {
    pub strings: Numbers,
    pub symbols: Numbers,
    pub tables: Numbers,
    pub val_types: Numbers,
    pub types: Numbers,
    pub funcs: Numbers,
    /// Nothing that [`bare`] keeps names one.
    pub instrs: Numbers,
    /// Each temporary, as often as it is written.
    pub temps: Vec<Temp>,
    /// Whether a position names its file.
    pub files: bool,
}

/// The code of `func`, for a comparison: its instructions with the name and
/// the linkage name of each symbol, the types it holds, and the functions it
/// makes values of.
///
/// No position is in it, no line that a field holds, and nothing that only a
/// debugger reads. Nor is the name of a parameter or of a local, which may
/// spell a position. So code that only moved is the same bytes, and so is the
/// same code in another image.
pub fn code_of(image: &Image, func: FuncId) -> Vec<u8> {
    let mut w = Writer::of_code();
    func.write(&mut w);
    let mut locals = HashSet::new();
    while let Some(named) = &mut w.named {
        // Each content has its list's number before it.
        if let Some(id) = named.funcs.next() {
            let func = bare(&image.funcs[id as usize]);
            locals.extend(declared(&func).filter(|&x| image[image[x].link].is_empty()));
            w.uv(1);
            func.write(&mut w);
        } else if let Some(id) = named.val_types.next() {
            w.uv(2);
            image.val_types[id as usize].write(&mut w);
        } else if let Some(id) = named.types.next() {
            w.uv(3);
            image.types[id as usize].write(&mut w);
        } else if let Some(id) = named.symbols.next() {
            w.uv(4);
            if !locals.contains(&SymbolId(id)) {
                image.symbols[id as usize].write(&mut w);
            }
        } else if let Some(id) = named.strings.next() {
            w.uv(5);
            image.strings[id as usize].write(&mut w);
        } else {
            break;
        }
    }
    w.out
}

/// The parameters of `func` and the names it binds.
fn declared(func: &Func) -> impl Iterator<Item = SymbolId> + '_ {
    let instrs = func.blocks.iter().flat_map(|x| x.instrs.iter());
    let bound = instrs.filter_map(|x| match x {
        Instr::Bind(x) => Some(x.sym),
        _ => None,
    });
    func.params.iter().map(|x| x.sym).chain(bound)
}

/// `func` without what a debugger reads, and without `defs`, which its
/// instructions say.
fn bare(func: &Func) -> Func {
    let mut func = Func {
        defs: List::NIL,
        vars: List::NIL,
        pipes: List::NIL,
        ..func.clone()
    };
    let blocks = std::mem::replace(&mut func.blocks, List::NIL);
    let blocks = blocks.iter().map(|block| {
        let instrs = block.instrs.iter().cloned().map(|x| match x {
            Instr::Subtests(x) => Instr::Subtests(Subtests { name_line: 0, ..x }),
            x => x,
        });
        Block {
            instrs: instrs.collect::<Vec<_>>().into(),
            stmts: List::NIL,
            ..block.clone()
        }
    });
    func.blocks = blocks.collect::<Vec<_>>().into();
    func
}
