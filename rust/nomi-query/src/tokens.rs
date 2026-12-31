//! What each name of a file is, which an editor colors it by.

use std::collections::BTreeMap;

use nomi_check::arena::{DeclId, FileId};
use nomi_check::program::{DeclKind, LocalKind, Means, Program};
use nomi_check::rules::keywords::body_place;
use nomi_check::source::Sources;
use nomi_phrase::{pieces, PieceKind};
use nomi_syntax::ast::{KeywordDecl, NodeKind};
use nomi_syntax::token::Pos;

use crate::place::name_at;
use crate::scope::target;

/// A name in the text, or a part of the text of a `phrase` or a `noun`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub pos: Pos,
    /// In bytes.
    pub len: usize,
    pub kind: TokenKind,
}

/// What a [`Token`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Function,
    Struct,
    Enum,
    Variant,
    /// A `type`, a `subtype`, an alias, a type of the host or a type parameter.
    Type,
    Interface,
    /// A module, or a directory of them.
    Module,
    Parameter,
    Binding,
    Once,
    /// `old` in an update.
    Old,
    // In the text of a `phrase` or a `noun`.
    Keyword,
    /// The name of an option.
    Option,
    Number,
    /// `|text|`
    Quoted,
    /// A brace, `=` or `/`.
    Mark,
}

/// The names of `file`, in the order of the text. The grammar of an editor
/// knows a field by where it stands, so those are left out, and `self`, a local
/// that starts with `_`, and the word `in`, which stands for `Contains`.
pub fn tokens(program: &Program, sources: &Sources, file: FileId) -> Vec<Token> {
    let mut found: BTreeMap<Pos, TokenKind> = BTreeMap::new();
    let mut add = |pos: Pos, kind: Option<TokenKind>| {
        if let Some(kind) = kind {
            found.entry(pos).or_insert(kind);
        }
    };
    // What a name uses comes before what it defines at the same place.
    for (&(of, pos), used) in &program.uses {
        if of == file {
            add(pos, kind_of(program, used.means));
        }
    }
    for name in &program.files[file].imported {
        let means = target(name.target);
        add(name.pos, means.and_then(|x| kind_of(program, x)));
    }
    let mut dotted: BTreeMap<Pos, usize> = BTreeMap::new();
    for (id, decl) in program.decls.iter() {
        if decl.file == file && decl.node.is_some() {
            add(decl.pos, Some(kind_of_decl(program, id)));
            let name = program.text(decl.name);
            if name.contains('.') && !is_member(program, id) {
                dotted.insert(decl.pos, name.len());
            }
        }
    }
    for (_, local) in program.locals.iter().filter(|x| x.1.file == file) {
        // One that is a type alone has no name in the text.
        let name = name_at(&sources[file], local.pos).map(|x| x.1);
        if name == Some(program.text(local.name)) {
            add(local.pos, Some(kind_of_local(local.kind)));
        }
    }
    for (id, param) in program.types.params.iter() {
        // An impl that `derive` makes has the parameters of its type.
        let name = name_at(&sources[file], param.pos).map(|x| x.1);
        if param.file == file && name == Some(program.text(param.name)) {
            add(param.pos, kind_of(program, Means::Param(id)));
        }
    }
    let source = &sources[file];
    let written = found.into_iter().filter_map(|(pos, kind)| {
        let (start, name) = name_at(source, pos)?;
        let is_local = matches!(kind, TokenKind::Parameter | TokenKind::Binding);
        let is_unread = is_local && name.starts_with('_');
        let is_named = start == pos && !matches!(name, "self" | "in") && !is_unread;
        // The declaration of `Json.Error` is of one name.
        let whole = dotted.get(&pos).copied();
        let len = whole.unwrap_or(name.len());
        is_named.then_some(Token { pos, len, kind })
    });
    let mut out: Vec<Token> = written.collect();
    for node in &source.tree {
        if let NodeKind::KeywordDecl(x) = &node.kind {
            message(x, &mut out);
        }
    }
    out.sort_by_key(|x| x.pos);
    out
}

/// Adds the parts of the message of `x`. The words of its text have none.
fn message(x: &KeywordDecl, out: &mut Vec<Token>) {
    let Some(body) = &x.body else { return };
    let is_noun = &*x.keyword == "noun";
    if !is_noun && &*x.keyword != "phrase" {
        return;
    }
    let text = &*body.kind.value;
    let is_param = |name: &str| {
        let mut params = x.params.iter();
        // How many of a noun there are is what its text reads.
        is_noun && name == "count" || params.any(|x| &*x.name == name)
    };
    let place = |at: usize| body_place(x, body.head.pos, at);
    out.extend(message_tokens(text, &is_param, &place));
}

/// The parts of `text`, a message, where `place` has each byte of it. A name of
/// a variable is a parameter where `is_param` says so. A part that is on more
/// than one line has none.
pub fn message_tokens<'t>(
    text: &'t str,
    is_param: &'t dyn Fn(&str) -> bool,
    place: &'t dyn Fn(usize) -> Pos,
) -> impl Iterator<Item = Token> + 't {
    pieces(text).into_iter().filter_map(move |piece| {
        let span = piece.span;
        let (start, end) = (place(span.start), place(span.end));
        if start.line != end.line {
            return None;
        }
        let kind = match piece.kind {
            PieceKind::Keyword => TokenKind::Keyword,
            PieceKind::Variable if is_param(&text[span.start + 1..span.end]) => {
                TokenKind::Parameter
            }
            PieceKind::Variable => TokenKind::Binding,
            PieceKind::Function => TokenKind::Function,
            PieceKind::Option => TokenKind::Option,
            PieceKind::Markup => TokenKind::Type,
            PieceKind::Name => TokenKind::Variant,
            PieceKind::Number => TokenKind::Number,
            PieceKind::Quoted => TokenKind::Quoted,
            PieceKind::Mark => TokenKind::Mark,
        };
        let len = (end.col - start.col) as usize;
        let pos = start;
        Some(Token { pos, len, kind })
    })
}

/// Whether the name of `decl` is written without that of the type it is in.
fn is_member(program: &Program, decl: DeclId) -> bool {
    let decl = &program.decls[decl];
    decl.parent.is_some() || decl.holder.is_some()
}

fn kind_of(program: &Program, means: Means) -> Option<TokenKind> {
    match means {
        Means::Decl(decl) => Some(kind_of_decl(program, decl)),
        Means::Local(local) => Some(kind_of_local(program.locals[local].kind)),
        Means::Param(_) => Some(TokenKind::Type),
        Means::Old => Some(TokenKind::Old),
        Means::Module(_) | Means::Directory(_) => Some(TokenKind::Module),
        Means::Field { .. } | Means::Wildcard => None,
    }
}

fn kind_of_decl(program: &Program, decl: DeclId) -> TokenKind {
    match program.decls[decl].kind {
        DeclKind::Struct => TokenKind::Struct,
        DeclKind::Enum => TokenKind::Enum,
        DeclKind::Variant => TokenKind::Variant,
        DeclKind::Distinct | DeclKind::HostType | DeclKind::Alias => TokenKind::Type,
        DeclKind::Interface => TokenKind::Interface,
        DeclKind::Member | DeclKind::Function | DeclKind::HostFunction => TokenKind::Function,
        DeclKind::Once => TokenKind::Once,
    }
}

fn kind_of_local(kind: LocalKind) -> TokenKind {
    match kind {
        LocalKind::Param => TokenKind::Parameter,
        LocalKind::Binding => TokenKind::Binding,
    }
}
