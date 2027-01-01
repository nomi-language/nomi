//! An open document: the text an editor holds, and its tree.

use std::path::PathBuf;
use std::sync::OnceLock;

use nomi_syntax::ast::Node;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;

use crate::position::Lines;

/// One text of a document. An edit makes another document, so what a request
/// was given does not change under it.
pub struct Document {
    /// The URI as the client writes it.
    pub uri: String,
    pub path: PathBuf,
    pub text: String,
    parsed: OnceLock<Parsed>,
}

pub struct Parsed {
    /// The tree, with an error node for what does not parse.
    pub nodes: Vec<Node>,
    pub errors: Vec<ParseError>,
}

impl Document {
    pub fn new(uri: String, path: PathBuf, text: String) -> Document {
        Document {
            uri,
            path,
            text,
            parsed: OnceLock::new(),
        }
    }

    pub fn parsed(&self) -> &Parsed {
        self.parsed.get_or_init(|| parse(&self.text))
    }

    pub fn lines(&self) -> Lines<'_> {
        Lines::new(&self.text)
    }
}

pub fn parse(text: &str) -> Parsed {
    let read = parse_resilient(&lex(text.as_bytes()));
    Parsed {
        nodes: read.nodes,
        errors: read.errors,
    }
}
