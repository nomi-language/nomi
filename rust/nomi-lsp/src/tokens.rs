//! The colors of names, which an editor paints over those of its grammar.

use std::collections::BTreeSet;

use nomi_query::{tokens, TokenKind};
use nomi_syntax::ast::{AttachedTest, Node, NodeKind};
use nomi_syntax::shape::{cast, Shape, View as Field};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::position::Lines;
use crate::reading::At;

/// What an answer numbers a token's type by. The Go server has the same ones
/// in the same order.
const TYPES: [&str; 15] = [
    "function",
    "struct",
    "enum",
    "enumMember",
    "type",
    "interface",
    "parameter",
    "variable",
    "property",
    "namespace",
    "comment",
    "keyword",
    "operator",
    "number",
    "string",
];

/// The modifiers, each a bit of an answer. No token has `effect` yet: it marks
/// a call that can act, which takes the lowered program.
const MODIFIERS: [&str; 3] = ["readonly", "attachedTest", "effect"];
const READONLY: u32 = 1;
const ATTACHED_TEST: u32 = 1 << 1;

/// What the server says of its tokens when it starts.
pub fn provider() -> Value {
    json!({
        "legend": {"tokenTypes": TYPES, "tokenModifiers": MODIFIERS},
        "full": true,
    })
}

fn type_of(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Function => "function",
        TokenKind::Struct => "struct",
        TokenKind::Enum => "enum",
        TokenKind::Variant => "enumMember",
        TokenKind::Type => "type",
        TokenKind::Interface => "interface",
        TokenKind::Parameter => "parameter",
        TokenKind::Binding | TokenKind::Once => "variable",
        TokenKind::Old | TokenKind::Keyword => "keyword",
        TokenKind::Option => "property",
        TokenKind::Number => "number",
        TokenKind::Quoted => "string",
        TokenKind::Mark => "operator",
    }
}

/// The answer to `textDocument/semanticTokens/full`: five numbers for each
/// token, the first two from the start of the one before it.
pub fn semantic_tokens(at: &At) -> Value {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let lines = Lines::new(at.view.text(at.file));
    let tested = tested_lines(&sources[at.file].tree);
    let mut data: Vec<u32> = Vec::new();
    let mut before = lines.position(Pos::new(1, 1));
    for token in tokens(program, sources, at.file) {
        let range = lines.range(token.pos, token.pos.right(token.len));
        let (start, end) = (range.start, range.end);
        let name = type_of(token.kind);
        let number = TYPES.iter().position(|x| *x == name).unwrap_or_default();
        let mut modifiers = 0;
        if token.kind == TokenKind::Once {
            modifiers |= READONLY;
        }
        if tested.contains(&token.pos.line) {
            modifiers |= ATTACHED_TEST;
        }
        let from = match start.line == before.line {
            true => before.character,
            false => 0,
        };
        data.extend([
            start.line - before.line,
            start.character - from,
            end.character - start.character,
            number as u32,
            modifiers,
        ]);
        before = start;
    }
    json!({"data": data})
}

/// The lines of the `//!` tests above the declarations `nodes` and those in
/// them, which an editor may draw as it does comments.
fn tested_lines(nodes: &[Node]) -> BTreeSet<u32> {
    let mut lines = BTreeSet::new();
    for node in nodes {
        node.kind.fields(&mut |_, field| {
            let Field::List(all) = field else { return };
            all.each(&mut |x| {
                let Field::Node(head, shape) = x else { return };
                if let Some(test) = cast::<AttachedTest>(shape) {
                    lines.extend(head.pos.line..=test.end.line.max(head.pos.line));
                }
            });
        });
        let items = match &node.kind {
            NodeKind::ImplBlock(x) => &x.items,
            NodeKind::StructDef(x) => &x.items,
            NodeKind::EnumDef(x) => &x.items,
            NodeKind::TypeDef(x) => &x.items,
            NodeKind::ExternType(x) => &x.items,
            _ => continue,
        };
        lines.extend(tested_lines(items));
    }
    lines
}
