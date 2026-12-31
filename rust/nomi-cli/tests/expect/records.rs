//! A golden file and its records.
//!
//! Its first lines say what it is, and are kept as they are. Three counts
//! follow, which are made from the records, and then the records in the order
//! of their names:
//!
//! ```text
//! C <name>
//! E <the status it ended with>
//! N <how many cases it has>
//! H <the SHA-256 of the transcript>
//! T <a line of the transcript>
//! ```
//!
//! A record that holds its own program has `A <the command>` before its status
//! and `S <a line of the program's files>` before its transcript.
//!
//! The lines of a transcript are what is between its line breaks, so one that
//! ends in a line break has an empty `T` at its end.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::Path;

/// What is between a transcript's standard output and its standard error, when
/// there is any.
const STDERR: &str = "--- stderr ---\n";

/// What only the report of a test that failed has.
const FAILURES: [&str; 2] = ["FAIL ", "test result: FAILED"];

/// How many lines of each side a difference shows.
const SHOWN: usize = 4;

/// A program that its record holds.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Program {
    /// The words of the command.
    pub words: String,
    /// Its files, each as `-- <path> <length> --`, a line break, its text and
    /// another line break.
    files: String,
}

impl Program {
    /// The file that is not one, but the standard input.
    pub const STDIN: &str = "<stdin>";

    pub fn new(words: String, files: &BTreeMap<String, String>) -> Program {
        let mut out = String::new();
        for (name, text) in files {
            let _ = write!(out, "-- {name} {} --\n{text}\n", text.len());
        }
        Program { words, files: out }
    }

    /// The entry and the files, whatever is done with them.
    pub fn text(&self) -> (&str, &str) {
        let entry = self.words.rsplit(' ').next().unwrap_or_default();
        (entry, &self.files)
    }

    pub fn is_only_checked(&self) -> bool {
        self.words.starts_with("check ")
    }

    /// Each file's path and text.
    pub fn files(&self) -> Result<Vec<(&str, &str)>, String> {
        let mut rest = self.files.as_str();
        let mut out = Vec::new();
        while !rest.is_empty() {
            let wrong = || {
                format!(
                    "a file of its program is not read: {:?}",
                    rest.lines().next()
                )
            };
            let (head, after) = rest.split_once('\n').ok_or_else(wrong)?;
            let head = head.strip_prefix("-- ").and_then(|x| x.strip_suffix(" --"));
            let (name, length) = head.and_then(|x| x.rsplit_once(' ')).ok_or_else(wrong)?;
            let length: usize = length.parse().map_err(|_| wrong())?;
            let text = after.get(..length).ok_or_else(wrong)?;
            rest = after[length..].strip_prefix('\n').ok_or_else(wrong)?;
            out.push((name, text));
        }
        Ok(out)
    }
}

#[derive(PartialEq)]
pub struct Record {
    pub program: Option<Program>,
    pub exit: i32,
    /// How many cases it has, or 0 for a program that is no test.
    pub cases: usize,
    pub transcript: String,
}

pub struct Golden {
    pub head: String,
    pub records: BTreeMap<String, Record>,
}

impl Record {
    pub fn new(exit: i32, cases: usize, stdout: &[u8], stderr: &[u8]) -> Result<Record, String> {
        let text = |octets: &[u8]| {
            let text = String::from_utf8(octets.to_vec());
            text.map_err(|_| "what it printed is not UTF-8".to_string())
        };
        let mut transcript = text(stdout)?;
        if !stderr.is_empty() {
            transcript += STDERR;
            transcript += &text(stderr)?;
        }
        Ok(Record {
            program: None,
            exit,
            cases,
            transcript,
        })
    }

    /// Writes `name` for the directory `dir`.
    pub fn mask(&mut self, dir: &Path, name: &str) {
        let dir = dir.display().to_string();
        self.transcript = self.transcript.replace(&dir, name);
    }

    pub fn leave_out_stderr(&mut self) {
        let end = self.transcript.find(STDERR);
        self.transcript
            .truncate(end.unwrap_or(self.transcript.len()));
    }

    /// The line that says the compiler or the engine could not run it all.
    pub fn gap(&self) -> Option<&str> {
        let is_unlowered =
            |x: &str| x.contains(" is not supported yet, so ") && x.ends_with(" cannot run");
        let is_gap = |x: &&str| {
            let starts = ["BLOCKED ", "unsupported: ", "machine error: "];
            let holds = ["the compiler broke down", "this nomi does not support "];
            is_unlowered(x)
                || starts.iter().any(|y| x.starts_with(y))
                || holds.iter().any(|y| x.contains(y))
        };
        self.transcript.lines().find(is_gap)
    }

    pub fn is_failing(&self) -> bool {
        FAILURES.iter().any(|x| self.transcript.contains(x))
    }

    /// How it is not what `recorded` is.
    pub fn differs_from(&self, recorded: Option<&Record>) -> Option<String> {
        let Some(recorded) = recorded else {
            return Some("has no record".to_string());
        };
        if self == recorded {
            return None;
        }
        let mut out = String::new();
        let statuses = [self, recorded].map(|x| x.exit.to_string());
        let counts = [self, recorded].map(|x| x.cases.to_string());
        for (what, [own, recorded]) in [("status", statuses), ("count of cases", counts)] {
            if own != recorded {
                let _ = write!(out, "its {what} is {own}, and {recorded} is recorded; ");
            }
        }
        let [own, had] = [self, recorded].map(|x| x.transcript.split('\n').collect::<Vec<_>>());
        let same = own.iter().zip(&had).take_while(|(x, y)| x == y).count();
        if self.transcript != recorded.transcript {
            let _ = write!(out, "its line {} is not what is recorded", same + 1);
            for (side, lines) in [("recorded", &had), ("printed", &own)] {
                let _ = write!(out, "\n  {side}:");
                for line in lines.iter().skip(same).take(SHOWN) {
                    let _ = write!(out, "\n    {line:?}");
                }
            }
        }
        Some(out)
    }
}

impl Golden {
    pub fn read(path: &Path) -> Result<Golden, String> {
        let wrong = |why: &str| format!("{}: {why}", path.display());
        let text = fs::read_to_string(path).map_err(|why| wrong(&why.to_string()))?;
        let golden = Golden::parse(&text).map_err(|why| wrong(&why))?;
        match golden.text() == text {
            true => Ok(golden),
            false => Err(wrong("it is not what its records are written as")),
        }
    }

    /// What a text says, whether or not it is written as [`Golden::text`]
    /// writes it.
    fn parse(text: &str) -> Result<Golden, String> {
        let text = text.strip_suffix('\n').unwrap_or(text);
        let (head, rest) = text.split_once("\nrecords ").ok_or("it has no counts")?;
        let mut records = BTreeMap::new();
        for part in rest.split("\nC ").skip(1) {
            let (name, fields) = part.split_once('\n').unwrap_or((part, ""));
            let mut record = Record {
                program: None,
                exit: 0,
                cases: 0,
                transcript: String::new(),
            };
            let (mut words, mut files, mut lines) = (None, Vec::new(), Vec::new());
            for line in fields.split('\n') {
                let (key, value) = line.split_once(' ').unwrap_or((line, ""));
                let not_read = || format!("{name}: {line:?} is not read");
                match key {
                    "A" => words = Some(value.to_string()),
                    "S" => files.push(value),
                    "E" => record.exit = value.parse().map_err(|_| not_read())?,
                    "N" => record.cases = value.parse().map_err(|_| not_read())?,
                    "H" => {}
                    "T" => lines.push(value),
                    _ => return Err(not_read()),
                }
            }
            record.transcript = lines.join("\n");
            let files = files.join("\n");
            record.program = words.map(|words| Program { words, files });
            records.insert(name.to_string(), record);
        }
        let head = head.to_string();
        Ok(Golden { head, records })
    }

    fn text(&self) -> String {
        let all = self.records.values();
        let cases: usize = all.clone().map(|x| x.cases).sum();
        let failing = all.filter(|x| x.is_failing()).count();
        let mut out = format!(
            "{}\nrecords {}\ndeclared-cases {cases}\nfailing {failing}\n",
            self.head,
            self.records.len()
        );
        for (name, record) in &self.records {
            let sum = nomi_crypto::sha256(record.transcript.as_bytes());
            let sum: String = sum.iter().map(|x| format!("{x:02x}")).collect();
            let (exit, cases) = (record.exit, record.cases);
            let _ = writeln!(out, "C {name}");
            if let Some(program) = &record.program {
                let _ = writeln!(out, "A {}", program.words);
            }
            let _ = writeln!(out, "E {exit}\nN {cases}\nH {sum}");
            if let Some(program) = &record.program {
                write_lines(&mut out, 'S', &program.files);
            }
            write_lines(&mut out, 'T', &record.transcript);
        }
        out
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        fs::write(path, self.text()).map_err(|why| format!("{}: {why}", path.display()))
    }
}

fn write_lines(out: &mut String, key: char, text: &str) {
    for line in text.split('\n') {
        let space = if line.is_empty() { "" } else { " " };
        let _ = writeln!(out, "{key}{space}{line}");
    }
}
