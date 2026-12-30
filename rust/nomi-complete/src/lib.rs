//! What an editor can offer at a place in a program: the names, the fields,
//! the keywords and the snippets that can stand there.
//!
//! [`complete`] answers with plain data. An [`Item`] says what it is, what it
//! writes over which bytes of the text, and which import it needs. Nothing
//! here knows an editor's protocol.
//!
//! # Two texts
//!
//! The text at a cursor is half typed. So it is parsed again, with a word at
//! the cursor that no one writes and with what completes the construct around
//! it, and the way from the root of that tree to the word says what the
//! position is (`place`). Where no such parse keeps the word the tokens say
//! it. The names, the scopes and the types are the checked program's, which
//! may be of an earlier text. `positions` leads from one to the other.
//!
//! # A request
//!
//! - `text` reads the characters around the cursor: whether a trigger
//!   character can lead anywhere, what the word is, which brackets are open.
//! - `place` says what the position is, a `place::Kind`.
//! - `candidates` asks, for that kind, the parts that know what can stand
//!   there: `names`, `fields`, `pipe`, `arguments`, `imports`, `keywords`,
//!   `build`, `params` and `stubs`.
//! - `types` has the type of an expression in the new tree, from what the
//!   checker recorded at the same place, or from the names in it, and the type
//!   that the place expects.
//! - `rank` keeps what matches the word and orders it, and
//!   `request::Request::render` writes each.
//!
//! # Manifests and catalogs
//!
//! [`manifest`] completes in a `nomi.toml` and a `nomi-workspace.toml`, and
//! [`catalog`] in a catalog of translations. Neither parses the file, which
//! does not read while it is typed: they look at its lines.
//!
//! The signature and the documentation of an item are its hover's
//! (`nomi_hover::described`).
//!
//! The Go code (`internal/completion`) is the specification of the items.

mod arguments;
mod bodies;
mod build;
mod candidates;
mod catalog;
mod fields;
mod fill;
mod imports;
mod keywords;
mod literals;
mod manifest;
mod names;
mod outside;
mod params;
mod pipe;
mod place;
mod positions;
mod rank;
mod request;
mod stubs;
mod text;
mod types;

use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_syntax::token::Pos;

pub use candidates::complete;
pub use catalog::{catalog, InCatalog};
pub use fill::Fill;
pub use manifest::{manifest, InManifest, ManifestPlace};
pub use outside::{declared, Declared, Outside};

/// What is asked.
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    pub program: &'a Program,
    pub sources: &'a Sources,
    pub file: FileId,
    /// The text of the file as the editor has it, which may be a later one
    /// than the program's.
    pub text: &'a str,
    /// The cursor, in that text.
    pub pos: Pos,
    /// The character that opened the completion, or "" for one that the user
    /// asked for or a word opened.
    pub trigger: &'a str,
    /// Whether the editor writes snippets.
    pub snippets: bool,
    /// The packages that the manifest names, as an import names them.
    pub packages: &'a [String],
    /// The files of the package that the program does not read.
    pub outside: &'a [Outside],
}

#[derive(Clone, Debug, Default)]
pub struct Completion {
    /// The best first.
    pub items: Vec<Item>,
    /// Whether a longer word has items that are not here.
    pub is_incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
    /// One line: its signature, or what it is.
    pub detail: String,
    /// In Markdown, or nothing.
    pub doc: String,
    /// What an editor matches with what is typed, in place of the label.
    pub filter: Option<String>,
    /// What replaces the bytes from `start` to `end`.
    pub text: String,
    pub is_snippet: bool,
    pub start: usize,
    pub end: usize,
    pub indent: Indent,
    /// The import that the item needs and the file does not have.
    pub import: Option<Import>,
}

impl Item {
    /// One that writes its label over the bytes from `start` to `end`.
    fn plain(label: &str, kind: ItemKind, start: usize, end: usize) -> Item {
        Item {
            label: label.to_string(),
            kind,
            detail: String::new(),
            doc: String::new(),
            filter: None,
            text: label.to_string(),
            is_snippet: false,
            start,
            end,
            indent: Indent::Default,
            import: None,
        }
    }
}

/// What is offered, in the words that editors share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Text,
    Method,
    Function,
    Field,
    Variable,
    Class,
    Interface,
    Module,
    Property,
    Value,
    Enum,
    Keyword,
    Snippet,
    File,
    Folder,
    EnumMember,
    Constant,
    Struct,
}

/// How an editor indents the later lines of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    /// As it likes.
    Default,
    /// Not at all: they are written for their place.
    AsIs,
    /// As the line that the text starts on.
    Adjust,
}

/// A module, or a member of one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Import {
    /// The names of the module's path.
    pub path: Vec<String>,
    pub member: Option<String>,
}

impl Import {
    /// As an import writes it.
    pub fn text(&self) -> String {
        let path = self.path.join("::");
        match &self.member {
            Some(member) => format!("{path}.{member}"),
            None => path,
        }
    }
}
