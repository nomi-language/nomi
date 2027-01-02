//! The keywords of each kind of place, and the blocks that they open.

use nomi_syntax::ast::{Call, MapLit, NodeKind, StringInterp, StructLit, TaggedString};
use nomi_syntax::shape::Shape;

use crate::place::Hit;
use crate::request::{Candidate, Request};
use crate::ItemKind;

pub(crate) const TOP_LEVEL: &[&str] = &[
    "fn",
    "pub",
    "private",
    "export",
    "import",
    "struct",
    "enum",
    "impl",
    "interface",
    "type",
    "subtype",
    "typealias",
    "group",
    "test",
    "once",
    "derive",
    "opaque",
    "host",
];

pub(crate) const EXPRESSION: &[&str] = &["if", "case", "dbg", "todo", "unreachable", "concurrent"];

/// Those that start a statement and are in no expression.
pub(crate) const STATEMENT: &[&str] = &[
    "return", "defer", "with", "assert", "refute", "subtests", "import", "fn", "once", "break",
    "continue",
];

/// The stages of a pipe besides a call.
pub(crate) const STAGE: &[&str] = &["dbg", "if", "case", "then", "tap"];

/// The lines of a `group`, in the order that the formatter gives them.
const GROUP: &[&str] = &["clock", "boot", "setup", "test"];

/// What a keyword that opens a block writes, and what an item says of it. A
/// tab is one step of indentation.
fn block(keyword: &str) -> Option<(&'static str, &'static str)> {
    Some(match keyword {
        "if" => (
            "if ${1:condition} then\n\t$0\nend",
            "if condition then … end",
        ),
        "if else" => (
            "if ${1:condition} then\n\t${2}\nelse\n\t$0\nend",
            "if condition then … else … end",
        ),
        "case" => ("case ${1:value}\n\t$0\nend", "case value … end"),
        "fn" => (
            "fn ${1:name}(${2}) -> ${3:Unit}\n\t$0\nend",
            "fn name(…) -> Type … end",
        ),
        "struct" => ("struct ${1:Name}\n\t$0\nend", "struct Name … end"),
        "enum" => ("enum ${1:Name}\n\t$0\nend", "enum Name … end"),
        "impl" => (
            "impl ${1:Interface} for ${2:Type}\n\t$0\nend",
            "impl Interface for Type … end",
        ),
        "test" => (
            "test \"${1:name}\"\n\tassert $0\nend",
            "test \"name\" … end",
        ),
        "group" => ("group \"${1:name}\"\n\t$0\nend", "group \"name\" … end"),
        _ => return None,
    })
}

pub(crate) fn plain(words: &[&str]) -> Vec<Candidate> {
    let word = |x: &&str| Candidate::new(*x, ItemKind::Keyword);
    words.iter().map(word).collect()
}

impl Request<'_> {
    /// `words`, of which those that open a block write it.
    pub fn keywords(&self, words: &[&str]) -> Vec<Candidate> {
        let mut out = plain(words);
        if !self.has_room() {
            return out;
        }
        // An `if` whose value is used needs its `else`.
        if self.snippets && words.contains(&"if") {
            out.push(Candidate::new("if else", ItemKind::Keyword));
        }
        for candidate in &mut out {
            if let Some((snippet, detail)) = block(&candidate.label) {
                let line = format!("\n{}", self.indent());
                candidate.snippet = Some(snippet.replace('\t', "    ").replace('\n', &line));
                candidate.detail = detail.to_string();
                candidate.indented = true;
            }
        }
        out
    }

    /// Whether several lines can be written at the cursor: not in a doc
    /// comment's test, whose lines each need its mark, and not in a string.
    fn has_room(&self) -> bool {
        let start = self.offsets.line_start(self.word.start);
        let line = self.text[start..self.word.start].trim_start_matches([' ', '\t']);
        let in_string = self.place.hit.as_ref().is_some_and(|x| {
            x.has(|x| x.is::<StringInterp>().is_some() || x.is::<TaggedString>().is_some())
        });
        !line.starts_with("//!") && !in_string
    }

    /// `old`, in the value of a field or of an entry of an update.
    pub fn old(&self) -> Option<Candidate> {
        let is_in = self.place.hit.as_ref().is_some_and(in_update);
        is_in.then(|| Candidate {
            detail: "the value this field or key holds".to_string(),
            ..Candidate::new("old", ItemKind::Keyword)
        })
    }

    /// The lines that a `group` may still have.
    pub fn group_lines(&self, has: &[&str]) -> Vec<Candidate> {
        let words = GROUP.iter().enumerate();
        let words = words.filter(|x| *x.1 == "test" || !has.contains(x.1));
        let indent = self.indent();
        let line = |(i, word): (usize, &&str)| {
            let (snippet, plain) = match *word {
                "clock" => ("clock .${1|Virtual,System|}", "clock .Virtual"),
                "boot" => ("boot ${1:entry}.boot(Startup.new($2))", "boot "),
                "setup" => ("setup begin\n\t$0\nend", "setup begin\n\t\nend"),
                _ => (
                    "test \"${1:name}\"\n\tassert $0\nend",
                    "test \"name\"\n\t\nend",
                ),
            };
            let placed = |x: &str| {
                let x = x.replace('\t', "    ");
                x.replace('\n', &format!("\n{indent}"))
            };
            Candidate {
                order: i,
                snippet: Some(placed(snippet)),
                insert: Some(placed(plain)),
                indented: true,
                ..Candidate::new(*word, ItemKind::Keyword)
            }
        };
        words.map(line).collect()
    }
}

/// Whether the cursor is in the value of a field of a literal with a spread or
/// of the patch of a `Struct.update`, or of a map's entry after its spread.
fn in_update(hit: &Hit) -> bool {
    let holds = |x: &dyn Shape| hit.has(|y| std::ptr::addr_eq(y.shape, x));
    hit.has(|step| {
        let literal = match (step.is::<StructLit>(), step.is::<Call>()) {
            (Some(x), _) => x.spread.is_some().then_some(x),
            (_, Some(x)) => patch(x),
            _ => None,
        };
        if let Some(literal) = literal {
            return literal.fields.iter().any(|x| holds(x.value.kind.inner()));
        }
        let Some(map) = step.is::<MapLit>() else {
            return false;
        };
        let Some(first) = map.spreads.first() else {
            return false;
        };
        let mut entries = map.entries.iter().skip(first.at as usize);
        entries.any(|x| holds(x.value.kind.inner()))
    })
}

/// The literal of `Struct.update(value, {…})`.
fn patch(call: &Call) -> Option<&StructLit> {
    let NodeKind::FieldAccess(callee) = &call.func.kind else {
        return None;
    };
    let is_struct = matches!(&callee.object.kind, NodeKind::TypeIdent(x) if &*x.name == "Struct");
    if !is_struct || &*callee.field.kind.name != "update" {
        return None;
    }
    call.args.iter().find_map(|x| {
        let x = match &x.kind {
            NodeKind::NamedArg(x) => &x.value.kind,
            x => x,
        };
        match x {
            NodeKind::StructLit(x) if x.type_name.is_none() && x.spread.is_none() => Some(&**x),
            _ => None,
        }
    })
}
