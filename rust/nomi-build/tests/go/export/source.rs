//! What the export holds of one program, or of one module of std, indexed by
//! the keys its rows are named by.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use nomi_build::input::{Point, Span};

use super::json::{parse, Json};

/// The lines a node the checker made stands on.
const MADE: i64 = 1 << 30;

/// The text of the files a [`Source`] borrows from.
pub struct Texts {
    rows: Vec<String>,
}

const PARTS: [&str; 5] = ["declarations", "bodies", "elaboration", "tree", "texts"];

/// The tables the reader looks in. The rest are an editor's or the checker's.
const TABLES: &[&str] = &[
    "SubtestsRowTypes",
    "GroupRowTypes",
    "AppReads",
    "CheckedLiterals",
    "BindingFallbacks",
    "CallDefaults",
    "SubtypeLiterals",
    "SubtypeRuleChecks",
    "TodoPlaceholders",
    "Calls",
    "Coercions",
    "Conversions",
    "CallDefaults",
    "DefaultedRefs",
    "HoleDisplays",
    "ImplBlocks",
    "IrrefutablePatterns",
    "IterViews",
    "Memberships",
    "Operators",
    "OwnTypeSpreads",
    "PatternTypes",
    "PatternVariants",
    "Sites",
    "SubtypeLiterals",
    "SubtypePatterns",
    "TargetLiterals",
    "TargetStructs",
    "TodoPlaceholders",
    "TupleItems",
    "TypeExprTypes",
    "TypedLiterals",
    "UnwrapFailures",
];

pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

impl Texts {
    pub fn read(dir: &Path) -> Result<Texts, String> {
        let rows = PARTS
            .iter()
            .map(|part| read(&dir.join(format!("{part}.jsonl"))));
        Ok(Texts {
            rows: rows.collect::<Result<_, _>>()?,
        })
    }
}

/// A source file: its module, and where each of its lines starts.
pub struct Text {
    pub origin: String,
    pub std: bool,
    lines: Vec<usize>,
}

impl Text {
    pub fn point(&self, offset: usize) -> Point {
        let line = self.lines.partition_point(|&start| start <= offset);
        let start = self.lines.get(line.wrapping_sub(1)).copied().unwrap_or(0);
        Point {
            line: line as i32,
            col: (offset - start) as i32 + 1,
            made: false,
        }
    }

    pub fn offset(&self, at: Point) -> Option<usize> {
        let start = self.lines.get(usize::try_from(at.line - 1).ok()?)?;
        Some(start + usize::try_from(at.col - 1).ok()?)
    }
}

type Rows<'a> = HashMap<Cow<'a, str>, Json<'a>>;

#[derive(Default)]
pub struct Source<'a> {
    pub files: HashMap<String, Text>,
    /// The rows of the types the files declare.
    pub declared: Vec<Json<'a>>,
    /// The type of an expression, by its key.
    pub types: HashMap<Cow<'a, str>, Cow<'a, str>>,
    /// What the name at a place means.
    pub refs: Rows<'a>,
    pub defs: Rows<'a>,
    tables: HashMap<&'a str, Rows<'a>>,
    pub tree: Vec<Json<'a>>,
    pub texts: Rows<'a>,
    /// What a failed `must` shows of the value it is before.
    pub musts: Rows<'a>,
    /// What a `phrase`, a `noun` and an `embed` declare, by the declaration.
    pub made: Rows<'a>,
    /// Why each `host fn` of the program cannot cross as JSON, or "".
    pub hosts: Rows<'a>,
    /// The text of an assertion around an operand too long to show in it.
    pub arounds: Rows<'a>,
    /// The cases of a test's body, in the order a run reports them.
    pub cases: Rows<'a>,
    /// The impls, as the checker keeps them, by the block of each.
    pub impls: HashMap<String, Json<'a>>,
    /// The rows of the declared types, by `origin::Name`.
    pub types_declared: HashMap<String, usize>,
    imports: std::sync::OnceLock<Vec<String>>,
}

fn taken<'a>(row: Json<'a>, name: &str) -> Json<'a> {
    match row {
        Json::Map(fields) => fields
            .into_iter()
            .find(|(n, _)| *n == name)
            .map_or(Json::Null, |(_, v)| v),
        _ => Json::Null,
    }
}

fn key<'a>(row: &Json<'a>) -> Cow<'a, str> {
    match row.get("at") {
        Json::Str(s) => s.clone(),
        _ => Cow::Borrowed(""),
    }
}

impl<'a> Source<'a> {
    pub fn parse(texts: &'a Texts, files: HashMap<String, Text>) -> Result<Source<'a>, String> {
        let mut out = Source {
            files,
            ..Source::default()
        };
        for (part, rows) in PARTS.iter().zip(&texts.rows) {
            for line in rows.lines() {
                if let Some(rest) = line.strip_prefix("{\"table\":\"") {
                    let table = rest.split('"').next().unwrap_or("");
                    if !TABLES.contains(&table) {
                        continue;
                    }
                    let row = parse(line)?;
                    if table == "ImplBlocks" {
                        out.add_impls(taken(row, "value"));
                        continue;
                    }
                    out.tables
                        .entry(table)
                        .or_default()
                        .insert(key(&row), taken(row, "value"));
                    continue;
                }
                let row = parse(line)?;
                match (*part, row.text("row")) {
                    ("tree", _) => out.tree.push(row),
                    ("texts", _) if row.has("must") => {
                        out.musts.insert(key(&row), taken(row, "must"));
                    }
                    ("texts", _) if row.has("made") => {
                        out.made.insert(key(&row), row);
                    }
                    ("texts", _) if row.has("host") => {
                        out.hosts.insert(key(&row), taken(row, "host"));
                    }
                    ("texts", _) if row.has("cases") => {
                        out.cases.insert(key(&row), taken(row, "cases"));
                    }
                    ("texts", _) if row.has("before") => {
                        let at = key(&row);
                        out.arounds.insert(at, row);
                    }
                    ("texts", _) => _ = out.texts.insert(key(&row), taken(row, "text")),
                    ("bodies", "expr") => {
                        let at = key(&row);
                        if let Json::Str(ty) = taken(row, "type") {
                            out.types.insert(at, ty);
                        }
                    }
                    ("bodies", "ref") => _ = out.refs.insert(key(&row), row),
                    ("bodies", "def") => _ = out.defs.insert(key(&row), row),
                    (_, "type") => out.add_type(row),
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    fn add_type(&mut self, row: Json<'a>) {
        let def = row.get("definition");
        // An alias shows the type it stands for.
        if def.has("Origin") && row.text("name") == def.text("Name") {
            let name = format!("{}::{}", def.text("Origin"), def.text("Name"));
            self.types_declared
                .entry(name)
                .or_insert(self.declared.len());
            self.declared.push(row);
        }
    }

    fn add_impls(&mut self, by_interface: Json<'a>) {
        if let Json::Map(lists) = by_interface {
            for (_, list) in lists {
                let Json::List(items) = list else {
                    continue;
                };
                for item in items {
                    let block = item.text("Block").to_string();
                    self.impls.entry(block).or_insert(item);
                }
            }
        }
    }

    pub fn table(&self, table: &str, at: &str) -> Option<&Json<'a>> {
        self.tables.get(table)?.get(at)
    }

    pub fn rows(&self, table: &str) -> impl Iterator<Item = (&Cow<'a, str>, &Json<'a>)> {
        self.tables.get(table).into_iter().flatten()
    }
}

/// A key's file, and what is after it.
pub fn split_file(key: &str) -> (&str, &str) {
    match key.find(".nomi:") {
        Some(at) => (&key[..at + 5], &key[at + 6..]),
        None => (key, ""),
    }
}

/// `12-30` or `12`.
fn offsets(text: &str) -> Option<(usize, Option<usize>)> {
    match text.split_once('-') {
        Some((start, end)) => Some((start.parse().ok()?, Some(end.parse().ok()?))),
        None => Some((text.parse().ok()?, None)),
    }
}

/// Where a node is in the text.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// Where a report about it points.
    pub pos: Point,
    /// Where its text starts, when it has any.
    pub start: Option<Point>,
    pub span: Option<Span>,
    /// The offset `start` is.
    pub offset: Option<usize>,
}

pub fn made(line: i64) -> bool {
    line >= MADE
}

/// The point two fields of a node hold: `NameLine` and `NameCol` for `Name`.
pub fn point(node: &Json, prefix: &str) -> Option<Point> {
    let line = node.int(&format!("{prefix}Line"));
    let col = node.int(&format!("{prefix}Col"));
    (line > 0 && col > 0).then(|| match made(line) {
        true => Point::MADE,
        false => Point {
            line: line as i32,
            col: col as i32,
            made: false,
        },
    })
}

impl Source<'_> {
    pub fn text_of(&self, key: &str) -> Option<&Text> {
        self.files.get(split_file(key).0)
    }

    pub fn place(&self, node: &Json) -> Place {
        let key = node.text("at");
        let (_, rest) = split_file(key);
        // The key of a node no text wrote, or that only a record holds, starts
        // with that of one around it.
        let own = rest.split_once(':').filter(|(_, kind)| !kind.contains(':'));
        let own = own.and_then(|(at, _)| offsets(at));
        let at = own.or_else(|| offsets(node.text("text")));
        let found = at.and_then(|at| Some((self.text_of(key)?, at)));
        let start = found.map(|(text, (start, _))| text.point(start));
        let span = found.and_then(|(text, (start, end))| {
            Some(Span {
                start: text.point(start),
                end: text.point(end?),
            })
        });
        let pos = point(node, "").or(start).unwrap_or(Point::MADE);
        Place {
            pos,
            start,
            span,
            offset: at.map(|(start, _)| start),
        }
    }

    /// The tree only a record holds, by its key.
    pub fn node(&self, key: &str) -> Option<&Json<'_>> {
        self.tree.iter().find(|n| n.text("at") == key)
    }

    /// The node at `key`, however deep it is.
    pub fn inner_node(&self, key: &str) -> Option<&Json<'_>> {
        fn find<'j, 'a>(node: &'j Json<'a>, key: &str) -> Option<&'j Json<'a>> {
            if node.text("at") == key {
                return Some(node);
            }
            let fields = node.fields().iter().map(|(_, part)| part);
            fields.chain(node.items()).find_map(|part| find(part, key))
        }
        self.tree.iter().find_map(|n| find(n, key))
    }

    /// The key of the name at `at` in the file of `near`.
    pub fn name_key(&self, near: &str, at: Point, name: &str) -> Option<String> {
        let (file, _) = split_file(near);
        let offset = self.files.get(file)?.offset(at)?;
        let end = offset + name.len();
        Some(format!("{file}:{offset}-{end}"))
    }
}

/// The standard library's modules, each read once.
pub struct Std {
    pub export: PathBuf,
    pub root: PathBuf,
    modules: Mutex<HashMap<String, &'static OnceLock<Result<&'static Source<'static>, String>>>>,
}

impl<'a> Source<'a> {
    pub fn is_std(&self) -> bool {
        self.files.values().any(|f| f.std)
    }

    /// The modules it imports, `std/fs/testing`, those of its tests with
    /// them.
    pub fn imports(&self) -> &[String] {
        self.imports.get_or_init(|| {
            let mut out = Vec::new();
            let mut work: Vec<&Json> = self.tree.iter().collect();
            while let Some(n) = work.pop() {
                match n.node() {
                    "ImportBlock" => work.extend(n.list("Entries")),
                    "ImportStmt" => {
                        let parts = n.list("ModulePath").iter().map(|p| p.text("Name"));
                        let file: Vec<&str> = parts.take(n.int("FileSegments") as usize).collect();
                        out.push(file.join("/"));
                    }
                    "AttachedTest" => {
                        work.extend(n.get("Body").list("Stmts"));
                    }
                    _ => work.extend(n.list("AttachedTests")),
                }
            }
            out
        })
    }
}

impl Std {
    pub fn new(export: PathBuf, root: PathBuf) -> Std {
        Std {
            export,
            root,
            modules: Mutex::default(),
        }
    }

    /// The module of `file`, `std/int.nomi`. What is read is kept until the
    /// process ends.
    pub fn module(&self, file: &str) -> Result<&'static Source<'static>, String> {
        let slot = {
            let mut modules = self.modules.lock().map_err(|e| e.to_string())?;
            *modules
                .entry(file.to_string())
                .or_insert_with(|| Box::leak(Box::default()))
        };
        slot.get_or_init(|| self.load(file)).clone()
    }

    fn load(&self, file: &str) -> Result<&'static Source<'static>, String> {
        let origin = file.strip_suffix(".nomi").unwrap_or(file);
        let texts = Texts::read(&self.export.join("std").join(origin.replace('/', "__")))?;
        let texts: &'static Texts = Box::leak(Box::new(texts));
        let text = Text::new(&read(&self.root.join(file))?, origin.to_string(), true);
        let files = HashMap::from([(file.to_string(), text)]);
        Ok(Box::leak(Box::new(Source::parse(texts, files)?)))
    }
}

impl Text {
    pub fn new(source: &str, origin: String, std: bool) -> Text {
        let breaks = source
            .bytes()
            .enumerate()
            .filter(|&(_, b)| b == b'\n')
            .map(|(i, _)| i + 1);
        Text {
            origin,
            std,
            lines: std::iter::once(0).chain(breaks).collect(),
        }
    }
}
