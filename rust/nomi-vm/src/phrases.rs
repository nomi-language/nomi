//! The compiled `phrase` and `noun` tables of a program, which a catalog it
//! loads while it runs is checked against (internal/vm/phrases.go).

use std::collections::BTreeSet;

use nomi_host::PhraseTables;
use nomi_image::{Call, CalleeForm, ConstKind, Func, Instr, SymbolId};

use crate::program::Program;

/// The module whose functions a declaration compiles to a call of.
const MODULE: &str = "std/phrase.nomi";

/// The texts that the functions an image carries hand to std's `compiled` and
/// `compiled_noun`.
pub(crate) fn tables(program: &Program) -> PhraseTables {
    let [phrases, nouns] = ["compiled", "compiled_noun"].map(|name| {
        let texts = handed_to(program, &declared(program, name));
        Vec::from_iter(BTreeSet::from_iter(texts))
    });
    PhraseTables::read(&phrases, &nouns)
}

fn is_std(module: &str) -> bool {
    let module = module.replace('\\', "/");
    module
        .strip_suffix(MODULE)
        .is_some_and(|root| root.is_empty() || root.ends_with('/'))
}

/// What names the function `name` of std's module.
fn declared(program: &Program, name: &str) -> Vec<SymbolId> {
    let modules = program.image.modules.iter();
    let funcs = modules
        .filter(|module| is_std(program.str(module.name)))
        .flat_map(|module| module.funcs.iter());
    funcs
        .filter(|&&func| **program.func_name(func) == *name)
        .filter_map(|&func| program.image[func].sym)
        .collect()
}

/// The constant second argument of each direct call of one of `callees`.
fn handed_to<'a>(program: &'a Program, callees: &[SymbolId]) -> Vec<&'a str> {
    let text = |func: &Func, call: &Call| {
        if call.form != CalleeForm::Direct || !callees.contains(&call.callee?) {
            return None;
        }
        let def = func.defs.get(call.args.get(1)?.0 as usize).copied()??;
        match func.instr(def)? {
            Instr::Const(c) if c.kind == ConstKind::String => Some(&**program.str(c.text)),
            _ => None,
        }
    };
    let mut texts = Vec::new();
    if callees.is_empty() {
        return texts;
    }
    for func in &program.image.funcs {
        for instr in func.blocks.iter().flat_map(|block| block.instrs.iter()) {
            if let Instr::Call(call) = instr {
                texts.extend(text(func, call));
            }
        }
    }
    texts
}
