//! What an editor shows about a place in a checked program: the text of a
//! hover, and the signature of the call around a place.
//!
//! An answer is plain data: Markdown, and the bytes of the text that it is
//! about. Nothing here knows an editor's protocol, so the language server,
//! the browser's editor and `std::compiler` can all ask it.
//!
//! What a name means, what a call runs and what type a value has is
//! `nomi-query`'s and the checker's to say. This crate only writes it. What a
//! declaration says of itself, its signature and its doc comment, is read
//! from its syntax, so a body that was not checked is no obstacle.
//!
//! # A hover
//!
//! [`hover_at`] asks each part in this order, and the first that knows the
//! place answers:
//!
//! - `keywords`: a word of the language. [`keyword_docs`] has the text of each
//!   one, and `flow` the types of the construct around it.
//! - `shapes`: a mark, such as a bracket, a comma, `|>` (`pipes`), an operator
//!   (`operators`) or the arrow of a lambda (`lambdas`).
//! - `tagged`: the type before a typed literal's string.
//! - `literals`: a number, a string, a list.
//! - `names`: everything that has a name, and `modules` for an import and
//!   `type_params` for a type parameter.
//!
//! Inside a typed literal `tagged` adds what the literal around the place is.
//! A `site::Site` is what they all read: the nodes around the place, and what
//! the checker recorded about each.
//!
//! # A signature
//!
//! [`signature`] is how a declaration is spelled. A hover, the help for a call
//! and a completion show the same text. [`help::help_at`] answers for the call
//! around a place, from the call that the checker recorded, so a local, a
//! function of a module and a piped call have their help too.
//!
//! [`types`] writes the type of a value at one place. A type parameter that
//! the place gives no type is `_` there.
//!
//! # What it does not say
//!
//! A hover has no line for the effects of a call or a function, which take the
//! lowered program: `nomi_effects::Program::marks` has them, and the language
//! server adds them. It has none for the value of a literal that only running
//! code finds.
//! It does not say what a conversion costs, which the checker does not record.
//!
//! The Go code (`internal/hoverdoc`) is the specification of the text.

mod examples;
mod flow;
pub mod help;
pub mod keyword_docs;
mod keywords;
mod lambdas;
mod literals;
mod locales;
mod modules;
mod names;
mod operators;
mod pipes;
mod shapes;
pub mod signature;
mod site;
mod tagged;
pub mod tree;
mod type_params;
pub mod types;

pub use examples::attached;
pub use locales::param_doc;
pub use names::{
    answers_for, described, in_reference, interface_function, subtype_note, with_params, Described,
};

use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_syntax::token::Pos;

use crate::tagged::Note;

/// What to show at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hover {
    pub markdown: String,
    /// Where the part of the text that it is about starts.
    pub start: Pos,
    /// Where that ends: the first byte after it.
    pub end: Pos,
}

/// A checked program, and the place in it that is asked about.
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub program: &'a Program,
    pub sources: &'a Sources,
    pub file: FileId,
    pub pos: Pos,
}

/// What to show at a place. Nothing where there is only text.
pub fn hover_at(at: At) -> Option<Hover> {
    let found = keywords::hover(at).or_else(|| locales::hover(at));
    if let Some(found) = found.or_else(|| shapes::hover(at)) {
        return Some(found);
    }
    let own = tagged::tag(at).or_else(|| literals::hover(at));
    let own = own.or_else(|| names::hover(at));
    match (own, tagged::note(at)) {
        (None, Some(Note::Whole(whole))) => Some(whole),
        (Some(mut own), Some(Note::Whole(Hover { markdown: text, .. }) | Note::Slot(text))) => {
            add(&mut own.markdown, &text);
            Some(own)
        }
        (own, _) => own,
    }
}

/// `code` in a fence.
pub(crate) fn fence(code: &str) -> String {
    format!("```nomi\n{code}\n```")
}

/// Adds the paragraph `text` to `out`, when it says something.
pub(crate) fn add(out: &mut String, text: &str) {
    if !text.is_empty() {
        out.push_str("\n\n");
        out.push_str(text);
    }
}
