//! The colors of names, which an editor paints over those of its grammar.

use std::collections::{BTreeSet, HashMap};

use nomi_complete::InCatalog;
use nomi_effects::Mark;
use nomi_query::{tokens, Token, TokenKind};
use nomi_syntax::ast::{AttachedTest, Node, NodeKind};
use nomi_syntax::shape::{cast, Shape, View as Field};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::catalogs;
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

/// The modifiers, each a bit of an answer. A name has `effect` when the lowered
/// program says that what it calls, or the function it declares, can act.
const MODIFIERS: [&str; 3] = ["readonly", "attachedTest", "effect"];
const READONLY: u32 = 1;
const ATTACHED_TEST: u32 = 1 << 1;
const EFFECT: u32 = 1 << 2;

/// What the server says of its tokens when it starts.
pub fn provider() -> Value {
    json!({
        "legend": {"tokenTypes": TYPES, "tokenModifiers": MODIFIERS},
        "full": true,
    })
}

pub fn type_of(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Function => "function",
        TokenKind::Struct => "struct",
        TokenKind::Enum => "enum",
        TokenKind::Variant => "enumMember",
        TokenKind::Type => "type",
        TokenKind::Interface => "interface",
        TokenKind::Module => "module",
        TokenKind::Parameter => "parameter",
        TokenKind::Binding | TokenKind::Once => "variable",
        TokenKind::Old | TokenKind::Keyword => "keyword",
        TokenKind::Option => "property",
        TokenKind::Number => "number",
        TokenKind::Quoted => "string",
        TokenKind::Mark => "operator",
    }
}

/// Whether a token is what `marks` say acts. The last name of what is called
/// is.
pub fn acting(marks: &[Mark]) -> impl Fn(&Token) -> bool {
    // What acts, by where it ends.
    let mut acting: HashMap<_, Vec<_>> = HashMap::new();
    for mark in marks.iter().filter(|x| x.acts) {
        let start = (mark.at.line, mark.at.col);
        acting.entry(mark.end).or_default().push(start);
    }
    move |token| {
        let (line, col) = (token.pos.line as i32, token.pos.col as i32);
        let from = |end: i32| acting.get(&(line, end)).into_iter().flatten();
        let end = col + token.len as i32;
        from(end).any(|x| *x <= (line, col)) || from(col).any(|x| *x == (line, col))
    }
}

/// The answer to `textDocument/semanticTokens/full`: five numbers for each
/// token, the first two from the start of the one before it. `marks` is what is
/// known of the effects in the file.
pub fn semantic_tokens(at: &At, marks: &[Mark]) -> Value {
    let acts = acting(marks);
    let (program, sources) = (&at.view.program, &at.view.sources);
    let lines = Lines::new(at.view.text(at.file));
    let tested = tested_lines(&sources[at.file].tree);
    let modified = |token: Token| {
        let mut modifiers = 0;
        if token.kind == TokenKind::Once {
            modifiers |= READONLY;
        }
        if tested.contains(&token.pos.line) {
            modifiers |= ATTACHED_TEST;
        }
        if acts(&token) {
            modifiers |= EFFECT;
        }
        (token, modifiers)
    };
    // The grammar of an editor knows a module by where it stands.
    let mut all = tokens(program, sources, at.file);
    all.retain(|x| x.kind != TokenKind::Module);
    encoded(&lines, all.into_iter().map(modified))
}

/// [`semantic_tokens`] of a catalog.
pub fn of_catalog(asked: &InCatalog) -> Value {
    let mut all = catalogs::tokens(asked);
    all.sort_by_key(|x| x.pos);
    encoded(&Lines::new(asked.text), all.into_iter().map(|x| (x, 0)))
}

/// The numbers of `tokens`, each with its modifiers, which are in the order of
/// the text.
fn encoded(lines: &Lines, tokens: impl Iterator<Item = (Token, u32)>) -> Value {
    let mut data: Vec<u32> = Vec::new();
    let mut before = lines.position(Pos::new(1, 1));
    for (token, modifiers) in tokens {
        let range = lines.range(token.pos, token.pos.right(token.len));
        let (start, end) = (range.start, range.end);
        let name = type_of(token.kind);
        let number = TYPES.iter().position(|x| *x == name).unwrap_or_default();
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
