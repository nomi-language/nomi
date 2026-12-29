//! Std's sources, which are in this crate's binary (`build.rs` lists them),
//! and the locale data a program carries.

use std::sync::{Arc, LazyLock};

use nomi_check::source::Sources;
use nomi_locale::Data;
use nomi_project::Manifest;
use nomi_syntax::diagnostic::Failure;

/// Each module of std, with its text.
const MODULES: &[(&str, &str)] = &include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// Std's files, parsed, with what a check finds of their declarations. A
/// program's own are added to them.
pub fn sources() -> Result<Sources, Failure> {
    let mut sources = Sources::default();
    sources.add_all("std", MODULES)?;
    sources.set_locale_data(locale_data);
    sources.keep_checked();
    Ok(sources)
}

/// [`sources`], made once for the process.
pub fn shared() -> Result<&'static Sources, &'static Failure> {
    static STD: LazyLock<Result<Sources, Failure>> = LazyLock::new(sources);
    STD.as_ref()
}

/// CLDR's data that every locale's needs, and each locale's.
const LOCALES: [&[u8]; 2] = [
    include_bytes!("../../../internal/cldrfull/root.cldr"),
    include_bytes!("../../../internal/cldrfull/locales.cldr"),
];

/// Every locale's data, as an image carries it.
fn every_locale() -> Vec<u8> {
    let [root, locales] = LOCALES;
    // Each starts with the same line, which says what the format is.
    let line = locales.iter().position(|&b| b == b'\n');
    let rest = line.map_or(locales, |at| &locales[at + 1..]);
    [root, rest].concat()
}

/// The large collation tables, of Chinese and Korean, which only a program
/// that lists those locales carries.
const COLLATION: &[u8] = include_bytes!("../../../internal/cldrfull/collation-cjk.cldr");

/// The data that the image of a program with this manifest carries: what the
/// locales that it lists reach, or every locale's when it lists none.
pub fn locales_of(manifest: Option<&Manifest>) -> Vec<u8> {
    static ALL: LazyLock<Data> = LazyLock::new(|| {
        let mut data = Data::decode(&every_locale()).unwrap_or_default();
        // The bundle is this repository's own, as the others are.
        let _ = data.read(COLLATION);
        data
    });
    let listed = manifest.and_then(|x| Some((x.carried_locales()?, &x.source_locale)));
    match listed {
        Some((locales, source)) => ALL.select(&locales, source),
        None => every_locale(),
    }
}

/// Every locale's data, read. None is missing: a test holds the reader to
/// these files.
pub fn locale_data() -> &'static Data {
    static_locale_data()
}

/// [`locale_data`], for what holds it.
pub fn shared_locale_data() -> Arc<Data> {
    Arc::clone(static_locale_data())
}

fn static_locale_data() -> &'static Arc<Data> {
    static ALL: LazyLock<Arc<Data>> =
        LazyLock::new(|| Arc::new(Data::decode(&every_locale()).unwrap_or_default()));
    &ALL
}
