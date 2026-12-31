//! The locale data of the programs that a file of cases names, for the tests
//! of this crate and of `nomi-phrase`.

use std::path::Path;
use std::sync::LazyLock;

use nomi_locale::{locale_available, Data};

use crate::json::Json;

/// CLDR's data of every locale, whose first two files make the image of a
/// program that lists no locales. The third is what only a program that lists
/// Chinese or Korean carries.
static CLDR: LazyLock<[Vec<u8>; 3]> = LazyLock::new(|| {
    ["root", "locales", "collation-cjk"].map(|name| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../internal/cldrfull");
        let path = dir.join(name).with_extension("cldr");
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    })
});

fn every(files: &[Vec<u8>]) -> Data {
    let mut data = Data::default();
    for file in files {
        data.read(file).expect("the repository's own data");
    }
    data
}

/// The data of the program that a line describes: the `bundle` of its image,
/// or the `locales` it lists and its `source` locale, or neither for a program
/// that lists none. The image that Go writes of one that lists none says that
/// it lists every locale CLDR has, and so this data does.
pub fn program(line: &Json) -> Data {
    static LISTED: LazyLock<Data> = LazyLock::new(|| every(&*CLDR));
    let text = |x: &Json| String::from_utf8(x.bytes()).expect("UTF-8");
    let bundle = match (line.get("bundle"), line.get("locales")) {
        (Some(bundle), _) => bundle.bytes(),
        (_, Some(locales)) => {
            let locales: Vec<String> = locales.list().iter().map(text).collect();
            LISTED.select(&locales, &line.get("source").map(text).unwrap_or_default())
        }
        _ => {
            let mut data = every(&CLDR[..2]);
            // What the format is, and which release of CLDR the data is of.
            let mut bundle: Vec<u8> = CLDR[0]
                .split_inclusive(|&b| b == b'\n')
                .take(2)
                .flatten()
                .copied()
                .collect();
            let all = locale_available(&data).join(",");
            bundle.extend(format!("available\t{all}\n").as_bytes());
            data.read(&bundle).expect("a list of locales");
            return data;
        }
    };
    Data::decode(&bundle).expect("a bundle")
}
