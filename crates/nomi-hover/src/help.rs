//! The signature of the call that a place is in, and which of its parameters
//! the place fills.
//!
//! The parentheses are found in the file's tokens, since a call that is still
//! being written may have no node. What is called, and which parameter an
//! argument fills, is what the checker recorded for the callee's name. Where
//! it recorded no call, an argument fills the parameter at its own index.

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::elaborate::Fill;
use nomi_check::print::spelled;
use nomi_check::program::{DeclKind, Means};
use nomi_query as query;
use nomi_syntax::ast::{TypeDef, TypeKind};
use nomi_syntax::lexer::lex;
use nomi_syntax::shape::cast;
use nomi_syntax::token::{Token, TokenKind};

use crate::names::doc;
use crate::signature::{self, For, Signature};
use crate::tree::{declaration, Function};
use crate::types::Values;
use crate::At;

/// The help for one call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Help {
    pub signature: Signature,
    /// The doc comment of what is called, in Markdown.
    pub doc: String,
    /// The index of the parameter that the place fills. It is past the last
    /// one for an argument too many.
    pub active: usize,
}

/// The help for the innermost call around a place.
pub fn help_at(at: At) -> Option<Help> {
    let source = &at.sources[at.file];
    let tokens = lex(source.text.as_bytes());
    let end = tokens.partition_point(|x| x.pos < at.pos);
    let (callee, argument) = opened(&tokens[..end])?;
    let named = query::meaning_at(at.program, at.sources, at.file, callee.pos)?;
    // The parentheses after the name that a declaration gives are no call.
    if named.defines {
        return None;
    }
    let call = query::call_at(at.program, at.sources, at.file, callee.pos);
    let (signature, doc) = match named.means {
        Means::Decl(decl) => {
            let runs = call.and_then(|x| query::runs_for(at.program, x));
            of_decl(at, runs.unwrap_or(decl))?
        }
        Means::Local(id) => {
            let ty = named.ty.or(at.program.locals[id].ty)?;
            (of_value(at, &callee.text, ty)?, String::new())
        }
        Means::Field { .. } => (of_value(at, &callee.text, named.ty?)?, String::new()),
        _ => return None,
    };
    let fills = call.and_then(|x| {
        let is_it = |x: &Fill| *x == Fill::Argument(argument);
        x.slots.iter().position(is_it)
    });
    let is_piped = call.is_some_and(|x| x.slots.contains(&Fill::Piped));
    let own = argument + usize::from(is_piped);
    Some(Help {
        signature,
        doc,
        active: fills.unwrap_or(own),
    })
}

/// The name before the last parenthesis of `tokens` that is not closed, and
/// how many commas of its own follow it.
fn opened<'t, 's>(tokens: &'t [Token<'s>]) -> Option<(&'t Token<'s>, usize)> {
    let (mut depth, mut commas) = (0usize, 0);
    for (i, token) in tokens.iter().enumerate().rev() {
        match token.kind {
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth += 1,
            TokenKind::LParen if depth == 0 => {
                let name = callee(&tokens[..i]);
                return Some((name?, commas));
            }
            // What is before the brace of a literal is no argument.
            TokenKind::LBracket | TokenKind::LBrace if depth == 0 => commas = 0,
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth -= 1,
            TokenKind::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    None
}

/// The name that ends `tokens`, before any type arguments.
fn callee<'t, 's>(tokens: &'t [Token<'s>]) -> Option<&'t Token<'s>> {
    let mut depth = 0usize;
    for token in tokens.iter().rev() {
        match token.kind {
            TokenKind::Gt => depth += 1,
            TokenKind::Lt => depth = depth.checked_sub(1)?,
            TokenKind::Ident | TokenKind::TypeIdent if depth == 0 => return Some(token),
            _ if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// What the function `decl` is called with, or a type over a tuple.
fn of_decl(at: At, decl: DeclId) -> Option<(Signature, String)> {
    let (program, sources) = (at.program, at.sources);
    let path = declaration(program, sources, decl)?;
    let shape = path.last()?.shape;
    let doc = doc(shape).to_string();
    if program.decls[decl].kind != DeclKind::Distinct {
        let of = For::Declared(signature::owner(program, decl));
        let mut signature = signature::function(program, sources, decl, of)?;
        // A result that no annotation writes is not a part of the help.
        if let Some(of) = Function::of(shape).filter(|x| x.ret.is_none() && x.answers == "Unit") {
            let answer = format!(" -> {}", of.answers);
            if let Some(kept) = signature.label.strip_suffix(&answer) {
                signature.label = kept.to_string();
            }
        }
        return Some((signature, doc));
    }
    let of = cast::<TypeDef>(shape)?;
    let TypeKind::FuncType(tuple) = &of.inner_type_expr.as_ref()?.kind else {
        return None;
    };
    if tuple.ret.is_some() {
        return None;
    }
    let parameters: Vec<String> = tuple.params.iter().map(spelled).collect();
    let label = format!("{}({})", of.name, parameters.join(", "));
    Some((of_parts(label, parameters), doc))
}

/// What a function that the name `name` holds is called with.
fn of_value(at: At, name: &str, ty: TypeId) -> Option<Signature> {
    let of = at.program.types.as_func(ty)?;
    let values = Values::new(at.program);
    let parameters: Vec<String> = of.params.iter().map(|x| values.text(*x)).collect();
    let ret = values.text(of.ret);
    let label = format!("fn {name}({}) -> {ret}", parameters.join(", "));
    Some(of_parts(label, parameters))
}

/// The signature of what has no declaration with `where` clauses.
fn of_parts(label: String, parameters: Vec<String>) -> Signature {
    Signature {
        label,
        parameters,
        clauses: String::new(),
    }
}
