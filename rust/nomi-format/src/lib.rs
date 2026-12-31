//! `nomi fmt`: one layout for every Nomi source text.
//!
//! [`format()`] parses the text, changes the tree in the few ways the
//! formatter does (`import`, `rewrite`), writes it as a document
//! (`emit` and the modules beside it), and lays the document out
//! (`layout`, `align`).
//!
//! * A `doc::Doc` says where a line may break, and `layout` decides. An
//!   emitter chooses between two forms of a construct by whether one fits,
//!   and for a few by the lines the author gave it.
//! * Every bracketed list is a `list::List`, and every body of statements
//!   is written by `emit::statement_sequence`.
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
//! The rules a user sees are in docs/tooling.md, "Formatting", and are the
//! language owner's to change. The sections below say what the code has to keep
//! for them. `tests/differential.rs` compares the layout with the Go
//! formatter's.
//!
//! # What every layout holds
//!
//! * The formatted text means what the source does ([`same_meaning`]), with
//!   every comment in it.
//! * Formatting it again changes nothing. So a choice may depend only on what
//!   the text that comes of it shows again: the tree, the width, and the few
//!   line breaks that the layout itself keeps.
//!
//! `tests/fuzz.rs` holds both for programs that a generator writes, with a
//! comment put at any place, and lists the breaks that are known.
//!
//! # What fits
//!
//! The width is 100 columns. A group is flat when its flat text fits with what
//! follows it on its line, up to the first place where that may break. So a
//! construct is measured alike whether what follows it is broken for its width
//! or is kept broken as the source has it. A comment after code is not measured
//! (`doc::hidden`): it may pass the width, and never breaks the code.
//!
//! A form that the author chose is broken alone (`doc::local_broken`), without
//! breaking what is around it, which is how a call hugs a literal that is over
//! several lines. For a block that opens on its line only that line counts
//! (`doc::local_broken_block`).
//!
//! An `if` with two branches has a width of its own for one line, 50 columns,
//! unless its `else` is a name, a number or something empty. It says how much
//! is read at once, and has nothing to do with the line's width.
//!
//! # What is kept as it was written
//!
//! * A literal, or a pattern, with a line break after its opening bracket stays
//!   broken. Its author joins it by deleting that one line break. A lambda with
//!   its body below the `->` stays so too, and so do the fields of a struct
//!   type that are on more than one line.
//! * Another list, such as a call's arguments, is laid out by its width. One
//!   that was written one element to a line stays so when it holds an element
//!   that is broken whatever the width (`list::keeps_broken_lines`). A list
//!   broken for its width would otherwise hug that element at the next format.
//!   The same is asked of a short block and of an `or` pattern.
//! * A pipeline over several lines stays stacked.
//! * One blank line between two statements that each take one line stays.
//!
//! # A list, one element to a line
//!
//! A blank line is before and after an element that ends in a pipeline or a
//! chain of operators, when that breaks at its own operator: nothing else shows
//! where the element ends. Whether it breaks depends on the column that the
//! elements start at, so it is asked as the list is written, as it is asked of
//! a statement whether it takes several lines. An emitter marks each operator
//! that may start a line (`doc::Doc::OperatorAt`), and a layout says which did.
//!
//! A list of numbers is filled, as many to a line as fit. A list of anything
//! else is read one element at a time.
//!
//! A literal that is the third of a nest breaks whatever its width
//! (`tree::too_deep`). `[head, ..tail]` counts as no level.
//!
//! # `case`
//!
//! The arms of one `case` have one layout, so that they read as a table. When
//! one of them cannot be on one line, the body of each goes below its `->`,
//! with a blank line between every two arms. An arm is never broken alone.
//!
//! # Parentheses
//!
//! The formatter drops the parentheses around a name, a literal, a call and a
//! field access, and keeps any other that the source has. It adds some where
//! the text would be read otherwise. For an operand that is asked of the
//! parser's own table of precedence
//! (`nomi_syntax::precedence::operand_needs_parens`), and there is no second
//! one here. A word that would open a block at the end of its line is in
//! parentheses too: `(concurrent)`, and `(group)` at the top of a file.
//!
//! # Alignment
//!
//! Alignment is made of a text whose lines are all chosen, so it moves no line
//! break, and what it writes is spaces that the parser does not see. That is
//! why a second format finds the same columns. An item is judged as it is
//! written, without the parentheses that the formatter drops, for the same
//! reason.
//!
//! A mark is no part of the text. It waits for the next text that is written,
//! so it is never among the spaces that a line's end loses.
//!
//! # Comments
//!
//! The parser puts a comment on the element of a list that it is beside, on the
//! statement, the arm or the member that it is above or after, or before an
//! `end` or a bracket. A list with a comment in it has one element to a line.
//!
//! A comment where the grammar has no place for one is on the nearest node. The
//! layout writes it above that node when the node starts a line, and at the end
//! of the line otherwise. It must be read back as the comment of the same
//! thing, so a line that cannot end in it passes it on (`layout::Layout`): a
//! header whose body starts below passes it to the body's first line, an
//! opening bracket to the first element, a binding's `=` to the end of the next
//! line, and an arm's `->` to the line above the arm.
//!
//! A comment in the parentheses around a pattern moves above the statement or
//! the arm that the pattern is in, before anything is laid out (`rewrite`). So
//! no emitter of a pattern has a comment to place, but for those of its
//! elements.
//!
//! A comment after an operand, before an operator that starts the next line,
//! ends the operand's line, and the operator starts the next one.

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
