//! What a program's CLDR bundle says of locales and currencies.

use std::collections::{BTreeMap, BTreeSet};

/// The minor digits of a currency the bundle names no digits for.
pub(crate) const DEFAULT_CURRENCY_DIGITS: i64 = 2;

/// The records of a CLDR bundle that the functions of this crate read. The
/// bundle is the one an image carries, which internal/cldrdata writes and
/// whose package doc gives the format.
#[derive(Debug, Default)]
pub struct Data {
    pub(crate) parents: BTreeMap<String, String>,
    /// Whether a language in a script that is not its likely one has root as
    /// its parent.
    pub(crate) nonlikely_script_parent: bool,
    pub(crate) currencies: BTreeMap<String, i64>,
    /// The locales the program lists, when the bundle says.
    pub(crate) available: Option<Vec<String>>,
    /// The locales of a browser build whose records are in files of their
    /// own.
    pub(crate) remote: Vec<String>,
    /// The locales the bundle has a section for.
    pub(crate) sections: BTreeSet<String>,
}

impl Data {
    /// Reads a bundle, skipping the records of formatting. An image with no
    /// bundle has an empty one, which reads as empty data.
    pub fn decode(bundle: &[u8]) -> Result<Data, String> {
        const VERSION: &str = "7";
        let mut data = Data::default();
        if bundle.is_empty() {
            return Ok(data);
        }
        let (header, mut rest) = cut(bundle, b'\n');
        if header != format!("nomi-cldr\t{VERSION}").as_bytes() {
            return Err(format!("not a version {VERSION} CLDR blob"));
        }
        let mut released = false;
        let mut n = 1;
        while !rest.is_empty() {
            n += 1;
            let line;
            (line, rest) = cut(rest, b'\n');
            let line = String::from_utf8_lossy(line);
            let fields: Vec<&str> = line.split('\t').collect();
            let bad = |why: String| format!("CLDR blob, line {n}: {why}");
            match fields[..] {
                // A collation table: its last field counts the bytes that
                // follow the line, before a line break of their own.
                ["collation-root" | "collation", .., size] => {
                    let size: usize = size
                        .parse()
                        .ok()
                        .filter(|&size| rest.get(size) == Some(&b'\n'))
                        .ok_or_else(|| bad(format!("bad length of {}", fields[0])))?;
                    rest = &rest[size + 1..];
                }
                _ => {
                    data.record(&fields).map_err(bad)?;
                    released |= fields[0] == "cldr";
                }
            }
        }
        if !released {
            return Err("the data names no CLDR release".to_string());
        }
        Ok(data)
    }

    fn record(&mut self, fields: &[&str]) -> Result<(), String> {
        match *fields {
            ["parent", tag, parent] => {
                self.parents.insert(tag.to_string(), parent.to_string());
            }
            ["parent", ..] => return Err("parent takes two fields".to_string()),
            ["nonlikely-script-parent", parent] => {
                self.nonlikely_script_parent = !parent.is_empty();
            }
            ["currencies", codes] => {
                for code in codes.split(',') {
                    self.currencies
                        .entry(code.to_string())
                        .or_insert(DEFAULT_CURRENCY_DIGITS);
                }
            }
            ["currency-digits", digits, codes] => {
                let digits = digits
                    .parse()
                    .ok()
                    .filter(|digits| *digits >= 0)
                    .ok_or_else(|| format!("bad digits {digits:?}"))?;
                for code in codes.split(',') {
                    self.currencies.insert(code.to_string(), digits);
                }
            }
            ["currency-digits", ..] => {
                return Err("currency-digits takes two fields".to_string());
            }
            ["available", tags] => self.available = Some(tag_list(tags)),
            ["remote", tags] => self.remote = tag_list(tags),
            ["locale", tag] if !tag.is_empty() => {
                self.sections.insert(tag.to_string());
            }
            ["cldr"
            | "nonlikely-script-parent"
            | "currencies"
            | "available"
            | "remote"
            | "locale", ..]
                if fields.len() != 2 || fields[1].is_empty() && fields[0] == "locale" =>
            {
                return Err(format!("{} takes one field", fields[0]));
            }
            _ => {}
        }
        Ok(())
    }
}

/// The tags of a record, which are none when it is empty.
fn tag_list(tags: &str) -> Vec<String> {
    tags.split(',')
        .filter(|_| !tags.is_empty())
        .map(str::to_string)
        .collect()
}

fn cut(s: &[u8], at: u8) -> (&[u8], &[u8]) {
    match s.iter().position(|&b| b == at) {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, b""),
    }
}
