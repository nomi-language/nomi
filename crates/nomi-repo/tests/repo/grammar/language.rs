//! The grammar's parser, compiled from `tree-sitter-nomi/src` by `build.rs`.

use tree_sitter::ffi::TSLanguage;
use tree_sitter::Language;

extern "C" {
    fn tree_sitter_nomi() -> *const TSLanguage;
}

/// The language that the committed `parser.c` has.
pub fn nomi() -> Language {
    // SAFETY: `tree_sitter_nomi` is what tree-sitter's generator wrote at the
    // end of `parser.c`. It has no parameter and answers the address of a
    // `TSLanguage` that is constant, so it lives as long as the tests do. What
    // is trusted is that generated code, and the scanner written by hand in
    // `scanner.c` that it calls while it parses.
    unsafe { Language::from_raw(tree_sitter_nomi()) }
}
