//! The passes that `nomi test` keeps, so that a test with no effect does not
//! run again while its code is that of a run it passed (vmhost/testpass.go).
//!
//! There is a record for each test file in the artifact cache, of this
//! command's own kind: Go's sums are of Go's encoding of a function, so
//! neither command could use the other's. The record is named by the file and
//! by this build of the command. A pass is three sums: of the code of each
//! function that the test can run, of the lines that it can be given, and of
//! what else its result may depend on. A test that failed or was blocked has
//! none.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use nomi_crypto::sha256;
use nomi_effects::CaseCode;
use nomi_image::TestCase;
use nomi_project::artifacts::Record;
use nomi_project::cache::hex;

/// The tests of a file that a run is to run.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Which {
    /// All but the tests with no effect whose code has not changed.
    #[default]
    ChangedOrEffects,
    All,
    /// All but the tests whose code has not changed.
    Changed,
}

/// How it was decided whether to run a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decided {
    /// It did not run: its code is that of a pass.
    Unchanged,
    Effects,
    /// There is no pass of it.
    New,
    Changed,
    /// Nothing changed but the line of an assertion that a value has.
    Moved,
    /// Every test was asked for.
    All,
}

impl Decided {
    pub fn text(self) -> &'static str {
        match self {
            Decided::Unchanged => "unchanged",
            Decided::Effects => "effects",
            Decided::New => "new",
            Decided::Changed => "changed",
            Decided::Moved => "moved",
            Decided::All => "all",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    functions: String,
    lines: String,
    setting: String,
    /// How many rows of `subtests` it ran.
    pub rows: usize,
}

/// The passes of a test file, by the sums of the tests' names.
pub struct Passes {
    record: Record,
    which: Which,
    /// What the result of each test may depend on beside its code.
    setting: String,
    was: BTreeMap<String, Pass>,
    now: BTreeMap<String, Pass>,
}

/// The directory of the records in the artifact cache.
const KIND: &str = "passes-rs";
/// The first line of a record, which says how the rest is written.
const HEAD: &str = "nomi-rs passes 1";

/// What tells this build of the command from another. Std and the engine are
/// in it.
fn build() -> Option<String> {
    let file = std::env::current_exe().ok()?.metadata().ok()?;
    let made = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{} {}", file.len(), made.as_nanos()))
}

fn sum(of: &str) -> String {
    hex(&sha256(of.as_bytes()))
}

impl Passes {
    /// The passes of `file`, whose tests may each take `limit` and whose
    /// program carries `locales`. None when nothing is to be kept.
    pub fn of(file: &Path, which: Which, limit: Option<Duration>, locales: &str) -> Option<Passes> {
        let key = format!("{HEAD}\n{}\n{}", build()?, file.display());
        let record = Record::of(KIND, key.as_bytes())?;
        let was = read(&record.read().unwrap_or_default()).unwrap_or_default();
        Some(Passes {
            record,
            which,
            setting: format!("{limit:?} {locales}"),
            now: was.clone(),
            was,
        })
    }

    /// Whether to run the test `case`, called `name`, and what a pass of it is.
    /// One that is unchanged has the rows of the pass that is kept.
    pub fn decide(
        &self,
        name: &str,
        case: &TestCase,
        code: &CaseCode,
        is_pure: bool,
    ) -> (Pass, Decided) {
        let clock = case.group.virtual_clock;
        let mut pass = Pass {
            functions: hex(&code.functions),
            lines: hex(&code.lines),
            setting: sum(&format!("{clock} {}", self.setting)),
            rows: 0,
        };
        let decided = match self.was.get(&sum(name)) {
            _ if self.which == Which::All => Decided::All,
            _ if !is_pure && self.which != Which::Changed => Decided::Effects,
            None => Decided::New,
            Some(was) if was.functions != pass.functions => Decided::Changed,
            Some(was) if was.lines != pass.lines => Decided::Moved,
            Some(was) if was.setting != pass.setting => Decided::Changed,
            Some(was) => {
                pass.rows = was.rows;
                Decided::Unchanged
            }
        };
        (pass, decided)
    }

    /// Keeps the pass of the test called `name`, or that it has none.
    pub fn keep(&mut self, name: &str, pass: Option<Pass>) {
        match pass {
            Some(pass) => self.now.insert(sum(name), pass),
            None => self.now.remove(&sum(name)),
        };
    }

    /// Writes the record when it is another, with the passes of the tests that
    /// `names` has, which are all of the file's.
    pub fn store<'n>(mut self, names: impl Iterator<Item = &'n str>) {
        let names: Vec<String> = names.map(sum).collect();
        self.now.retain(|x, _| names.contains(x));
        if self.now != self.was {
            self.record.store(written(&self.now).as_bytes());
        }
    }
}

fn written(passes: &BTreeMap<String, Pass>) -> String {
    let mut out = format!("{HEAD}\n");
    for (name, x) in passes {
        let line = [
            name,
            &x.functions,
            &x.lines,
            &x.setting,
            &x.rows.to_string(),
        ];
        out.push_str(&(line.map(String::as_str).join(" ") + "\n"));
    }
    out
}

/// What [`written`] wrote. None for anything else.
fn read(record: &[u8]) -> Option<BTreeMap<String, Pass>> {
    let mut lines = std::str::from_utf8(record).ok()?.lines();
    if lines.next()? != HEAD {
        return None;
    }
    let pass = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        let [name, functions, lines, setting, rows] = words[..] else {
            return None;
        };
        let pass = Pass {
            functions: functions.to_string(),
            lines: lines.to_string(),
            setting: setting.to_string(),
            rows: rows.parse().ok()?,
        };
        Some((name.to_string(), pass))
    };
    lines.map(pass).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_reads_as_it_was_written() {
        let pass = |rows| Pass {
            functions: sum("a"),
            lines: sum("b"),
            setting: sum("c"),
            rows,
        };
        let all = BTreeMap::from([(sum("adds"), pass(0)), (sum("a b\nc"), pass(9))]);
        let text = written(&all);
        assert_eq!(read(text.as_bytes()), Some(all));
        // A record that is cut short, of another command or none is no record.
        assert_eq!(read(&text.as_bytes()[..text.len() - 12]), None);
        assert_eq!(read(text.replace("passes 1", "passes 2").as_bytes()), None);
        assert_eq!(read(b""), None);
        assert_eq!(read(b"\xff"), None);
    }
}
