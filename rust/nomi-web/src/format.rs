//! Formats what an editor on the page holds (`nomiFormat` and
//! `nomiFormatTestBody` in cmd/nomi-wasm).

use nomi_syntax::ast::AttachedTest;
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;
use serde_json::Value;

use crate::run::answer;

fn told(made: Result<String, Failure>) -> Value {
    match made {
        Ok(text) => answer(text.as_bytes(), "", None),
        Err(why) => {
            let why = why.at(Pos::default()).to_string();
            answer(b"", &why, None)
        }
    }
}

pub fn source(text: &str) -> Value {
    let made = nomi_format::format(text.as_bytes());
    told(made.map(|x| String::from_utf8_lossy(&x).into_owned()))
}

/// The body of a test in a doc comment, which is written without its `//!`.
pub fn test_body(text: &str) -> Value {
    told(body(text))
}

/// The body of such a test as the formatter writes it in the comment.
pub fn body(text: &str) -> Result<String, Failure> {
    let body = text.trim_end_matches('\n');
    if body.trim().is_empty() {
        return Ok(String::new());
    }
    let lines = body.split('\n').map(|x| match x.trim().is_empty() {
        true => "//!\n".to_string(),
        false => format!("//! {x}\n"),
    });
    let source = lines.collect::<String>() + "fn reference() end\n";
    parse_file(&lex(source.as_bytes())).map(|file| {
        let mut parts = Vec::new();
        for node in &file.nodes {
            walk(node.view(), &mut |_, shape| {
                if let Some(test) = cast::<AttachedTest>(shape) {
                    parts.push(nomi_format::render_attached(test));
                }
                true
            });
        }
        parts.retain(|x| !x.is_empty());
        parts.join("\n\n")
    })
}
