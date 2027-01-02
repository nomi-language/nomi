//! Std's sources, which are in this crate's binary (`build.rs` lists them),
//! and the locale data a program carries.

use std::sync::{Arc, LazyLock};

use nomi_check::source::Sources;
use nomi_locale::{Carried, Data, Selection};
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
    match manifest.and_then(Manifest::carried_locales) {
        Some(_) => locales_read(manifest, &[], &Selection::WHOLE),
        None => every_locale(),
    }
}

/// Every locale's data, with the tables that only a program that lists locales
/// carries.
fn listed_data() -> &'static Data {
    static ALL: LazyLock<Data> = LazyLock::new(|| {
        let mut data = Data::decode(&every_locale()).unwrap_or_default();
        // The bundle is this repository's own, as the others are.
        let _ = data.read(COLLATION);
        data
    });
    &ALL
}

/// The part of [`locales_of`] that a program reads which reads what `of` says,
/// without that of the `remote` locales, which are in files.
pub fn locales_read(manifest: Option<&Manifest>, remote: &[String], of: &Selection) -> Vec<u8> {
    let listed = manifest.and_then(|x| Some((x.carried_locales()?, &x.source_locale)));
    match listed {
        Some((locales, source)) => {
            let listed = Carried::Listed {
                locales: &locales,
                source,
                remote,
            };
            listed_data().cut(listed, of)
        }
        None => locale_data().cut(Carried::Every, of),
    }
}

/// The same part of the data of `locales`, as a file of a browser build has it.
pub fn locales_of_a_file(locales: &[String], of: &Selection) -> Vec<u8> {
    listed_data().cut(Carried::File(locales), of)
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
    use ::std::collections::BTreeSet;

    use nomi_build::input::Checker;
    use nomi_build::Builder;
    use nomi_host::HostFn;
    use nomi_locale::Parts;

    use super::*;
    use crate::world::World;

    #[test]
    fn every_module_parses() {
        let std = sources();
        assert_eq!(std.ids().count(), MODULES.len());
        // One that does not has the test panic, and names itself.
        assert!(std.ids().all(|x| !std[x].tree.is_empty()));
    }

    /// The `host fn`s that no program calls. Most are of the bodies that
    /// std::iter gives its functions, which operations of the machine's stand
    /// for. The builder makes an instruction of `update`, and the compiler reads
    /// a `check`'s expression itself.
    const NOT_CALLED: [&str; 17] = [
        "iter.chunk_by_each?",
        "iter.chunks_each?",
        "iter.cycle_each?",
        "iter.drop_each?",
        "iter.drop_while_each?",
        "iter.filter_each?",
        "iter.flat_map_each?",
        "iter.from_each?",
        "iter.iterate_each?",
        "iter.map_each?",
        "iter.repeat_each?",
        "iter.take_each?",
        "iter.take_while_each?",
        "iter.with_index_each?",
        "iter.zip_each?",
        "structs.update",
        "testing.check",
    ];

    /// A `host fn` that nothing answers would fail the program that calls it, and
    /// say nothing before.
    #[test]
    fn something_answers_every_host_function() {
        let mut sources = sources();
        sources.takes_part_of_std = false;
        let entry = sources.add("", "main", "fn main()\nend\n");
        sources.entry = Some(entry.expect("it parses"));
        let program = nomi_check::check(&sources);
        let name = |_| "main.nomi".to_string();
        let world = World::new(&sources, program, &name, "").expect("std is sound");
        let builder = Builder::new(&world);
        let all = world.tables().fns();
        // As many are read as a search of std's text finds.
        let written = MODULES.iter().flat_map(|x| x.1.lines());
        let is_host = |x: &&str| {
            let x = x.trim_start();
            let x = x.strip_prefix("pub ").unwrap_or(x);
            x.starts_with("host fn ")
        };
        let read = all.iter().filter(|x| x.host).count();
        assert_eq!(read, written.filter(is_host).count());
        let names = all.iter().filter_map(|x| builder.host_function(x));
        let lacks: BTreeSet<_> = names.filter(|x| !nomi_vm::is_answered(x)).collect();
        assert_eq!(lacks, BTreeSet::from(NOT_CALLED.map(str::to_string)));
    }

    #[test]
    fn what_reads_locale_data_says_which() {
        let std = include_str!("../../nomi-effects/src/crossings.txt").lines();
        let names = std.filter_map(|x| x.split('\t').next());
        let mut count = 0;
        for name in names {
            // Those that act on a run, too, are not `Localized`.
            let reads = matches!(nomi_host::find(name), Some(HostFn::Localized(_)));
            let act = ["phrase/format.load_raw", "locale.locale_load_raw"];
            let reads = reads || act.contains(&name);
            assert_eq!(!Parts::read_by(name).is_empty(), reads, "{name}");
            count += usize::from(reads);
        }
        assert!(count > 30, "{count} functions read locale data");
    }

    #[test]
    fn what_is_said_of_a_program_does_not_depend_on_the_part_it_has_of_std() {
        let said = |text, takes_part_of_std| {
            let mut sources = sources();
            sources.add("", "main", text).expect("it parses");
            sources.takes_part_of_std = takes_part_of_std;
            let program = nomi_check::check(&sources);
            let said = program.diagnostics.iter();
            let said = said.map(|x| (x.problem.message(&program), x.help.clone()));
            said.collect::<Vec<_>>()
        };
        let text = "fn main()\n    x = Uuid.new()\n    y = uuid.parse(\"x\")\nend\n";
        let part = said(text, true);
        assert_eq!(part, said(text, false));
        let help: Vec<_> = part.iter().flat_map(|x| &x.1).collect();
        assert_eq!(help, ["import `std::uuid.Uuid`", "import `std::uuid`"]);
        // The impl is in std::json, which nothing here imports.
        let text = "fn main()\n    _ = Int.to_json(1)\nend\n";
        let part = said(text, true);
        assert_eq!(part, said(text, false));
        let texts: Vec<_> = part.iter().map(|x| &x.0).collect();
        assert_eq!(texts, ["type 'Int' has no member 'to_json'"]);
    }
}
