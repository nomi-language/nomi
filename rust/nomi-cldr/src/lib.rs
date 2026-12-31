//! Writes the locale data that the compiler carries, which is in
//! `rust/nomi-locale/data`, from one release of CLDR, [`RELEASE`].
//!
//! # The sources
//!
//! `data` in this crate has what is read of the release, with the Unicode
//! licence it is published under. A build and [`generate`] need no network.
//!
//! - From `cldr-core`, unchanged: `plurals.json`, `ordinals.json`,
//!   `parentLocales.json`, `numberingSystems.json` and
//!   `grammaticalFeatures.json`.
//! - From `cldr-core`, cut to what is read: `currencyData.json`, each
//!   currency's minor digits, the codes that regions have used and those they
//!   use today.
//! - `numbers.json` (`cldr-numbers-full`) and `listPatterns.json`
//!   (`cldr-misc-full`), the file of that name of every locale in one, with the
//!   keys that are read and their values unchanged.
//! - `currencies.json` (`cldr-numbers-full`), `ca-gregorian.json`,
//!   `dateFields.json` and `timeZoneNames.json` (`cldr-dates-full`) and
//!   `units.json` (`cldr-units-full`), put together the same way without the
//!   values that a locale's parent gives it. cldr-json repeats those in every
//!   locale, which is 22 MB for the names of currencies.
//! - `collation/FractionalUCA_SHORT.txt`, unchanged, and
//!   `collation/rules.txt`, the rules of [`COLLATION_TYPES`] in
//!   `common/collation/*.xml`. They are from the release of CLDR itself, since
//!   cldr-json has no collation.
//!
//! # Writing the data
//!
//! From the root of the repository:
//!
//! ```sh
//! cargo run --release --manifest-path rust/Cargo.toml -p nomi-cldr -- generate rust/nomi-cldr/data rust/nomi-locale/data
//! ```
//!
//! `the_data_is_what_the_sources_give` fails while the files are not what that
//! writes. `nomi_locale::Data` has their format.
//!
//! - `root.cldr` has what is of no locale, and the root collation.
//! - `locales.cldr` has a section for each locale, with the records that its
//!   parents do not already give it.
//! - `collation-cjk.cldr` has the tailorings of more than [`LARGE`] bytes,
//!   those of Chinese and Korean. A program carries them only when it lists
//!   those locales.
//!
//! Every plural rule and every pattern must read, or nothing is written.
//!
//! # A new release
//!
//! 1. Unpack the npm packages `cldr-core`, `cldr-numbers-full`,
//!    `cldr-misc-full`, `cldr-dates-full` and `cldr-units-full` of the release,
//!    each in a directory of its name (`cldr-core/package/supplemental/...`),
//!    and CLDR's own release (`common/collation/...`).
//! 2. Change [`RELEASE`].
//! 3. Run `nomi-cldr extract <packages> rust/nomi-cldr/data`, then
//!    `nomi-cldr extract-collation <release> rust/nomi-cldr/data`. Each locale
//!    is a line, so that the difference reads by locale.
//! 4. Write the data, as above.
//! 5. Put the release's `common/uca/CollationTest_CLDR_*_SHORT.txt`, in gzip,
//!    in `tests/conformance`.
//! 6. Compare every collation with ICU's (`tests/icu.rs`).
//!
//! # Collation
//!
//! CLDR writes the order of a language as rules (UTS #35 Part 5), which are
//! about the root order. `collation` compiles them into tables as ICU's
//! `CollationBuilder` does, since CLDR's rules are written for it: the rules put
//! nodes between those of the root's weights, and each node then gets a weight
//! between its neighbours'.

mod collation;
mod extract;
mod locales;
mod source;
mod xml;

use std::collections::BTreeMap;
use std::path::Path;

use nomi_locale::{locale_fallbacks, Data};

pub use collation::{Rules, COLLATION_TYPES};
pub use extract::{extract, extract_collation};
pub use locales::{Records, Sources};
pub use source::{PluralRule, Supplement};

/// The release of CLDR that the sources are from.
pub const RELEASE: &str = "48.2";

/// The size over which a collation table is in `collation-cjk.cldr`.
pub const LARGE: usize = 64 << 10;

/// The files, by their names.
pub type Files = BTreeMap<&'static str, Vec<u8>>;

/// The files of the data that the sources in `dir` give.
pub fn generate(dir: &Path) -> Result<Files, String> {
    let supplement = Supplement::read(dir)?;
    let sources = Sources::read(dir)?;
    let collations = collation::compile(dir)?;

    let mut root = supplement.bundle().into_bytes();
    record(&mut root, "collation-root", &Value::Table(&collations.root));
    Data::decode(&root)?;

    let header = header();
    let (mut locales, mut large) = (header.clone().into_bytes(), header.into_bytes());
    let parents = source::parents(dir)?;
    for tag in sources.tags() {
        let chain = locale_fallbacks(&parents, tag);
        let own = sources.own(tag, &chain);
        let mut own: Vec<(&str, Value)> = own.map(|(k, v)| (k, Value::Fields(v))).collect();
        if let Some(kind) = collations.defaults.get(tag) {
            own.push(("collation-default", Value::Fields(kind)));
        }
        // A locale that has collations and no records (`en-US-POSIX`) is left
        // out, so that `Locale.available` does not have it.
        let tables = collations.tailorings.get(tag).into_iter().flatten();
        let (big, small): (Vec<_>, Vec<_>) = tables.partition(|(_, table)| table.len() > LARGE);
        own.extend(small.iter().map(|(k, table)| (&***k, Value::Table(table))));
        section(&mut locales, tag, own);
        if !big.is_empty() {
            let big = big.iter().map(|(k, table)| (&***k, Value::Table(table)));
            section(&mut large, tag, big.collect());
        }
    }
    let files = Files::from([
        ("root.cldr", root),
        ("locales.cldr", locales),
        ("collation-cjk.cldr", large),
    ]);
    let mut data = Data::default();
    for (name, file) in files.iter().rev() {
        data.read(file).map_err(|why| format!("{name}: {why}"))?;
    }
    Ok(files)
}

/// Writes the files that the sources in `from` give to `to`.
pub fn write(from: &Path, to: &Path) -> Result<(), String> {
    for (name, file) in generate(from)? {
        save(&to.join(name), &file)?;
    }
    Ok(())
}

/// The lines that a file of the data starts with.
fn header() -> String {
    let format = nomi_locale::FORMAT_VERSION;
    format!("nomi-cldr\t{format}\ncldr\t{RELEASE}\n")
}

/// What follows the key of a record.
enum Value<'a> {
    Fields(&'a str),
    Table(&'a [u8]),
}

fn record(out: &mut Vec<u8>, key: &str, value: &Value) {
    match value {
        Value::Fields(fields) => out.extend(format!("{key}\t{fields}").bytes()),
        Value::Table(table) => {
            out.extend(format!("{key}\t{}\n", table.len()).bytes());
            out.extend(*table);
        }
    }
    out.push(b'\n');
}

fn section(out: &mut Vec<u8>, tag: &str, mut records: Vec<(&str, Value)>) {
    record(out, "locale", &Value::Fields(tag));
    records.sort_by_key(|(key, _)| *key);
    for (key, value) in &records {
        record(out, key, value);
    }
}

fn load(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|why| format!("{}: {why}", path.display()))
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|why| format!("{}: {why}", path.display()))
}
