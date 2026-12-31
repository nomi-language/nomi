//! Compiles the grammar's committed parser, `tree-sitter-nomi/src`, for the
//! tests that parse Nomi with it.

use std::path::Path;

fn main() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tree-sitter-nomi/src");
    let files = ["parser.c", "scanner.c"].map(|x| source.join(x));
    for path in files.iter().chain([&source.join("tree_sitter")]) {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    cc::Build::new()
        .include(&source)
        .files(&files)
        // What tree-sitter's generator writes is not ours to correct.
        .warnings(false)
        .compile("tree-sitter-nomi");
}
