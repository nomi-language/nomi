//! What the editors on the site's pages show of a block: the colors of names,
//! what is under the pointer and what can be typed (`nomiSemTokens`,
//! `nomiHover` and `nomiCompleteIn` in cmd/nomi-wasm).
//!
//! A block is checked for what the parser reads of it. A file that its program
//! does not reach is checked as a program of its own. The last block stays,
//! with what was worked out of it, since a page asks several things of a text.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use nomi_check::arena::FileId;
use nomi_check::source::Stop;
use nomi_compile::effects;
use nomi_complete::{complete, Asked, ItemKind};
use nomi_effects::Mark;
use nomi_lsp::library::Library;
use nomi_lsp::position::{Lines, Position};
use nomi_lsp::view::View;
use nomi_lsp::{hover, tokens};
use nomi_query::{Token, TokenKind};
use nomi_syntax::ast::{Node, NodeKind};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_all;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::block::{sections, Block, ALONE, ROOT};
use crate::packages;
use crate::run::{named, reading};

/// How many completions the page shows.
const COMPLETIONS: usize = 50;

/// A program of the block, and what its lowering says of the effects.
struct Read {
    view: View,
    marks: Vec<Mark>,
}

struct Open {
    source: String,
    block: Block,
    /// The program that each file is read in. The page shows several.
    programs: BTreeMap<String, Option<Arc<Read>>>,
    main: Option<Arc<Read>>,
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);

fn library() -> Option<&'static Arc<Library>> {
    static LIBRARY: LazyLock<Option<Arc<Library>>> =
        LazyLock::new(|| Library::load().ok().map(Arc::new));
    LIBRARY.as_ref()
}

fn never() -> Stop {
    Arc::new(|| false)
}

impl Read {
    /// The program that starts in a file of the block that is written.
    fn of(file: &str) -> Option<Arc<Read>> {
        let path = Path::new(ROOT).join(file);
        let reading = reading(true);
        let view = View::check(
            library()?,
            std::slice::from_ref(&path),
            &reading,
            None,
            &never(),
        );
        let view = match view {
            Ok(view) => view,
            Err(_) => View::alone(library()?, &path, &reading)?,
        };
        let entry = view.file(&path)?;
        let loaded = view.starting_in(entry, never());
        let lowered = effects::lowered(&loaded, view.program.clone(), reading.settings);
        let marks = lowered.map_or(Vec::new(), |x| x.marks);
        Some(Arc::new(Read { view, marks }))
    }

    fn file(&self, name: &str) -> Option<FileId> {
        self.view.file(&Path::new(ROOT).join(name))
    }

    fn marks_in(&self, name: &str) -> Vec<Mark> {
        let is_it = |x: &&Mark| named(Path::new(&x.at.file)) == name;
        self.marks.iter().filter(is_it).cloned().collect()
    }
}

/// What `of` answers of the file `name` of the block.
fn in_file<T>(source: &str, name: &str, of: impl FnOnce(&Read, FileId) -> T) -> Option<T> {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    if open.as_ref().is_none_or(|x| x.source != source) {
        // The one before goes first, so that two are never held.
        *open = None;
        let block = Block::read(source).ok()?;
        block.write(Path::new(ROOT)).ok()?;
        let main = Read::of(&block.entry);
        *open = Some(Open {
            source: source.to_string(),
            block,
            programs: BTreeMap::new(),
            main,
        });
    }
    let open = open.as_mut()?;
    if !open.block.files.contains_key(name) {
        return None;
    }
    let read = open.programs.entry(name.to_string()).or_insert_with(|| {
        // A run since then may have written another block.
        let main = open.main.clone();
        let reached = main.filter(|x| x.file(name).is_some());
        reached.or_else(|| {
            open.block.write(Path::new(ROOT)).ok()?;
            Read::of(name)
        })
    });
    let read = read.as_ref()?;
    Some(of(read, read.file(name)?))
}

/// The name that the page gives a file, and the one that the block has it by:
/// the only file of a source with no markers has any.
fn file_of<'n>(source: &str, name: &'n str) -> &'n str {
    match sections(source).is_empty() {
        true => ALONE,
        false => name,
    }
}

/// The lines of a statement at the top of a file, when it imports.
fn import_lines(node: &Node) -> Option<RangeInclusive<u32>> {
    let is_import = matches!(
        node.kind,
        NodeKind::ImportStmt(_) | NodeKind::ImportBlock(_)
    );
    let span = node.head.span;
    is_import.then_some(span.start.line..=span.end.line)
}

/// The names of a file with what an editor paints each as. The page's own
/// grammar paints the path of an import.
fn tokens_of(source: &str, name: &str) -> Vec<Value> {
    let of = |read: &Read, file: FileId| {
        let marks = read.marks_in(name);
        let acts = tokens::acting(&marks);
        let view = &read.view;
        let lines = Lines::new(view.text(file));
        let all = nomi_query::tokens(&view.program, &view.sources, file);
        let tree = view.sources[file].tree.iter();
        let imports: Vec<_> = tree.filter_map(import_lines).collect();
        let is_path = |x: &Token| {
            let is_in = |lines: &RangeInclusive<u32>| lines.contains(&x.pos.line);
            x.kind == TokenKind::Module && imports.iter().any(is_in)
        };
        let told = all.into_iter().filter(|x| !is_path(x)).map(|token| {
            let range = lines.range(token.pos, token.pos.right(token.len));
            let (start, end) = (range.start, range.end);
            let mut out = json!({
                "line": start.line + 1,
                "col": start.character + 1,
                "len": end.character - start.character,
                "type": tokens::type_of(token.kind),
            });
            if acts(&token) {
                out["effect"] = true.into();
            }
            out
        });
        told.collect()
    };
    in_file(source, name, of).unwrap_or_default()
}

/// The lines that every program has: those of its imports, and the first and
/// the last of `fn main`. None of a text that does not parse.
fn frame_lines(text: &str) -> Option<Vec<u32>> {
    let nodes = parse_all(&lex(text.as_bytes())).ok()?;
    let mut lines = Vec::new();
    let mut has_main = false;
    for node in &nodes {
        lines.extend(import_lines(node).into_iter().flatten());
        if let NodeKind::FuncDef(x) = &node.kind {
            if &*x.name == "main" && !has_main {
                has_main = true;
                let span = node.head.span;
                lines.push(span.start.line);
                if span.end.line != span.start.line {
                    lines.push(span.end.line);
                }
            }
        }
    }
    lines.sort_unstable();
    Some(lines)
}

fn text_of(source: &str, name: &str) -> String {
    match sections(source).iter().rev().find(|x| x.name == name) {
        Some(section) => section.text.to_string(),
        None => source.to_string(),
    }
}

/// The colors of the one file of `source`, or of each of `files`.
pub fn semantic_tokens(source: &str, files: Option<Vec<&str>>) -> Value {
    let Some(files) = files else {
        return json!({"tokens": tokens_of(source, ALONE), "frame": frame_lines(source)});
    };
    let (mut tokens, mut frames) = (json!({}), json!({}));
    for name in files {
        tokens[name] = tokens_of(source, file_of(source, name)).into();
        frames[name] = json!(frame_lines(&text_of(source, name)));
    }
    json!({"tokens": tokens, "frame": frames})
}

/// A place as the page has it: a line and a UTF-16 column, both from 1.
fn pos_of(lines: &Lines, line: u32, col: u32) -> Pos {
    lines.pos(Position {
        line: line.saturating_sub(1),
        character: col.saturating_sub(1),
    })
}

pub fn hover(source: &str, name: &str, line: u32, col: u32) -> String {
    let name = file_of(source, name);
    let of = |read: &Read, file: FileId| {
        let view = &read.view;
        let pos = pos_of(&Lines::new(view.text(file)), line, col);
        let found = nomi_hover::hover_at(nomi_hover::At {
            program: &view.program,
            sources: &view.sources,
            file,
            pos,
        })?;
        let marks = read.marks_in(name);
        let mut told = vec![&*found.markdown];
        told.extend(hover::effects(&marks, pos, found.start));
        Some(told.join("\n\n"))
    };
    in_file(source, name, of).flatten().unwrap_or_default()
}

/// A kind of completion as the page shows it.
fn word(of: ItemKind) -> &'static str {
    match of {
        ItemKind::Text => "text",
        ItemKind::Method => "method",
        ItemKind::Function => "function",
        ItemKind::Field => "field",
        ItemKind::Variable => "local",
        ItemKind::Class => "type",
        ItemKind::Interface => "interface",
        ItemKind::Module => "module",
        ItemKind::Property => "property",
        ItemKind::Value => "value",
        ItemKind::Enum => "enum",
        ItemKind::Keyword => "keyword",
        ItemKind::Snippet => "snippet",
        ItemKind::File => "file",
        ItemKind::Folder => "folder",
        ItemKind::EnumMember => "variant",
        ItemKind::Constant => "constant",
        ItemKind::Struct => "struct",
    }
}

/// The first paragraph of a doc comment that is no heading and no example.
fn first_paragraph(doc: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in doc.split('\n') {
        let is_text =
            !line.trim().is_empty() && !line.starts_with(['#']) && !line.starts_with("```");
        match is_text {
            true => out.push(line),
            false if !out.is_empty() => break,
            false => {}
        }
    }
    out.join("\n")
}

pub fn completions(source: &str, name: &str, line: u32, col: u32) -> Value {
    let name = file_of(source, name);
    let of = |read: &Read, file: FileId| {
        let view = &read.view;
        let text = view.text(file);
        let lines = Lines::new(text);
        let found = complete(&Asked {
            program: &view.program,
            sources: &view.sources,
            file,
            text,
            pos: pos_of(&lines, line, col),
            trigger: "",
            snippets: false,
            packages: &packages::named(&Path::new(ROOT).join(name)),
            outside: &[],
        })?;
        // Accepting one with an import adds that, which the page does not
        // write.
        let own = found.items.iter().filter(|x| x.import.is_none());
        let column = |offset: usize| lines.position(lines.at(offset)).character;
        let told = own.take(COMPLETIONS + 1).map(|x| {
            let mut out = json!({
                "label": x.label,
                "kind": word(x.kind),
                "detail": x.detail,
                "insert": x.text,
                "from": column(x.start),
                "to": column(x.end),
            });
            let doc = first_paragraph(&x.doc);
            if !doc.is_empty() {
                out["doc"] = doc.into();
            }
            out
        });
        let mut items: Vec<Value> = told.collect();
        let is_cut = items.len() > COMPLETIONS;
        items.truncate(COMPLETIONS);
        Some(json!({"items": items, "cut": is_cut}))
    };
    let found = in_file(source, name, of).flatten();
    found.unwrap_or_else(|| json!({"items": [], "cut": false}))
}
