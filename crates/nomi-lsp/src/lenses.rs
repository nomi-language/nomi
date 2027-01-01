//! The lenses above what an editor can run: each test and `fn main`, with one
//! to run it and one to debug it.
//!
//! The client has the commands, and the server only names them.
//! `nomi.runTest` and `nomi.debugTest` take the file and the line, from 1,
//! that the test starts on. `nomi.runMain` and `nomi.debugMain` take the file.

use nomi_syntax::ast::*;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::position::Lines;

/// The lenses of the file at `uri`, in the order of its text.
pub fn lenses(uri: &str, nodes: &[Node], lines: &Lines) -> Value {
    let mut out = Lenses {
        uri,
        lines,
        found: Vec::new(),
    };
    for node in nodes {
        out.node(node);
    }
    Value::Array(out.found)
}

struct Lenses<'a> {
    uri: &'a str,
    lines: &'a Lines<'a>,
    found: Vec<Value>,
}

impl Lenses<'_> {
    fn node(&mut self, node: &Node) {
        self.attached(node);
        match &node.kind {
            NodeKind::TestDecl(x) => self.test(node.pos(), x),
            NodeKind::FuncDef(x) if &*x.name == "main" => {
                self.pair(
                    node.pos(),
                    "main",
                    ["Run", "Debug"],
                    "Main",
                    json!([self.uri]),
                );
            }
            _ => {}
        }
        for item in items(node) {
            self.attached(item);
        }
    }

    fn test(&mut self, at: Pos, test: &TestDecl) {
        if !test.group {
            return self.runs(at, "test", ["Run test", "Debug test"]);
        }
        self.runs(at, "group", ["Run group", "Debug group"]);
        for node in test.body.iter().flat_map(|x| &x.kind.stmts) {
            if let NodeKind::TestDecl(x) = &node.kind {
                self.test(node.pos(), x);
            }
        }
    }

    fn attached(&mut self, node: &Node) {
        for test in attached(node) {
            let titles = ["Run attached test", "Debug attached test"];
            self.runs(test.pos(), "//!", titles);
        }
    }

    /// The lenses of the test at `at`, over the word it starts with.
    fn runs(&mut self, at: Pos, word: &str, titles: [&str; 2]) {
        self.pair(at, word, titles, "Test", json!([self.uri, at.line]));
    }

    fn pair(&mut self, at: Pos, word: &str, titles: [&str; 2], what: &str, arguments: Value) {
        let range = self.lines.range(at, at.right(word.len())).json();
        for (title, verb) in titles.iter().zip(["run", "debug"]) {
            self.found.push(json!({
                "range": range,
                "command": {
                    "title": title,
                    "command": format!("nomi.{verb}{what}"),
                    "arguments": arguments,
                },
            }));
        }
    }
}

/// What is declared inside a declaration.
pub fn items(node: &Node) -> &[Node] {
    match &node.kind {
        NodeKind::ImplBlock(x) => &x.items,
        NodeKind::StructDef(x) => &x.items,
        NodeKind::EnumDef(x) => &x.items,
        NodeKind::TypeDef(x) => &x.items,
        NodeKind::ExternType(x) => &x.items,
        _ => &[],
    }
}

/// The tests written above a declaration.
fn attached(node: &Node) -> &[Syntax<AttachedTest>] {
    match &node.kind {
        NodeKind::StructDef(x) => &x.attached_tests,
        NodeKind::EnumDef(x) => &x.attached_tests,
        NodeKind::TypeDef(x) => &x.attached_tests,
        NodeKind::TypeAlias(x) => &x.attached_tests,
        NodeKind::InterfaceDef(x) => &x.attached_tests,
        NodeKind::ImplBlock(x) => &x.attached_tests,
        NodeKind::ImplConformance(x) => &x.attached_tests,
        NodeKind::OnceBinding(x) => &x.attached_tests,
        NodeKind::FuncDef(x) => &x.attached_tests,
        NodeKind::ExternFunc(x) => &x.attached_tests,
        NodeKind::ExternType(x) => &x.attached_tests,
        _ => &[],
    }
}
