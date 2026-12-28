//! Holds the names and the types in bodies to Go's over std.
//!
//! Go's rows are in each module's `bodies.jsonl`: `def` for a name something
//! defines, `ref` for a name that stands for one, and `expr` for the type of
//! an expression. A row's place is its key, and what it says is compared.
//!
//! Go's rows are read as they are meant:
//!
//! - A row without a type says nothing of it, so none is compared.
//! - What a `ref` stands for may be a place whose file Go does not know,
//!   `?:12:5`, and then the line and the column are compared.
//! - Some names Go says stand for themselves, `_` and a field in a variant's
//!   pattern among them, or are at a line no file has. The place then says
//!   nothing, and the kind and the name are compared.
//! - Go places a module in the file that imports it when the name is the
//!   import's own. That says nothing of the module, and the kind and the name
//!   are compared. Any other module is compared by its file, since Go names it
//!   as the path to it is written.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use nomi_check::arena::{FileId, TypeId};
use nomi_check::program::{Decl, ImplOrigin, LocalKind, Meaning, Means, Shape, Target};
use nomi_syntax::ast::{Head, NodeId};
use nomi_syntax::shape::{Shape as Syntax, View};
use nomi_syntax::token::Pos;

use super::rows::{symbol_kind, Writer};

/// What a row says, by its place.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    /// The kind, the name and the place of what a name stands for, or the
    /// kind and the name of what one defines.
    means: String,
    /// The same with the place as a line and a column.
    loose: String,
    ty: Option<String>,
}

type Rows = BTreeMap<String, Row>;

/// The text of `"name":"…"` in a row, with its escapes.
fn field<'a>(row: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("\"{name}\":\"");
    let start = row.find(&open)? + open.len();
    let mut end = start;
    let bytes = row.as_bytes();
    while bytes[end] != b'"' {
        end += if bytes[end] == b'\\' { 2 } else { 1 };
    }
    Some(&row[start..end])
}

/// Go's rows of one module, each with its kind before its place.
fn expected(path: &Path) -> Rows {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = Rows::new();
    for line in text.lines() {
        let (Some(row), Some(at)) = (field(line, "row"), field(line, "at")) else {
            continue;
        };
        let ty = line.rfind(",\"type\":\"").map(|x| &line[x..]);
        let ty = ty.and_then(|x| field(x, "type")).map(str::to_string);
        let means = match row {
            "def" => format!(
                "{} {}",
                field(line, "kind").unwrap_or_default(),
                field(line, "name").unwrap_or_default()
            ),
            "ref" => {
                let Some(start) = line.find("\"means\":{") else {
                    continue;
                };
                let means = &line[start + 9..];
                format!(
                    "{} {} {}",
                    field(means, "kind").unwrap_or_default(),
                    field(means, "name").unwrap_or_default(),
                    field(means, "at").unwrap_or_default()
                )
            }
            "expr" => String::new(),
            _ => continue,
        };
        let loose = means.clone();
        out.insert(format!("{row} {at}"), Row { means, loose, ty });
    }
    out
}

/// The keys Go gives a file's nodes, from the tree alone.
struct Keys<'w, 'a> {
    writer: &'w Writer<'a>,
    file: FileId,
    seen: HashMap<String, usize>,
    keys: HashMap<NodeId, String>,
}

impl<'a> Keys<'_, 'a> {
    fn unique(&mut self, key: String) -> String {
        let n = self.seen.entry(key.clone()).or_default();
        *n += 1;
        if *n > 1 {
            format!("{key}#{n}")
        } else {
            key
        }
    }

    fn written(&self, head: &Head) -> Option<String> {
        let at = |pos: Pos| (pos.col > 0).then(|| self.writer.offset(self.file, pos))?;
        if head.span.start.is_known() {
            let (start, end) = (at(head.span.start)?, at(head.span.end)?);
            return Some(format!("{start}-{end}"));
        }
        head.pos.is_known().then(|| at(head.pos))?.map(|x| x.to_string())
    }

    /// Keys a node and those under it. `path` is where it is under a node the
    /// parser wrote no place for.
    fn add(&mut self, head: &Head, shape: &'a dyn Syntax, path: Option<String>) {
        let name = self.writer.file_name(self.file);
        let kind = shape.name();
        let key = match (path.clone(), self.written(head)) {
            (None, Some(span)) => self.unique(format!("{name}:{span}:{kind}")),
            (path, _) => format!("{}:{kind}", path.unwrap_or_default()),
        };
        self.keys.insert(head.id, key.clone());
        let mut children = Vec::new();
        let mut items = Vec::new();
        shape.fields(&mut |field, view| {
            // Go lifts a type's own functions into an impl after it.
            if field == "items" && kind != "ImplBlock" && is_type(kind) {
                nodes(view, &mut items);
            } else {
                nodes(view, &mut children);
            }
        });
        for (i, (head, shape)) in children.into_iter().enumerate() {
            let under = match (&path, self.written(head)) {
                (Some(path), _) => Some(format!("{path}/{i}")),
                (None, None) => Some(format!("{key}/{i}")),
                (None, Some(_)) => None,
            };
            self.add(head, shape, under);
        }
        for (head, shape) in items {
            self.add(head, shape, None);
        }
    }
}

fn is_type(kind: &str) -> bool {
    matches!(kind, "StructDef" | "EnumDef" | "TypeDef" | "ExternType")
}

/// The nodes a field holds, past any list or record.
fn nodes<'a>(view: View<'a>, out: &mut Vec<(&'a Head, &'a dyn Syntax)>) {
    match view {
        View::Node(head, shape) if shape.is_node() => out.push((head, shape)),
        View::Node(_, shape) | View::Record(shape) => {
            shape.fields(&mut |_, view| nodes(view, out));
        }
        View::List(list) => list.each(&mut |view| nodes(view, out)),
        _ => {}
    }
}

fn keys(writer: &Writer<'_>, file: FileId) -> HashMap<NodeId, String> {
    let mut keys = Keys {
        writer,
        file,
        seen: HashMap::new(),
        keys: HashMap::new(),
    };
    for node in &writer.sources[file].tree {
        let mut top = Vec::new();
        nodes(nomi_syntax::shape::Field::view(node), &mut top);
        for (head, shape) in top {
            keys.add(head, shape, None);
        }
    }
    keys.keys
}

impl Writer<'_> {
    /// The line and the column of a row's place, `?:12:5`.
    fn line_of(&self, file: FileId, at: &str) -> Option<String> {
        let start = at.split_once(".nomi:")?.1.split('-').next()?;
        let start: usize = start.parse().ok()?;
        let lines = &self.lines.iter().find(|x| x.0 == file)?.1;
        let line = lines.partition_point(|&x| x <= start);
        Some(format!("?:{line}:{}", start - lines[line - 1] + 1))
    }

    fn loose(&self, pos: Pos) -> String {
        format!("?:{}:{}", pos.line, pos.col)
    }

    fn type_text(&self, ty: Option<TypeId>) -> Option<String> {
        ty.map(|ty| {
            let text = super::json::text(&self.ty(ty));
            text[1..text.len() - 1].to_string()
        })
    }

    fn text_at(&self, file: FileId, pos: Pos) -> &str {
        let start = self.offset(file, pos).unwrap_or_default();
        &self.sources[file].text[start..]
    }

    fn row(&self, kind: &str, name: &str, at: String, loose: String, ty: Option<TypeId>) -> Row {
        Row {
            means: format!("{kind} {name} {at}"),
            loose: format!("{kind} {name} {loose}"),
            ty: self.type_text(ty),
        }
    }

    /// What a name stands for.
    fn means(&self, means: Means, ty: Option<TypeId>) -> Row {
        let program = self.program;
        match means {
            Means::Decl(decl) => {
                let of = &program.decls[decl];
                let mut row = self.row(
                    symbol_kind(of.kind),
                    program.text(of.name),
                    self.decl_at(decl),
                    self.loose(of.pos),
                    ty,
                );
                if ty.is_none() {
                    row.ty = self.decl_type(decl).map(|x| {
                        let text = super::json::text(&x);
                        text[1..text.len() - 1].to_string()
                    });
                }
                row
            }
            Means::Module(file) => {
                let module = &self.sources[file].module;
                let name = module.rsplit('/').next().unwrap_or(module);
                self.row("SymbolModule", name, self.file_name(file), String::new(), ty)
            }
            Means::Directory(name) => {
                let name = program.text(name);
                self.row("SymbolDirectory", name, String::new(), String::new(), ty)
            }
            Means::Param(param) => {
                let of = &program.types.params[param];
                let mut row = self.row(
                    "SymbolType",
                    program.text(of.name),
                    self.position(of.file, of.pos),
                    self.loose(of.pos),
                    ty,
                );
                row.ty = Some(format!("'{}", program.text(of.name)));
                row
            }
            Means::Local(id) => {
                let of = program.locals[id];
                self.row(
                    local_kind(of.kind),
                    program.text(of.name),
                    self.position(of.file, of.pos),
                    self.loose(of.pos),
                    ty.or(of.ty),
                )
            }
            Means::Field { file, name, pos } => self.row(
                "SymbolField",
                program.text(name),
                self.position(file, pos),
                self.loose(pos),
                ty,
            ),
            Means::Wildcard => {
                self.row("SymbolBinding", "_", String::new(), String::new(), ty)
            }
            Means::Old => self.row("SymbolCurrentValue", "old", String::new(), String::new(), ty),
        }
    }

    /// The rows of one module's bodies.
    fn bodies(&self, file: FileId, keys: &HashMap<NodeId, String>) -> Rows {
        let program = self.program;
        let mut out = Rows::new();
        for ((_, node), &ty) in program.values.iter().filter(|x| x.0 .0 == file) {
            let Some(key) = keys.get(node) else {
                continue;
            };
            let row = Row {
                means: String::new(),
                loose: String::new(),
                ty: self.type_text(Some(ty)),
            };
            out.insert(format!("expr {key}"), row);
        }
        for ((_, pos), used) in program.uses.iter().filter(|x| x.0 .0 == file) {
            let row = self.means(used.means, used.ty);
            out.insert(format!("ref {}", self.position(file, *pos)), row);
        }
        // Go makes a type's body an impl whose receiver is written at the
        // type's own name.
        let bodies = program.impls.iter().map(|x| x.1);
        for of in bodies.filter(|x| x.file == file && x.origin == ImplOrigin::TypeBody) {
            let Some(decl) = of.receiver else {
                continue;
            };
            let at = self.position(file, program.decls[decl].pos);
            out.insert(format!("ref {at}"), self.means(Means::Decl(decl), None));
        }
        self.defined(file, &mut out);
        out
    }

    fn defined(&self, file: FileId, out: &mut Rows) {
        let program = self.program;
        let mut def = |pos: Pos, kind: &str, name: &str, ty: Option<String>| {
            let means = format!("{kind} {name}");
            let row = Row {
                loose: means.clone(),
                means,
                ty,
            };
            out.insert(format!("def {}", self.position(file, pos)), row);
        };
        for name in &program.files[file].imported {
            let kind = match name.target {
                Target::Decl(decl) => symbol_kind(program.decls[decl].kind),
                _ => "SymbolModule",
            };
            def(name.pos, kind, program.text(name.name), None);
        }
        let written = |x: &&Decl| x.file == file && x.node.is_some();
        for (id, _) in program.decls.iter().filter(|x| written(&x.1)) {
            let of = &program.decls[id];
            let ty = self.decl_type(id).map(|x| {
                let text = super::json::text(&x);
                text[1..text.len() - 1].to_string()
            });
            def(of.pos, symbol_kind(of.kind), program.text(of.name), ty);
            let fields = match program.meaning(id) {
                Meaning::Variant(x) => x.fields.clone(),
                Meaning::Type(x) => match &x.shape {
                    Shape::Struct { fields, .. } => fields.clone(),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };
            for field in fields {
                let ty = self.type_text(Some(field.ty));
                def(field.pos, "SymbolField", program.text(field.name), ty);
            }
        }
        for (_, param) in program.types.params.iter().filter(|x| x.1.file == file) {
            let name = program.text(param.name);
            // A `derive`'s parameters are at the `derive`.
            if self.text_at(file, param.pos).starts_with(name) {
                def(param.pos, "SymbolType", name, Some(format!("'{name}")));
            }
        }
        for (_, local) in program.locals.iter().filter(|x| x.1.file == file) {
            let ty = self.type_text(local.ty);
            def(local.pos, local_kind(local.kind), program.text(local.name), ty);
        }
    }
}

fn local_kind(kind: LocalKind) -> &'static str {
    match kind {
        LocalKind::Param => "SymbolParam",
        LocalKind::Binding => "SymbolBinding",
    }
}

/// Whether `have` says what Go's `want` does. `at` is the row's own place,
/// and `own` is that place as a line and a column.
fn agrees(file: &str, own: Option<&str>, want: &Row, have: &Row) -> bool {
    let named = |x: &Row| {
        let mut parts = x.means.splitn(3, ' ');
        (parts.next().map(str::to_string), parts.next().map(str::to_string))
    };
    let at = want.means.splitn(3, ' ').nth(2).unwrap_or_default();
    let nowhere = at.strip_prefix("?:").is_some_and(|x| {
        let line = x.split(':').next().and_then(|x| x.parse::<i64>().ok());
        Some(at) == own || line.is_some_and(|x| x >= MADE_LINES)
    });
    let module = want.means.starts_with("SymbolModule ");
    if module && at != file {
        return have.means.starts_with("SymbolModule ") && have.means.ends_with(&format!(" {at}"));
    }
    let place = if nowhere || module {
        named(want) == named(have)
    } else if at.starts_with("?:") {
        want.means == have.loose
    } else {
        want.means == have.means
    };
    place && (want.ty.is_none() || want.ty == have.ty)
}

/// The first line of what the Go checker makes up.
const MADE_LINES: i64 = 1 << 30;

/// Every row agrees but the ones `bodies.txt` lists, each of which still
/// differs. `NOMI_CHECK_WRITE=1` writes the list again, and
/// `NOMI_CHECK_SHOW_BODIES=<file>` writes the differing rows of both sides
/// there.
#[test]
fn std_bodies_agree_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let (sources, program) = super::check();
    let writer = Writer::new(&sources, &program);
    let mut shown = Vec::new();
    for x in &program.diagnostics {
        let at = writer.position(x.file, x.pos);
        shown.push(format!("error {at}: {}", x.problem.message(&program)));
    }
    let mut agree: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut differ = BTreeSet::new();
    for file in sources.ids() {
        let dir = sources[file].module.replace('/', "__");
        let want = expected(&cases.join("std").join(dir).join("bodies.jsonl"));
        let got = writer.bodies(file, &keys(&writer, file));
        let name = writer.file_name(file);
        for (at, row) in &want {
            let own = writer.line_of(file, at);
            let kind = at.split(' ').next().unwrap_or_default();
            let count = agree.entry(kind.to_string()).or_default();
            count.1 += 1;
            match got.get(at) {
                Some(have) if agrees(&name, own.as_deref(), row, have) => count.0 += 1,
                have => {
                    differ.insert(at.clone());
                    let (want_ty, have_ty) = (&row.ty, have.map(|x| &x.ty));
                    let means = have.map(|x| if want.is_empty() { "" } else { &*x.means });
                    shown.push(format!(
                        "{at}\n    Go   {} {want_ty:?}\n    Rust {means:?} {have_ty:?}",
                        row.means
                    ));
                }
            }
        }
        for (at, row) in got.iter().filter(|x| !want.contains_key(x.0)) {
            differ.insert(format!("+ {at}"));
            shown.push(format!("+ {at}\n    Rust {} {:?}", row.means, row.ty));
        }
    }
    for (kind, (agree, total)) in &agree {
        println!("{kind}: {agree} of {total} agree");
    }
    if let Some(path) = std::env::var_os("NOMI_CHECK_SHOW_BODIES") {
        fs::write(path, shown.join("\n")).expect("the differences are written");
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/std/bodies.txt");
    if std::env::var_os("NOMI_CHECK_WRITE").is_some() {
        let list: String = differ.iter().map(|x| format!("{x}\n")).collect();
        fs::write(&path, list).expect("the list is written");
    }
    let listed = fs::read_to_string(&path).expect("the list of differences");
    let listed: BTreeSet<&str> = listed.lines().collect();
    let now: BTreeSet<&str> = differ.iter().map(|x| &**x).collect();
    let started: Vec<_> = listed.difference(&now).take(20).collect();
    let stopped: Vec<_> = now.difference(&listed).take(20).collect();
    assert!(
        started.is_empty() && stopped.is_empty(),
        "listed and not found so: {started:#?}\nfound and not listed: {stopped:#?}"
    );
}
