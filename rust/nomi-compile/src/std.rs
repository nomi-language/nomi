//! Std's sources, which are in this crate's binary (`build.rs` lists them),
//! and the locale data a program carries.

use std::sync::{Arc, LazyLock};

use nomi_check::source::Sources;
use nomi_locale::Data;
use nomi_project::Manifest;

/// Each module of std, with its text.
const MODULES: &[(&str, &str)] = &include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// Std's files. One is parsed, and its declarations are checked, when a
/// program first reaches it. A program's own files are added to them.
pub fn sources() -> Sources {
    let mut sources = Sources::default();
    sources.add_std(MODULES);
    sources.set_locale_data(locale_data);
    sources.keep_checked();
    sources
}

/// [`sources`], made once for the process.
pub fn shared() -> &'static Sources {
    static STD: LazyLock<Sources> = LazyLock::new(sources);
    &STD
}

/// CLDR's data that every locale's needs, and each locale's.
const LOCALES: [&[u8]; 2] = [
    include_bytes!("../../nomi-locale/data/root.cldr"),
    include_bytes!("../../nomi-locale/data/locales.cldr"),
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
const COLLATION: &[u8] = include_bytes!("../../nomi-locale/data/collation-cjk.cldr");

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

#[cfg(test)]
mod tests {
    use nomi_host::HostFn;
    use nomi_locale::Parts;

    use super::*;

    #[test]
    fn every_module_parses() {
        let std = sources();
        assert_eq!(std.ids().count(), MODULES.len());
        // One that does not has the test panic, and names itself.
        assert!(std.ids().all(|x| !std[x].tree.is_empty()));
    }

    #[test]
    fn what_reads_locale_data_says_which() {
        let std = include_str!("../../nomi-effects/src/crossings.txt").lines();
        let names = std.filter_map(|x| x.split('\t').next());
        let mut count = 0;
        for name in names {
            // The one that acts on a run, too, is not `Localized`.
            let reads = matches!(nomi_host::find(name), Some(HostFn::Localized(_)));
            let reads = reads || name == "phrase/format.load_raw";
            assert_eq!(!Parts::read_by(name).is_empty(), reads, "{name}");
            count += usize::from(reads);
        }
        assert!(count > 30, "{count} functions read locale data");
    }

    #[test]
    fn what_is_said_of_a_program_does_not_depend_on_the_part_it_has_of_std() {
        let text = "fn main()\n    x = Uuid.new()\n    y = uuid.parse(\"x\")\nend\n";
        let said = |takes_part_of_std| {
            let mut sources = sources();
            sources.add("", "main", text).expect("it parses");
            sources.takes_part_of_std = takes_part_of_std;
            let program = nomi_check::check(&sources);
            let said = program.diagnostics.iter();
            let said = said.map(|x| (x.problem.message(&program), x.help.clone()));
            said.collect::<Vec<_>>()
        };
        let part = said(true);
        assert_eq!(part, said(false));
        let help: Vec<_> = part.iter().flat_map(|x| &x.1).collect();
        assert_eq!(help, ["import `std::uuid.Uuid`", "import `std::uuid`"]);
    }
}
