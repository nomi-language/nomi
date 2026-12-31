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
//!
//! A pass also names the program that it is of ([`super::kept`]). While that is
//! the same so are the three, and nothing has to be compiled to compare them.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use nomi_crypto::sha256;
use nomi_effects::CaseCode;
use nomi_image::TestCase;
use nomi_project::artifacts::{build, Record};
use nomi_project::cache::hex;

use super::kept::UNREADABLE;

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
    /// The sum of the program and of the time limit that it was last found
    /// to be a pass of, or nothing when that program says something of itself.
    of: String,
    pub has_effects: bool,
    /// How many rows of `subtests` it ran.
    pub rows: usize,
}

/// The passes of a test file, by the sums of the tests' names.
pub struct Passes {
    record: Record,
    which: Which,
    /// What the result of each test may depend on beside its code.
    setting: String,
    limit: Option<Duration>,
    /// What [`Pass::of`] is of a pass of this run.
    of: String,
    was: BTreeMap<String, Pass>,
    now: BTreeMap<String, Pass>,
}

/// The directory of the records in the artifact cache.
const KIND: &str = "passes-rs";
/// The first line of a record, which says how the rest is written.
const HEAD: &str = "nomi-rs passes 2";

fn sum(of: &str) -> String {
    hex(&sha256(of.as_bytes()))
}

impl Passes {
    /// The passes of `file`, whose tests may each take `limit` and whose
    /// program carries `locales`. None when nothing is to be kept.
    pub fn of(file: &Path, which: Which, limit: Option<Duration>, locales: &str) -> Option<Passes> {
        let key = format!("{HEAD}\n{}\n{}", build()?, file.display());
        let record = Record::of(KIND, key.as_bytes(), format!("{} (passes)", file.display()))?;
        let was = { record.read() }.and_then(|x| read(&x).ok_or(UNREADABLE.to_string()));
        record.log(&match &was {
            Ok(_) => "found".to_string(),
            Err(why) => format!("none: {why}"),
        });
        let was = was.unwrap_or_default();
        Some(Passes {
            record,
            which,
            setting: format!("{limit:?} {locales}"),
            limit,
            of: String::new(),
            now: was.clone(),
            was,
        })
    }

    /// Says that what passes now is of the program with the sum `program`.
    pub fn are_of(&mut self, program: &str) {
        self.of = self.of_program(program);
    }

    fn of_program(&self, program: &str) -> String {
        sum(&format!("{program} {:?}", self.limit))
    }

    /// Says `what` came of the record ([`Record::log`]).
    pub fn log(&self, what: &str) {
        self.record.log(what);
    }

    /// The pass of the test called `name` in the program with the sum
    /// `program`, when the test does not run, or why there is none. Its code is
    /// that of the pass, since the pass is of that program.
    pub fn unchanged(&self, name: &str, program: &str) -> Result<&Pass, String> {
        let Some(pass) = self.was.get(&sum(name)) else {
            return Err(format!("{name} has no stored pass"));
        };
        if pass.of != self.of_program(program) {
            return Err("its passes were not decided on the kept program".to_string());
        }
        match self.leaves(!pass.has_effects) {
            true => Ok(pass),
            false => Err(format!("{name} has effects")),
        }
    }

    /// Whether a test with the code of a pass does not run.
    fn leaves(&self, is_pure: bool) -> bool {
        match self.which {
            Which::All => false,
            Which::ChangedOrEffects => is_pure,
            Which::Changed => true,
        }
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
            of: self.of.clone(),
            has_effects: !is_pure,
            rows: 0,
        };
        let (decided, why) = match self.was.get(&sum(name)) {
            _ if self.which == Which::All => return (pass, Decided::All),
            _ if !self.leaves(is_pure) => (Decided::Effects, "ran: it has effects or reads a hash"),
            None => (Decided::New, "ran: no stored pass"),
            Some(was) if was.functions != pass.functions => {
                (Decided::Changed, "ran: its code changed")
            }
            Some(was) if was.lines != pass.lines => (
                Decided::Moved,
                "ran: an assertion whose failure is a value moved",
            ),
            Some(was) if was.setting != pass.setting => (
                Decided::Changed,
                "ran: its settings changed (its group's clock, --timeout or the locales)",
            ),
            Some(was) => {
                pass.rows = was.rows;
                (Decided::Unchanged, "unchanged")
            }
        };
        self.log(&format!("{name}: {why}"));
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
        let effects = if x.has_effects { "effects" } else { "pure" };
        let line = [
            name,
            &*x.functions,
            &*x.lines,
            &*x.setting,
            &*x.of,
            effects,
            &x.rows.to_string(),
        ];
        out.push_str(&(line.join(" ") + "\n"));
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
        let [name, functions, lines, setting, of, effects, rows] = words[..] else {
            return None;
        };
        let pass = Pass {
            functions: functions.to_string(),
            lines: lines.to_string(),
            setting: setting.to_string(),
            of: of.to_string(),
            has_effects: effects != "pure",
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
            of: sum("d"),
            has_effects: rows > 0,
            rows,
        };
        let all = BTreeMap::from([(sum("adds"), pass(0)), (sum("a b\nc"), pass(9))]);
        let text = written(&all);
        assert_eq!(read(text.as_bytes()), Some(all));
        // A record that is cut short, of another command or none is no record.
        assert_eq!(read(&text.as_bytes()[..text.len() - 12]), None);
        assert_eq!(read(text.replace("passes 2", "passes 1").as_bytes()), None);
        assert_eq!(read(b""), None);
        assert_eq!(read(b"\xff"), None);
    }
}
