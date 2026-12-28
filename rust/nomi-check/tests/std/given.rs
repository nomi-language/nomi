//! What the crate notes of each `phrase`, `noun`, `embed` and `host fn` of a
//! program, against the rows of `given.jsonl`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_check::arena::FileId;
use nomi_check::made::Given;
use nomi_check::program::Program;
use nomi_check::source::{Entry, EntryKind, Folder, Package, Stamp};

use crate::json::{list, text, Json};

/// A package's directory on disk. The export has no sums, so neither does a
/// stamp.
struct Disk(PathBuf);

/// The package at `dir`, with nothing said of it but its files.
pub fn on_disk(dir: &Path) -> Package {
    Package {
        files: Some(Arc::new(Disk(dir.into()))),
        ..Package::default()
    }
}

impl Folder for Disk {
    fn entries(&self, path: &str) -> Option<Vec<Entry>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.0.join(path)).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            let kind = match () {
                () if kind.is_symlink() => EntryKind::Link,
                () if kind.is_dir() => EntryKind::Directory,
                () if kind.is_file() => EntryKind::File,
                () => EntryKind::Other,
            };
            let name = entry.file_name().to_str()?.into();
            out.push(Entry { name, kind });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Some(out)
    }

    fn stamp(&self, path: &str) -> Result<Stamp, String> {
        let of = fs::metadata(self.0.join(path)).map_err(|x| x.to_string())?;
        let (size, sum) = (of.len(), "".into());
        Ok(Stamp { size, sum })
    }

    fn source(&self, path: &str) -> String {
        self.0.join(path).display().to_string()
    }
}

/// A row by its file and its name: its kind, and what it says.
type Rows = BTreeMap<String, String>;

fn texts(items: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    list(items.into_iter().map(|x| text(x.as_ref())))
}

fn expected(rows: &str) -> Rows {
    let of = |row: &str| {
        let row = Json::read(row);
        let all = |name: &str| texts(row.items(name).iter().map(Json::own_text));
        let (says, table) = (row.text("says"), row.text("table"));
        let what = match row.text("kind") {
            "phrase" => format!("phrase {says} {table} {}", all("takes")),
            "noun" => format!("noun {says} {table}"),
            "embed" => {
                let files = row.items("files").iter();
                let files = files.map(|x| format!("{} {}", x.text("path"), x.text("size")));
                format!("embed {} {}", texts(files), all("missing"))
            }
            kind => format!("{kind} {}", row.text("no_json")),
        };
        (format!("{} {}", row.text("file"), row.text("name")), what)
    };
    rows.lines().map(of).collect()
}

fn recorded(program: &Program, files: &BTreeMap<FileId, String>) -> Rows {
    let mut out = Rows::new();
    for (&decl, given) in &program.given {
        let of = &program.decls[decl];
        let Some(file) = files.get(&of.file) else {
            continue;
        };
        let what = match given {
            Given::Phrase { name, table, takes } => {
                let takes = texts(takes.iter().map(|x| x.function()));
                format!("phrase {name} {table} {takes}")
            }
            Given::Noun { name, table } => format!("noun {name} {table}"),
            Given::Embed { files, missing } => {
                let files = files.iter().map(|x| format!("{} {}", x.path, x.size));
                format!("embed {} {}", texts(files), texts(missing))
            }
            Given::Host { crosses } => {
                let why = crosses.as_ref().map(|x| x.message(program));
                format!("host {}", why.unwrap_or_default())
            }
        };
        out.insert(format!("{file} {}", program.text(of.name)), what);
    }
    out
}

/// How many rows there are, and each that is not the same on both sides.
pub fn compared(
    program: &Program,
    files: &BTreeMap<FileId, String>,
    rows: &str,
) -> (usize, Vec<String>) {
    let (want, got) = (expected(rows), recorded(program, files));
    let mut out = Vec::new();
    for (at, what) in &want {
        if got.get(at) != Some(what) {
            out.push(format!("{at} - {what}"));
        }
    }
    for (at, what) in &got {
        if want.get(at) != Some(what) {
            out.push(format!("{at} + {what}"));
        }
    }
    (want.len(), out)
}
