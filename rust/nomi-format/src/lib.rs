//! `nomi fmt`: one layout for every Nomi source text.
//!
//! [`format`] parses the text, changes the tree in the few ways the
//! formatter does ([`import`], [`rewrite`]), writes it as a document
//! ([`emit`] and the modules beside it), and lays the document out
//! ([`layout`], [`align`]).
//!
//! * A [`doc::Doc`] says where a line may break, and [`layout`] decides. An
//!   emitter chooses between two forms of a construct by whether one fits,
//!   and for a few by the lines the author gave it.
//! * Every bracketed list is a [`list::List`], and every body of statements
//!   is written by [`emit::statement_sequence`].
//! * A comment is on the node the parser put it on. Where the grammar has no
//!   place for one, the layout holds it until its line can end in it.
//!
//! [`render_node`] writes one node alone, as the report of an assertion shows
//! an expression, and [`render_attached`] the code of a test in a doc comment.
//!
//! The parser limits how deep a text nests, but not how long a chain is, and
//! each link of one is a call deeper here. A chain of some 4,000 operators or
//! `else if`s overflows a stack of 8 MB.
//!
//! The Go formatter (`internal/format`) is the specification: the layout is
//! the language owner's, and `tests/differential.rs` compares the two.

mod align;
mod control;
mod decl;
mod doc;
mod emit;
mod expr;
mod import;
mod layout;
mod list;
mod meaning;
mod pattern;
mod pipe;
mod rewrite;
mod string;
mod tree;
mod types;

pub use meaning::same_meaning;
use nomi_syntax::ast::{AttachedTest, ImportStmt, Node, NodeKind};
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::lexer::{lex, shebang};
use nomi_syntax::parser::{parse_file, File};
use nomi_syntax::token::TokenKind;

/// `source` as the formatter writes it, or the first error of a text that
/// does not parse, which is then left as it is.
pub fn format(source: &[u8]) -> Result<Vec<u8>, Failure> {
    let tokens = lex(source);
    let mut file = parse_file(&tokens)?;
    let first_line = tokens
        .iter()
        .find(|t| !matches!(t.kind, TokenKind::Newline | TokenKind::BlankLine))
        .filter(|t| t.kind != TokenKind::Eof)
        .map_or(0, |t| t.pos.line);
    let body = match std::str::from_utf8(source) {
        Ok(_) => format_tree(&mut file).into_bytes(),
        // A string is UTF-8, so what is not is in a comment.
        Err(_) => {
            let (text, stand_ins) = replace_bytes(source);
            let mut file = parse_file(&lex(text.as_bytes()))?;
            stand_ins.restore(&format_tree(&mut file))
        }
    };
    let line = trim_end(shebang(source));
    if line.is_empty() {
        return Ok(body);
    }
    let mut out = line.to_vec();
    out.push(b'\n');
    if !body.is_empty() && first_line > 2 {
        out.push(b'\n');
    }
    out.extend(body);
    Ok(out)
}

/// `node` as the formatter writes it at the start of a line. A long one has
/// more than one line.
pub fn render_node(node: &Node) -> String {
    layout::render(&emit::emit(node), doc::WIDTH)
}

/// An import without its keyword, with its names in order.
pub fn render_import(import: &ImportStmt) -> String {
    let mut sorted = import.clone();
    import::sort_names(&mut sorted);
    let body = import::emit_body(&sorted);
    layout::render(&body, doc::WIDTH)
}

/// `imports` sorted, each on lines of its own. They are grouped as they are,
/// and what is no import, and any comment above one, is left out.
pub fn render_imports(mut imports: Vec<Node>) -> String {
    import::sort_runs(&mut imports);
    import::unwrap_single_blocks(&mut imports);
    let lines = imports.iter().filter_map(|x| match &x.kind {
        NodeKind::ImportStmt(x) => Some(import::emit_import(x)),
        NodeKind::ImportBlock(x) => Some(import::emit_import_block(x)),
        _ => None,
    });
    let lines = lines.map(|x| layout::render(&x, doc::WIDTH));
    lines.collect::<Vec<_>>().join("\n")
}

/// The code of a test in a doc comment, without the `//!` before each line.
pub fn render_attached(test: &AttachedTest) -> String {
    let body = &test.body.kind.stmts;
    let text = layout::render(&emit::emit_statements(body, false), doc::WIDTH);
    text.strip_suffix('\n').unwrap_or(&text).to_string()
}

/// `line` without the spaces and tabs at its end.
fn trim_end(line: &[u8]) -> &[u8] {
    let end = line.iter().rposition(|b| !matches!(b, b' ' | b'\t'));
    &line[..end.map_or(0, |i| i + 1)]
}

fn format_tree(file: &mut File) -> String {
    import::normalize_imports(&mut file.nodes);
    rewrite::rewrite(&mut file.nodes);
    import::unwrap_single_blocks(&mut file.nodes);
    emit::emit_file(&file.nodes, &file.end)
}

/// The characters that stand for the bytes that are not UTF-8: the byte `b`
/// is the character `b - 0x80` after the first.
struct StandIns(u32);

/// `source` with each byte that is not UTF-8 as a private-use character that
/// the text does not hold.
fn replace_bytes(source: &[u8]) -> (String, StandIns) {
    let is_free = |first: &u32| {
        source.utf8_chunks().all(|chunk| {
            let mut chars = chunk.valid().chars();
            chars.all(|c| !(*first..first + 0x80).contains(&u32::from(c)))
        })
    };
    let first = (0xF0000..0xFFF80)
        .step_by(0x80)
        .find(is_free)
        .unwrap_or(0xF0000);
    let mut out = String::with_capacity(source.len() + 16);
    for chunk in source.utf8_chunks() {
        out.push_str(chunk.valid());
        for &b in chunk.invalid() {
            out.extend(char::from_u32(first + u32::from(b & 0x7F)));
        }
    }
    (out, StandIns(first))
}

impl StandIns {
    fn restore(&self, text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len());
        for c in text.chars() {
            match u32::from(c).checked_sub(self.0) {
                Some(b @ 0..0x80) => out.push(b as u8 | 0x80),
                _ => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        out
    }
}
