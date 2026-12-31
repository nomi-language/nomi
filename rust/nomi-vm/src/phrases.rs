//! The compiled `phrase` and `noun` tables of a program, which a catalog it
//! loads while it runs is checked against (internal/vm/phrases.go).

use std::collections::BTreeSet;

use nomi_host::PhraseTables;
use nomi_image::{Call, CalleeForm, Func, Image, Instr};

/// The module whose functions a declaration compiles to a call of.
const MODULE: &str = "std/phrase.nomi";

pub(crate) fn tables(image: &Image) -> PhraseTables {
    let [phrases, nouns] = phrase_tables(image);
    PhraseTables::read(&phrases, &nouns)
}

/// The texts that the functions an image carries hand to std's `compiled` and
/// `compiled_noun`: the table of each phrase, and of each noun.
pub fn phrase_tables(image: &Image) -> [Vec<&str>; 2] {
    ["compiled", "compiled_noun"].map(|name| {
        let texts = handed_to(image, name);
        Vec::from_iter(BTreeSet::from_iter(texts))
    })
}

/// The constant second argument of each direct call of std's function `name`.
fn handed_to<'a>(image: &'a Image, name: &str) -> Vec<&'a str> {
    let callees = image.of_std(MODULE, |x| image[x.name] == *name.as_bytes());
    let text = |func: &Func, call: &Call| {
        if call.form != CalleeForm::Direct || !callees.contains(&call.callee?) {
            return None;
        }
        image.string_at(func, *call.args.get(1)?)
    };
    let mut texts = Vec::new();
    if callees.is_empty() {
        return texts;
    }
    for func in &image.funcs {
        for instr in func.blocks.iter().flat_map(|block| block.instrs.iter()) {
            if let Instr::Call(call) = instr {
                texts.extend(text(func, call));
            }
        }
    }
    texts
}
