//! Holds the lexer and the parser to Go's.
//!
//! `TestSyntaxExport` (internal/parser/syntax_export_test.go) writes the
//! inputs and what the Go front end answers for each. This test reads the
//! directory NOMI_SYNTAX_CASES names and requires the same answers. Without
//! the variable it checks nothing and says so.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nomi_syntax::ast::{declared, Head, ItemComments, Trivia, TriviaKind};
use nomi_syntax::diagnostic::{Failure, ParseError};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::{parse_all, parse_file, parse_resilient};
use nomi_syntax::shape::{Field, Shape, View};
use nomi_syntax::token::{Pos, Token};

/// One input: its population, its name and its files' path without the
/// extension.
struct Input {
    population: String,
    name: String,
    base: PathBuf,
}

impl Input {
    fn read(&self, extension: &str) -> Vec<u8> {
        let path = self.base.with_extension(extension);
        fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }
}

fn inputs(dir: &Path) -> Vec<Input> {
    let index = fs::read_to_string(dir.join("index.txt")).expect("the cases' index.txt");
    let inputs: Vec<Input> = index
        .lines()
        .enumerate()
        .map(|(n, line)| {
            let (population, name) = line.split_once('\t').expect("a population and a name");
            Input {
                population: population.to_string(),
                name: name.to_string(),
                base: dir.join(n.to_string()),
            }
        })
        .collect();
    assert!(!inputs.is_empty(), "index.txt lists no input");
    inputs
}

fn cases() -> Option<Vec<Input>> {
    match std::env::var_os("NOMI_SYNTAX_CASES") {
        Some(dir) => Some(inputs(Path::new(&dir))),
        None => {
            println!("skipped: NOMI_SYNTAX_CASES names no directory of cases");
            None
        }
    }
}

/// Requires `answer` to give each input's file `extension`, and prints the
/// first differing line of the first ten inputs that differ. A byte that is
/// not UTF-8, which Go keeps in a comment, counts as the U+FFFD it is here.
fn compare(what: &str, inputs: &[Input], extension: &str, answer: impl Fn(&[u8]) -> String) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut differ = 0;
    for input in inputs {
        *counts.entry(&input.population).or_default() += 1;
        let got = answer(&input.read("src"));
        let want = input.read(extension);
        let want = String::from_utf8_lossy(&want);
        if got == want {
            continue;
        }
        differ += 1;
        if differ <= 10 {
            let (mut got, mut want) = (got.lines(), want.lines());
            let mut number = 0;
            let (g, w) = loop {
                number += 1;
                let pair = (got.next(), want.next());
                if pair.0 != pair.1 || pair.0.is_none() {
                    break pair;
                }
            };
            println!("{} ({}), line {number}:", input.name, input.base.display());
            println!("  Go   {}", w.unwrap_or("(nothing)"));
            println!("  Rust {}", g.unwrap_or("(nothing)"));
        }
    }
    println!(
        "{what}: {differ} of {} inputs differ {counts:?}",
        inputs.len()
    );
    assert_eq!(differ, 0, "{what} differ");
}

#[test]
fn tokens_agree() {
    let Some(inputs) = cases() else { return };
    compare("tokens", &inputs, "tokens", |source| {
        dump_tokens(&lex(source))
    });
}

/// The dump `dumpTokens` writes.
fn dump_tokens(tokens: &[Token]) -> String {
    let mut out = String::new();
    for t in tokens {
        write!(out, "{} {}:{}", t.kind, t.pos.line, t.pos.col).unwrap();
        if let Some(end) = t.end {
            write!(out, "-{}:{}", end.line, end.col).unwrap();
        }
        write!(out, " {}", quoted(&t.text)).unwrap();
        for (name, value) in [
            ("tag", t.tag()),
            ("problem", t.problem()),
            ("code", t.code()),
            ("source", t.source()),
        ] {
            if !value.is_empty() {
                write!(out, " {name}={}", quoted(value)).unwrap();
            }
        }
        if let Some(extra) = t.extra.as_ref().filter(|x| x.indent != 0) {
            write!(out, " indent={}", extra.indent).unwrap();
        }
        for d in t.dollars() {
            write!(out, " ${}@{}:{}", d.name, d.pos.line, d.pos.col).unwrap();
        }
        out.push('\n');
    }
    out
}

fn quoted(s: &str) -> String {
    let escaped = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

/// Prints how long lexing and parsing every tracked file takes, for the same
/// files the Go test times.
#[test]
fn time_files() {
    let Some(inputs) = cases() else { return };
    let files = inputs.iter().filter(|x| x.population == "file");
    let sources: Vec<Vec<u8>> = files.map(|x| x.read("src")).collect();
    let bytes: usize = sources.iter().map(Vec::len).sum();
    let start = Instant::now();
    let accepted = sources
        .iter()
        .filter(|source| parse_file(&lex(source)).is_ok())
        .count();
    println!(
        "{} files, {bytes} bytes, {accepted} accepted: {:?}",
        sources.len(),
        start.elapsed()
    );
}

/// Parses on a thread of its own: a debug build needs more stack for the
/// deepest nesting the parser reads than a test's thread has.
#[test]
fn trees_and_errors_agree() {
    let Some(inputs) = cases() else { return };
    let compared = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            compare("syntax", &inputs, "syntax", |source| {
                dump_syntax(&lex(source))
            })
        })
        .expect("a thread");
    assert!(compared.join().is_ok(), "syntax differs");
}

/// The dump `dumpSyntax` writes.
fn dump_syntax(tokens: &[Token]) -> String {
    let mut d = Dump(String::new());
    match parse_file(tokens) {
        Ok(file) => {
            d.0.push_str("file\n");
            d.elements(file.nodes.view(), 1);
            d.0.push_str("end\n");
            d.elements(file.end.view(), 1);
        }
        Err(failure) => {
            d.0.push_str("file error\n");
            match failure {
                Failure::At(e) => d.errors(&[*e]),
                Failure::Unplaced(text) => d.line(2, &format!("other {}", quoted(text))),
            }
        }
    }
    d.0.push_str("all\n");
    d.errors(&parse_all(tokens).err().unwrap_or_default());
    let recovered = parse_resilient(tokens);
    if !recovered.errors.is_empty() {
        d.0.push_str("resilient\n");
        d.errors(&recovered.errors);
        for span in &recovered.damaged {
            let (start, end) = (place(span.start), place(span.end));
            d.line(2, &format!("damaged {start}-{end}"));
        }
        d.elements(recovered.nodes.view(), 1);
    }
    d.0
}

fn place(p: Pos) -> String {
    format!("{}:{}", p.line, p.col)
}

/// The Go name of the field `field`. A position `XLine`
/// and `XCol` is the one field `X`, and that of a node or a record itself
/// has no name.
fn go_name(field: &str) -> String {
    match field {
        "pos" => return String::new(),
        "otherwise" => return "Else".into(),
        "ty" => return "Type".into(),
        "ret" => return "Return".into(),
        "public" => return "Pub".into(),
        "is_extern" => return "Extern".into(),
        _ => {}
    }
    let stem = field.strip_suffix("_pos").unwrap_or(field);
    stem.split('_')
        .map(|word| word[..1].to_uppercase() + &word[1..])
        .collect()
}

/// The fields of Go's types that these types leave out, those of any type
/// under "". A stage after the parser fills them in, but for three: an
/// attached test's kind is always "test", an integer of any size is one
/// value here, and a qualified type has its module's position as its own.
const LEFT_OUT: &[(&str, &[&str])] = &[
    (
        "",
        &[
            "Decorators",
            "DefinitionFile",
            "Definition",
            "DefinitionSpan",
        ],
    ),
    ("", &["Expansion", "ImplIface", "ShapeHead"]),
    ("Assertion", &["Check"]),
    ("AttachedTest", &["Kind"]),
    ("Binary", &["Wrapping"]),
    ("Call", &["InferredDispatchTarget", "IsTailCall"]),
    ("FuncDef", &["AutoSynth"]),
    ("ImplBlock", &["SynthOrigin", "TypeBody", "pending"]),
    ("IntLit", &["Big"]),
    ("ListLit", &["Kind", "EmbedsEnum"]),
    ("ListPattern", &["Kind"]),
    ("StructLit", &["EmptyMap"]),
    ("TaggedString", &["expansion", "template"]),
];

/// The structs of Go's package that are no type of the tree here.
const NOT_HERE: &[&str] = &[
    // What later stages add to the tree.
    "Decorator",
    "EmbeddedFile",
    "EmbeddedFiles",
    "Expansion",
    "SubtypeBaseType",
    "SubtypeParentCheck",
    "SubtypeRule",
    "UncheckedSubtype",
    "implPending",
    // What a node's head holds, and the leaves the dump writes by hand.
    "DollarRef",
    "ItemComments",
    "Span",
    "SpanCarrier",
    "Trivia",
    "TriviaCarrier",
    // The walks' own.
    "childField",
    "field",
    "inspector",
    "operandRule",
    "stepCell",
];

/// Requires each type to have the fields Go's has, in Go's order.
#[test]
fn types_agree() {
    let Some(dir) = std::env::var_os("NOMI_SYNTAX_CASES") else {
        println!("skipped: NOMI_SYNTAX_CASES names no directory of cases");
        return;
    };
    let schema = fs::read_to_string(Path::new(&dir).join("schema.txt")).expect("schema.txt");
    let here: BTreeMap<&str, Vec<String>> = declared()
        .map(|(name, fields)| {
            let fields = fields.iter().map(|f| go_name(f));
            (*name, fields.filter(|f| !f.is_empty()).collect())
        })
        .collect();
    let mut seen = BTreeSet::new();
    let mut wrong = Vec::new();
    for line in schema.lines() {
        let mut words = line.split(' ');
        let name = words.next().unwrap_or_default();
        seen.insert(name);
        let words: Vec<&str> = words.collect();
        let mut fields = Vec::new();
        let mut i = 0;
        while let Some(word) = words.get(i) {
            i += 1;
            let pair = word.strip_suffix("Line").filter(|stem| {
                words.get(i).and_then(|next| next.strip_suffix("Col")) == Some(stem)
            });
            i += usize::from(pair.is_some());
            let field = pair.unwrap_or(word);
            if (name, field, pair.is_some()) != ("QualifiedType", "Module", true) {
                fields.push(field);
            }
        }
        let out: Vec<&str> = LEFT_OUT
            .iter()
            .filter(|(kind, _)| kind.is_empty() || *kind == name)
            .flat_map(|(_, fields)| fields.iter().copied())
            .collect();
        fields.retain(|f| !f.is_empty() && !out.contains(f));
        match here.get(name) {
            None if NOT_HERE.contains(&name) => {}
            None => wrong.push(format!("{name} is missing")),
            Some(ours) if *ours != fields => {
                wrong.push(format!("{name}\n  Go   {fields:?}\n  Rust {ours:?}"));
            }
            Some(_) => {}
        }
    }
    let extra = here.keys().filter(|name| !seen.contains(*name));
    wrong.extend(extra.map(|name| format!("Go declares no {name}")));
    println!("types: {} of {} differ", wrong.len(), seen.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

struct Dump(String);

impl Dump {
    fn line(&mut self, depth: usize, text: &str) {
        self.0.extend(std::iter::repeat_n(' ', depth));
        self.0.push_str(text);
        self.0.push('\n');
    }

    fn errors(&mut self, errors: &[ParseError]) {
        for e in errors {
            let (code, message) = (quoted(e.code), quoted(&e.message));
            self.line(2, &format!("error {} {code} {message}", place(e.pos)));
            for hint in &e.hints {
                self.line(4, &format!("hint {}", quoted(hint)));
            }
            let Some(fix) = &e.fix else { continue };
            let (title, path) = (quoted(&fix.title), quoted(&fix.path));
            self.line(4, &format!("fix {title} {path} {}", fix.rename));
            for marker in &fix.markers {
                self.line(6, &format!("marker {}", place(*marker)));
            }
            for x in &fix.edits {
                let (start, end) = (place(x.start), place(x.end));
                self.line(6, &format!("edit {start}-{end} {}", quoted(&x.text)));
            }
        }
    }

    fn elements(&mut self, list: View, depth: usize) {
        if let View::List(list) = list {
            list.each(&mut |x| {
                self.0.extend(std::iter::repeat_n(' ', depth));
                self.value(x, depth);
            });
        }
    }

    /// Writes `view` unless it is Go's zero value.
    fn field(&mut self, name: &str, view: View, depth: usize) {
        let is_zero = match view {
            View::Absent => true,
            View::Text(s) => s.is_empty(),
            View::Flag(b) => !b,
            View::Count(n) => n == 0,
            View::Number(n) => n.to_string() == "0",
            View::Float(x) => x.to_bits() == 0,
            View::Pos(p) => p == Pos::default(),
            View::List(list) => list.is_empty(),
            View::Comments(c) => is_empty(c),
            View::Trivia(_) | View::Dollar(_) | View::Record(_) | View::Node(..) => false,
        };
        if !is_zero {
            self.0.extend(std::iter::repeat_n(' ', depth));
            self.0.push_str(name);
            self.0.push_str(": ");
            self.value(view, depth);
        }
    }

    fn value(&mut self, view: View, depth: usize) {
        match view {
            View::Absent => self.line(0, "nil"),
            View::Text(s) => self.line(0, &quoted(s)),
            View::Flag(b) => self.line(0, &b.to_string()),
            View::Count(n) => self.line(0, &n.to_string()),
            View::Number(n) => self.line(0, &n.to_string()),
            View::Float(x) => self.line(0, &format!("{:016x}", x.to_bits())),
            View::Pos(p) => self.line(0, &place(p)),
            View::List(_) => {
                self.0.push('\n');
                self.elements(view, depth + 1);
            }
            View::Trivia(t) => self.trivia(t, depth),
            View::Dollar(d) => {
                self.line(0, &format!("DollarRef{}", at(d.pos)));
                self.field("Name", View::Text(&d.name), depth + 1);
            }
            View::Comments(c) => {
                self.line(0, "ItemComments");
                self.comments(c, depth + 1);
            }
            View::Record(shape) => self.shape(None, shape, depth),
            View::Node(head, shape) => self.shape(Some(head), shape, depth),
        }
    }

    fn trivia(&mut self, t: &Trivia, depth: usize) {
        self.line(0, &format!("Trivia{}", at(t.pos)));
        if t.kind == TriviaKind::BlankLine {
            self.line(depth + 1, "Kind: 1");
        }
        self.field("Text", View::Text(&t.text), depth + 1);
    }

    fn comments(&mut self, c: &ItemComments, depth: usize) {
        self.field("Before", c.before.view(), depth);
        self.field("Trailing", c.trailing.view(), depth);
        self.field("After", c.after.view(), depth);
        self.field("Parens", c.parens.view(), depth);
    }

    fn shape(&mut self, head: Option<&Head>, shape: &dyn Shape, depth: usize) {
        let kind = shape.name();
        self.0.push_str(kind);
        // Go keeps a qualified type's position as that of its module.
        let is_qualified = kind == "QualifiedType";
        let mut pos = Pos::default();
        if let Some(head) = head {
            if head.span.is_known() {
                let (start, end) = (place(head.span.start), place(head.span.end));
                write!(self.0, " {start}-{end}").unwrap();
            }
            pos = head.pos;
        }
        shape.fields(&mut |field, view| {
            if let ("pos", View::Pos(p)) = (field, view) {
                pos = p;
            }
        });
        if !is_qualified {
            self.0.push_str(&at(pos));
        }
        self.0.push('\n');
        if let Some(head) = head {
            let c = head.comments();
            self.field("Leading", c.leading.view(), depth + 1);
            self.field("Trailing", c.trailing.view(), depth + 1);
            self.field("DanglingBefore", c.dangling_before.view(), depth + 1);
            self.field("DanglingAfter", c.dangling_after.view(), depth + 1);
            self.field("ItemComments", c.item.view(), depth + 1);
        }
        shape.fields(&mut |field, view| {
            let mut name = go_name(field);
            if name.is_empty() {
                return;
            }
            let destructured = kind == "Param" && field == "name" && matches!(view, View::Text(""));
            if destructured {
                // Go gives a parameter that is taken apart a name of its own.
                let made = format!("__destr_{}_{}", pos.line, pos.col);
                return self.field(&name, View::Text(&made), depth + 1);
            }
            if let View::Number(n) = view {
                if n.to_string().parse::<i64>().is_err() {
                    name = "Big".into();
                }
            }
            self.field(&name, view, depth + 1);
            match (kind, field) {
                ("QualifiedType", "module") => self.field("Module", View::Pos(pos), depth + 1),
                ("AttachedTest", "body") => self.field("Kind", View::Text("test"), depth + 1),
                _ => {}
            }
        });
    }
}

fn at(pos: Pos) -> String {
    if pos == Pos::default() {
        String::new()
    } else {
        format!(" @{}", place(pos))
    }
}

fn is_empty(c: &ItemComments) -> bool {
    [&c.before, &c.trailing, &c.after, &c.parens]
        .iter()
        .all(|list| list.is_empty())
}
