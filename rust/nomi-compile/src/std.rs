//! Std's sources, which are in this crate's binary (`build.rs` lists them),
//! and the locale data a program carries when it lists no locales.

use nomi_check::source::Sources;
use nomi_syntax::diagnostic::Failure;

/// Each module of std, with its text.
const MODULES: &[(&str, &str)] = &include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// Std's files, parsed. A program's own are added to them.
pub fn sources() -> Result<Sources, Failure> {
    let mut sources = Sources::default();
    for (module, text) in MODULES {
        sources.add("std", module, text)?;
    }
    Ok(sources)
}

/// CLDR's data that every locale's needs, and each locale's.
const LOCALES: [&[u8]; 2] = [
    include_bytes!("../../../internal/cldrfull/root.cldr"),
    include_bytes!("../../../internal/cldrfull/locales.cldr"),
];

/// Every locale's data, as an image carries it.
pub fn every_locale() -> Vec<u8> {
    let [root, locales] = LOCALES;
    // Each starts with the same line, which says what the format is.
    let line = locales.iter().position(|&b| b == b'\n');
    let rest = line.map_or(locales, |at| &locales[at + 1..]);
    [root, rest].concat()
}
