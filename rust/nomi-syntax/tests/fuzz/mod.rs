//! What the fuzz targets of several crates share.
//!
//! A target is a rule and the inputs that it holds the rule to. An input of most
//! is a source text. With `// FILE: <path>` lines it is several files, the first
//! of them the entry; without, it is one file, `main.nomi` ([`Files`]). Another
//! is a file of a project with a new text ([`projects::Edited`]), and what else
//! can be one is [`Saved`].
//!
//! A target has two tests. One goes through its saved inputs ([`replay`]),
//! each a text that once broke the rule. The other makes new ones, each from
//! its number alone ([`generate`]): `NOMI_FUZZ` is how many, or which, as
//! `NOMI_FUZZ=2000` and `NOMI_FUZZ=5000..9000` say, and [`COUNT`] without it.
//! What goes on in an input is bounded by counts, so a run ends.
//!
//! An input that breaks the rule is written below Cargo's `target/tmp/fuzz`, in
//! the form of the saved ones. To keep it, make it small and move it to where
//! the target's are ([`SAVED`]); each file there is replayed.
//!
//! [`programs`] writes well-typed programs, [`layout`] lays a text out
//! another way, and [`mutate`] breaks one of the [`seeds`]. [`projects`] has
//! the programs of several files that an edit is made in.

use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub mod layout;
pub mod mutate;
pub mod programs;
pub mod projects;
pub mod random;
pub mod seeds;

/// The directories that have `testdata/fuzz/<target>`, with the saved inputs of
/// a target. Go reads them beside the test that has the Go one.
const SAVED: &[&str] = &[
    "cmd/nomi",
    "internal/analysis",
    "internal/htmltemplate",
    "internal/lsp",
    "internal/mf2",
    "vmhost",
];

const FUZZ: &str = "NOMI_FUZZ";

/// How many inputs a target makes when nothing says.
const COUNT: u64 = 60;

/// The first line of a saved input.
const HEADER: &str = "go test fuzz v1";

/// How many of the inputs that break the rule are shown whole.
const SHOWN: usize = 5;

/// The depth of an expression is the depth of the calls that read it.
const STACK: usize = 256 << 20;

#[derive(Clone)]
pub struct Input<T = Vec<u8>> {
    pub name: String,
    pub text: T,
}

/// A value on a line of a saved input.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(Vec<u8>),
    /// A place in a list, with what is there now, in a comment. The place is
    /// Go's to read, and the list grows.
    Place(usize, String),
    Flag(bool),
}

/// What an input is made of.
pub trait Saved: Sized + Send {
    fn of(values: Vec<Value>) -> Option<Self>;
    fn values(&self) -> Vec<Value>;
    /// It as a reader is to see it.
    fn shown(&self) -> String;
}

impl Saved for Vec<u8> {
    fn of(values: Vec<Value>) -> Option<Vec<u8>> {
        match <[Value; 1]>::try_from(values) {
            Ok([Value::Text(text)]) => Some(text),
            _ => None,
        }
    }

    fn values(&self) -> Vec<Value> {
        vec![Value::Text(self.clone())]
    }

    fn shown(&self) -> String {
        numbered(&String::from_utf8_lossy(self))
    }
}

/// What came of an input: the name of its class, or how it breaks the rule.
pub type Held = Result<&'static str, String>;

/// How many inputs are of each class.
pub type Tally = BTreeMap<&'static str, usize>;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Holds each saved input of `target` to `rule`, which is given a directory
/// that is not there yet, and the text.
pub fn replay<T: Saved>(target: &str, rule: impl Fn(&Path, &T) -> Held + Sync) -> Tally {
    let dirs = SAVED
        .iter()
        .map(|x| Path::new(x).join("testdata/fuzz").join(target));
    let below = { dirs }.find(|x| root().join(x).is_dir());
    let below = below.unwrap_or_else(|| panic!("{target} has no directory of saved inputs"));
    let dir = root().join(&below);
    let files = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let mut files: Vec<PathBuf> = files.map(|x| x.expect("a file").path()).collect();
    files.sort();
    let saved = |n: u64| {
        let path = &files[n as usize];
        let file = std::fs::read_to_string(path).expect("a saved input is text");
        let name = path.file_name().expect("a file has a name");
        Input {
            name: below.join(name).display().to_string(),
            text: decoded(&file).unwrap_or_else(|why| panic!("{}: {why}", path.display())),
        }
    };
    assert!(!files.is_empty(), "{target} has no saved input");
    each(target, 0..files.len() as u64, saved, rule)
}

/// Holds the inputs that `make` gives for the numbers that [`FUZZ`] asks for to
/// `rule`.
pub fn generate<T: Saved>(
    target: &str,
    make: impl Fn(u64) -> Input<T> + Sync,
    rule: impl Fn(&Path, &T) -> Held + Sync,
) -> Tally {
    let asked = std::env::var(FUZZ).ok();
    let numbers = asked.as_deref().map_or(Some(0..COUNT), numbers);
    let numbers = numbers.unwrap_or_else(|| panic!("{FUZZ} is a count, or a range as 100..200"));
    each(target, numbers, make, rule)
}

fn numbers(asked: &str) -> Option<Range<u64>> {
    match asked.split_once("..") {
        Some((from, to)) => Some(from.parse().ok()?..to.parse().ok()?),
        None => Some(0..asked.parse().ok()?),
    }
}

fn each<T: Saved>(
    target: &str,
    numbers: Range<u64>,
    make: impl Fn(u64) -> Input<T> + Sync,
    rule: impl Fn(&Path, &T) -> Held + Sync,
) -> Tally {
    // The tests of a target run at one time.
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let run = RUNS.fetch_add(1, Ordering::Relaxed);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fuzz");
    let work = dir.join(format!("{target}-{}-{run}", std::process::id()));
    let all: Vec<u64> = numbers.collect();
    let next = AtomicUsize::new(0);
    let tally = Mutex::new(Tally::new());
    let broken: Mutex<Vec<(Input<T>, String)>> = Mutex::default();
    let one = |n: u64| {
        let input = make(n);
        let of_it = work.join(n.to_string());
        let held = catch_unwind(AssertUnwindSafe(|| rule(&of_it, &input.text)));
        // An input that is no program writes nothing.
        let _ = std::fs::remove_dir_all(&of_it);
        match held.unwrap_or_else(|why| Err(format!("a panic: {}", said(&*why)))) {
            Ok(class) => *tally.lock().unwrap().entry(class).or_default() += 1,
            Err(why) => broken.lock().unwrap().push((input, why)),
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            let work = || {
                while let Some(&n) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    one(n);
                }
            };
            let thread = std::thread::Builder::new().stack_size(STACK);
            thread.spawn_scoped(scope, work).expect("a thread");
        }
    });
    let _ = std::fs::remove_dir_all(&work);
    let tally = tally.into_inner().unwrap();
    let mut broken = broken.into_inner().unwrap();
    broken.sort_by(|x, y| x.0.name.cmp(&y.0.name));
    let count = all.len();
    println!(
        "{target}: {count} inputs, {} broken; {tally:?}",
        broken.len()
    );
    if broken.is_empty() {
        return tally;
    }
    let kept = dir.join(target);
    std::fs::create_dir_all(&kept).expect("a directory for what breaks the rule");
    for (at, (input, why)) in broken.iter().enumerate() {
        let path = kept.join(input.name.replace(['/', ' '], "-"));
        std::fs::write(&path, encoded(&input.text)).expect("an input is written");
        println!("\n{} ({}): {why}", input.name, path.display());
        if at < SHOWN {
            println!("{}", input.text.shown());
        }
    }
    panic!("{} of {count} inputs break the rule", broken.len());
}

/// What a panic said.
fn said(why: &(dyn Any + Send)) -> &str {
    let text = why.downcast_ref::<String>().map(String::as_str);
    let text = text.or_else(|| why.downcast_ref::<&str>().copied());
    text.unwrap_or("it said nothing")
}

pub fn numbered(text: &str) -> String {
    let lines = text.split('\n').enumerate();
    lines.map(|(n, x)| format!("{:4} | {x}\n", n + 1)).collect()
}

/// What a saved input holds: after [`HEADER`], a Go expression on each line.
fn decoded<T: Saved>(file: &str) -> Result<T, String> {
    let mut lines = file.lines();
    if lines.next() != Some(HEADER) {
        return Err(format!("the first line is not {HEADER:?}"));
    }
    let lines = lines.filter(|x| !x.is_empty());
    let values = lines.map(|x| value(x).ok_or_else(|| format!("{x} is no value of an input")));
    let values = values.collect::<Result<_, _>>()?;
    T::of(values).ok_or_else(|| "the values are not those of the target".to_string())
}

fn value(line: &str) -> Option<Value> {
    let (of, rest) = line.split_once('(')?;
    match of {
        "string" => {
            let body = rest.strip_prefix('"')?.strip_suffix("\")")?;
            Some(Value::Text(unquoted(body)?))
        }
        "uint" => {
            let (place, name) = rest.split_once(')')?;
            let name = name.trim_start().strip_prefix("//").unwrap_or(name);
            Some(Value::Place(place.parse().ok()?, name.trim().to_string()))
        }
        "bool" => Some(Value::Flag(rest.strip_suffix(')')?.parse().ok()?)),
        _ => None,
    }
}

/// `input` as [`decoded`] reads it.
fn encoded(input: &impl Saved) -> String {
    let lines = input.values().into_iter().map(|x| match x {
        Value::Text(text) => format!("string(\"{}\")\n", quoted(&text)),
        Value::Place(place, name) => format!("uint({place}) // {name}\n"),
        Value::Flag(is_so) => format!("bool({is_so})\n"),
    });
    format!("{HEADER}\n{}", lines.collect::<String>())
}

fn quoted(text: &[u8]) -> String {
    let mut body = String::new();
    for chunk in text.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '"' | '\\' => body.extend(['\\', c]),
                '\n' => body += "\\n",
                c if c.is_control() => body += &format!("\\u{:04x}", u32::from(c)),
                c => body.push(c),
            }
        }
        body.extend(chunk.invalid().iter().map(|x| format!("\\x{x:02x}")));
    }
    body
}

fn unquoted(body: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find('\\') {
        out.extend(rest[..at].bytes());
        let mut after = rest[at + 1..].chars();
        let c = after.next()?;
        rest = after.as_str();
        let digits = match c {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => {
                let at = "abfnrtv\\\"".find(c)?;
                out.push(b"\x07\x08\x0c\n\r\t\x0b\\\""[at]);
                continue;
            }
        };
        let number = u32::from_str_radix(rest.get(..digits)?, 16).ok()?;
        rest = &rest[digits..];
        match c {
            'x' => out.push(number as u8),
            _ => out.extend(char::from_u32(number)?.to_string().bytes()),
        }
    }
    out.extend(rest.bytes());
    Some(out)
}

#[test]
fn a_saved_input_is_read_as_go_writes_it() {
    let quoted = r#"string("a\n\t\"b\\\x00\xff\u00e9\U0001f600é'")"#;
    let read = |lines: &str| decoded::<Vec<u8>>(&format!("{HEADER}\n{lines}\n"));
    let want = b"a\n\t\"b\\\x00\xff\xc3\xa9\xf0\x9f\x98\x80\xc3\xa9'".to_vec();
    assert_eq!(read(quoted), Ok(want.clone()));
    assert_eq!(decoded(&encoded(&want)), Ok(want));
    let why = read("uint(1)").unwrap_err();
    assert_eq!(why, "the values are not those of the target");
    let why = read("string(\"\\q\")").unwrap_err();
    assert_eq!(why, "string(\"\\q\") is no value of an input");
    let place = Value::Place(12, "a/b".into());
    assert_eq!(value("uint(12) // a/b"), Some(place));
    assert_eq!(value("uint(12)"), Some(Value::Place(12, String::new())));
    assert_eq!(value("bool(true)"), Some(Value::Flag(true)));
}

/// The files of an input, the entry first.
#[derive(Clone)]
pub struct Files(pub Vec<(String, Vec<u8>)>);

/// How large an input is worth a check, and how many files it has.
const MOST_BYTES: usize = 1 << 16;
const MOST_FILES: usize = 16;

impl Files {
    /// The files of `text`. None for an input that names a file outside its
    /// directory, or one that no program has, or that is too large.
    pub fn of(text: &[u8]) -> Option<Files> {
        if text.len() > MOST_BYTES {
            return None;
        }
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut current = None;
        for line in text.split_inclusive(|&b| b == b'\n') {
            if let Some(name) = file_marker(line) {
                let at = files.iter().position(|x| x.0 == name);
                current = Some(at.unwrap_or(files.len()));
                if at.is_none() {
                    files.push((name.to_string(), Vec::new()));
                }
            } else if let Some(at) = current {
                files[at].1.extend(line);
            }
        }
        if files.is_empty() {
            return Some(Files(vec![("main.nomi".into(), text.to_vec())]));
        }
        let is_one = |name: &str| {
            let is_inside = !name.starts_with('/') && !name.contains("..") && !name.contains("//");
            let mut ends = [".nomi", ".go", "go.mod", "/nomi.toml"].into_iter();
            is_inside && (name == "nomi.toml" || ends.any(|x| name.ends_with(x)))
        };
        let is_program = files[0].0.ends_with(".nomi") && files.len() <= MOST_FILES;
        (is_program && files.iter().all(|x| is_one(&x.0))).then_some(Files(files))
    }

    /// The files as one text, which [`Files::of`] reads.
    pub fn text(&self) -> Vec<u8> {
        if let [(name, text)] = &self.0[..] {
            if name == "main.nomi" {
                return text.clone();
            }
        }
        let mut out = Vec::new();
        for (name, text) in &self.0 {
            out.extend(format!("// FILE: {name}\n").bytes());
            out.extend(text);
            if !text.ends_with(b"\n") {
                out.push(b'\n');
            }
        }
        out
    }

    /// Writes them below `dir`, and answers where the entry is.
    pub fn write(&self, dir: &Path) -> PathBuf {
        for (name, text) in &self.0 {
            let path = dir.join(name);
            let parent = path.parent().expect("a file is in a directory");
            let made = std::fs::create_dir_all(parent).and_then(|()| std::fs::write(&path, text));
            made.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
        dir.join(&self.0[0].0)
    }

    /// Changes each file that is Nomi.
    pub fn each(&mut self, mut change: impl FnMut(&str) -> String) {
        for (name, text) in &mut self.0 {
            if let (true, Ok(old)) = (name.ends_with(".nomi"), std::str::from_utf8(text)) {
                *text = change(old).into_bytes();
            }
        }
    }
}

/// The name in a line `// FILE: name`.
fn file_marker(line: &[u8]) -> Option<&str> {
    let line = std::str::from_utf8(line).ok()?;
    let name = line.strip_prefix("//")?.trim_start();
    let name = name.strip_prefix("FILE:")?.trim();
    let is_of_one = |c: char| c.is_ascii_alphanumeric() || "_.-/".contains(c);
    (!name.is_empty() && name.chars().all(is_of_one)).then_some(name)
}
