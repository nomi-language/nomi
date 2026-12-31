//! The functions that an `impl` of an interface does not have yet, each as a
//! whole declaration for the type.
//!
//! The place is read from the tokens: the body of an `impl` takes only
//! declarations, so half a name is an error there, and the block may have no
//! `end` yet.

use std::collections::{HashMap, HashSet};

use nomi_check::print::spelled;
use nomi_check::program::Means;
use nomi_format::render_node;
use nomi_hover::signature::param_name;
use nomi_hover::tree;
use nomi_hover::types::is_self;
use nomi_syntax::ast::{
    ImplBlock, InterfaceDef, InterfaceMethod, Node, NodeKind, Param, TypeExpr, TypeKind, TypeParam,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;
use nomi_syntax::shape::cast;
use nomi_syntax::token::{Token, TokenKind as T};

use crate::bodies::Bodies;
use crate::params::snake_case;
use crate::place::Word;
use crate::request::{escaped, Candidate, Request};
use crate::text::Offsets;
use crate::ItemKind;

/// The formatter's step of indentation.
const STEP: &str = "    ";

/// An `impl` of an interface that the cursor is in, where a declaration can
/// start.
#[derive(Clone)]
pub(crate) struct Site {
    /// Its first line, which reads whatever the body has, and the other
    /// declarations of its body when they parse.
    header: Box<ImplBlock>,
    items: Vec<Node>,
    /// The functions that it has, by its tokens.
    written: HashSet<String>,
    /// Whether the word is after a `fn`, which an item replaces too.
    after_fn: bool,
}

/// The `impl` that `word` starts a line of the body of, alone or after a `fn`,
/// and the word with that `fn`.
pub(crate) fn site(text: &str, word: Word) -> Option<(Site, Word)> {
    if !text[..word.start].contains("impl") {
        return None;
    }
    let offsets = Offsets::new(text);
    let tokens = lex(text.as_bytes());
    let start_of = |x: &Token| offsets.of(x.pos).unwrap_or(text.len());
    let line = offsets.pos(word.start).line;
    let is_first = |x: &Token| x.kind == T::Eof || start_of(x) >= word.start;
    let first = tokens.iter().position(is_first).unwrap_or(tokens.len());
    let is_break = |x: &Token| matches!(x.kind, T::Newline | T::BlankLine);
    let on_line = (0..first).rev().take_while(|x| tokens[*x].pos.line == line);
    let on_line: Vec<usize> = on_line.filter(|x| !is_break(&tokens[*x])).collect();
    let (before, start) = match on_line[..] {
        [] => (first, word.start),
        [at] if tokens[at].kind == T::Fn => (at, start_of(&tokens[at])),
        _ => return None,
    };

    let bodies = Bodies::new(&tokens);
    let block = bodies.around(before)?;
    let open = &tokens[block];
    if open.kind != T::Impl || open.pos.col != 1 {
        return None;
    }
    let (mut depth, mut end_of_header, mut has_for) = (0, block, false);
    for (i, token) in tokens.iter().enumerate().take(before).skip(block + 1) {
        if token.pos.line == open.pos.line && !is_break(token) {
            has_for |= token.kind == T::For;
            end_of_header = i;
        }
        match token.kind {
            T::LBrace | T::LParen | T::LBracket => depth += 1,
            T::RBrace | T::RParen | T::RBracket => depth -= 1,
            _ => {}
        }
    }
    if !has_for || depth != 0 {
        return None;
    }
    let from = start_of(open);
    let header_end = offsets.of(tokens[end_of_header].finish())?;
    let header = block_of(&format!("{} end", text.get(from..header_end)?))?;
    header.interface.as_ref()?;

    // A block without its `end` goes to the next line that is not indented.
    let closed = bodies.end(block);
    let end = match closed {
        Some(end) => start_of(&tokens[end]) + 3,
        None => {
            let mut rest = tokens[before..].iter();
            let next = rest.find(|x| {
                let is_word = x.kind != T::Eof && x.kind != T::End && !is_break(x);
                is_word && x.pos.line > line && x.pos.col == 1
            });
            next.map_or(text.len(), start_of)
        }
    };
    let mut written = HashSet::new();
    for (i, token) in tokens.iter().enumerate().skip(block + 1) {
        if token.kind == T::Eof || start_of(token) >= end {
            break;
        }
        let is_own = token.kind == T::Fn && token.pos.line != line;
        if let Some(name) = tokens.get(i + 1).filter(|x| is_own && x.kind == T::Ident) {
            if bodies.around(i) == Some(block) {
                written.insert(name.text.to_string());
            }
        }
    }
    let line_end = text[word.start..].find('\n');
    let line_end = line_end.map_or(text.len(), |x| word.start + x + 1);
    let mut items = Vec::new();
    if end >= line_end {
        let above = &text[from..offsets.line_start(word.start)];
        let close = if closed.is_some() { "" } else { "\nend" };
        let rest = block_of(&format!("{above}{}{close}", &text[line_end..end]));
        items = rest.map_or(Vec::new(), |x| x.items);
    }
    let site = Site {
        header,
        items,
        written,
        after_fn: start != word.start,
    };
    Some((site, Word { start, ..word }))
}

fn block_of(text: &str) -> Option<Box<ImplBlock>> {
    let first = parse_resilient(&lex(text.as_bytes()))
        .nodes
        .into_iter()
        .next();
    match first?.kind {
        NodeKind::ImplBlock(x) => Some(x),
        _ => None,
    }
}

impl<'a> Request<'a> {
    /// The functions that the interface requires, then those with a default
    /// that an impl may replace, and before them one item for all that are
    /// required.
    pub fn stubs(&self, site: &Site) -> Vec<Candidate> {
        let of = site.header.interface.as_deref();
        let Some(of) = of.and_then(|x| self.interface(x)) else {
            return Vec::new();
        };
        let lacks = |x: &&InterfaceMethod| !site.written.contains(&*x.name);
        let methods: Vec<&InterfaceMethod> = of.methods.iter().map(|x| &x.kind).collect();
        let methods = methods.into_iter().filter(lacks);
        let (defaults, required): (Vec<_>, Vec<_>) =
            methods.partition(|x| x.body.is_some() || x.is_extern);
        let mut indent = self.indent().to_string();
        // At the start of a line the item brings its own.
        let mut lead = "";
        if indent.is_empty() {
            indent = STEP.to_string();
            lead = STEP;
        }
        let writer = Writer::new(of, site);
        let is_fn = !self.typed().is_empty() && "fn".starts_with(self.typed());
        let filter = |x: &str| match site.after_fn || is_fn {
            true => format!("fn {x}"),
            false => x.to_string(),
        };
        let mut out = Vec::new();
        if required.len() > 1 {
            let first = writer.holes.len() + 1;
            let all = |snippet: bool| {
                let one = |(i, x): (usize, &&InterfaceMethod)| {
                    let body = match snippet {
                        true => format!("${{{}}}", first + i),
                        false => String::new(),
                    };
                    writer.stub(x, &indent, &body, snippet)
                };
                let all: Vec<String> = required.iter().enumerate().map(one).collect();
                format!("{lead}{}", all.join(&format!("\n\n{indent}")))
            };
            out.push(Candidate {
                detail: format!("{} functions of {}", required.len(), of.name),
                insert: Some(all(false)),
                snippet: Some(all(true)),
                filter: Some(filter(&required[0].name)),
                locality: -1,
                indented: true,
                ..Candidate::new("all missing functions", ItemKind::Snippet)
            });
        }
        let required = required.into_iter().enumerate().map(|x| (x.0, "", x.1));
        let defaults = defaults.into_iter().filter(|x| x.open).enumerate();
        let defaults = defaults.map(|x| (1000 + x.0, "default: ", x.1));
        for (order, note, method) in required.chain(defaults) {
            let stub = |body, snippet| {
                let text = writer.stub(method, &indent, body, snippet);
                Some(format!("{lead}{text}"))
            };
            out.push(Candidate {
                detail: format!("{note}{}", writer.signature(method, false)),
                doc: method.doc.to_string(),
                insert: stub("", false),
                snippet: stub("$0", true),
                filter: Some(filter(&method.name)),
                order,
                locality: 0,
                indented: true,
                ..Candidate::new(&*method.name, ItemKind::Method)
            });
        }
        out
    }

    /// The functions that `block` must have and does not, each by its name and
    /// as a whole declaration. `body` gives the body of one, by its signature.
    pub fn missing_functions(
        &self,
        block: &ImplBlock,
        body: &dyn Fn(&str) -> String,
    ) -> Vec<(String, String)> {
        let of = block.interface.as_deref();
        let Some(of) = of.and_then(|x| self.interface(x)) else {
            return Vec::new();
        };
        let name = |x: &Node| match &x.kind {
            NodeKind::FuncDef(x) => Some(x.name.to_string()),
            NodeKind::ExternFunc(x) => Some(x.name.to_string()),
            _ => None,
        };
        let site = Site {
            header: Box::new(block.clone()),
            items: block.items.clone(),
            written: block.items.iter().filter_map(name).collect(),
            after_fn: false,
        };
        let writer = Writer::new(of, &site);
        let methods = of.methods.iter().map(|x| &x.kind);
        let methods = methods.filter(|x| x.body.is_none() && !x.is_extern);
        let methods = methods.filter(|x| !site.written.contains(&*x.name));
        let written = |x: &InterfaceMethod| {
            let body = body(&writer.signature(x, false));
            (
                x.name.to_string(),
                format!("{STEP}{}", writer.stub(x, STEP, &body, false)),
            )
        };
        methods.map(written).collect()
    }

    /// The declaration of the interface that an `impl` names.
    fn interface(&self, of: &TypeExpr) -> Option<&'a InterfaceDef> {
        let decl = match self.type_means(of)? {
            Means::Decl(decl) => decl,
            _ => return None,
        };
        let path = tree::declaration(self.program, self.sources, decl)?;
        cast(path.last()?.shape)
    }

    fn type_means(&self, of: &TypeExpr) -> Option<Means> {
        match &of.kind {
            TypeKind::SimpleType(x) => self.lookup(&x.name),
            TypeKind::GenericType(x) => self.lookup(&x.name),
            TypeKind::QualifiedType(x) => {
                let Some(Means::Module(file)) = self.lookup(&x.module) else {
                    return None;
                };
                let name = base(&x.member)?;
                let members = self.members(file, |_| true).into_iter();
                members.filter(|x| x.label == name).find_map(|x| x.means)
            }
            _ => None,
        }
    }
}

/// Writes the functions of an interface as one `impl` has them.
struct Writer<'t> {
    receiver: String,
    /// The name for a parameter of the type itself.
    own: String,
    /// What the block gives each parameter of the interface: in its first
    /// line, or in a function that it has.
    given: HashMap<&'t str, String>,
    /// The parameters that nothing gives yet, each with its place in a
    /// snippet.
    holes: HashMap<&'t str, usize>,
}

impl<'t> Writer<'t> {
    fn new(of: &'t InterfaceDef, site: &Site) -> Writer<'t> {
        let receiver = site.header.receiver.as_deref();
        let params: HashSet<&str> = of.type_params.iter().map(|x| &*x.name).collect();
        let mut given = HashMap::new();
        let mut interface = site.header.interface.as_deref();
        if let Some(TypeKind::QualifiedType(x)) = interface.map(|x| &x.kind) {
            interface = Some(&x.member);
        }
        if let Some(TypeKind::GenericType(x)) = interface.map(|x| &x.kind) {
            if x.params.len() == of.type_params.len() {
                let params = of.type_params.iter().map(|x| &*x.name);
                given.extend(params.zip(x.params.iter().map(spelled)));
            }
        }
        for item in &site.items {
            let (name, own, ret) = match &item.kind {
                NodeKind::FuncDef(x) => (&x.name, &x.params, &x.return_type_expr),
                NodeKind::ExternFunc(x) => (&x.name, &x.params, &x.return_type_expr),
                _ => continue,
            };
            for method in of
                .methods
                .iter()
                .map(|x| &x.kind)
                .filter(|x| x.name == *name)
            {
                let local: Vec<&str> = method.type_params.iter().map(|x| &*x.name).collect();
                let is_open = |x: &str| params.contains(x) && !local.contains(&x);
                let ty = |x: &'t Param| x.type_annotation.as_deref();
                for (of, own) in method.params.iter().zip(own) {
                    pin(ty(of), own.type_annotation.as_deref(), &is_open, &mut given);
                }
                pin(
                    method.return_type_expr.as_deref(),
                    ret.as_deref(),
                    &is_open,
                    &mut given,
                );
            }
        }
        let left = of.type_params.iter().map(|x: &TypeParam| &*x.name);
        let left = left.filter(|x| !given.contains_key(x));
        Writer {
            receiver: receiver.map_or(String::new(), spelled),
            own: snake_case(receiver.and_then(base).unwrap_or_default()),
            holes: left.enumerate().map(|x| (x.1, x.0 + 1)).collect(),
            given,
        }
    }

    /// The whole declaration, with `body` on a line of its own.
    fn stub(&self, of: &InterfaceMethod, indent: &str, body: &str, snippet: bool) -> String {
        let signature = self.signature(of, snippet);
        match body {
            "" => format!("{signature} end"),
            _ => format!("{signature}\n{indent}{STEP}{body}\n{indent}end"),
        }
    }

    /// The signature with the receiver for `self` and the types that the block
    /// gives. The names stay, since an impl must have the interface's, but for
    /// the one parameter of the type itself.
    fn signature(&self, of: &InterfaceMethod, snippet: bool) -> String {
        let plain = |x: &str| match snippet {
            true => escaped(x),
            false => x.to_string(),
        };
        let local: Vec<&str> = of.type_params.iter().map(|x| &*x.name).collect();
        let ty = |x: &TypeExpr| self.ty(x, &local, snippet);
        let is_own = |x: &Param| x.type_annotation.as_deref().is_some_and(is_self);
        let is_one = of.params.iter().filter(|x| is_own(x)).count() == 1;
        let mut others = of.params.iter().filter(|x| !is_own(x));
        let names_own = is_one && is_name(&self.own) && others.all(|x| *x.name != *self.own);
        let param = |x: &Param| {
            if x.type_only {
                return x.type_annotation.as_deref().map_or(String::new(), ty);
            }
            let mut out = match names_own && x.destructure.is_none() && is_own(x) {
                true => self.own.clone(),
                false => plain(&param_name(x)),
            };
            if let Some(of) = &x.type_annotation {
                out += &format!(": {}", ty(of));
            }
            if let Some(default) = &x.default {
                out += &format!(" = {}", plain(&render_node(default)));
            }
            out
        };
        let mut out = format!("fn {}", plain(&of.name));
        if !local.is_empty() {
            out += &format!("<{}>", local.join(", "));
        }
        let params: Vec<String> = of.params.iter().map(param).collect();
        out += &format!("({})", params.join(", "));
        if let Some(ret) = &of.return_type_expr {
            out += &format!(" -> {}", ty(ret));
        }
        out
    }

    fn ty(&self, of: &TypeExpr, local: &[&str], snippet: bool) -> String {
        let plain = |x: &str| match snippet {
            true => escaped(x),
            false => x.to_string(),
        };
        let all = |x: &[TypeExpr]| {
            let all: Vec<String> = x.iter().map(|x| self.ty(x, local, snippet)).collect();
            all.join(", ")
        };
        match &of.kind {
            _ if is_self(of) => plain(&self.receiver),
            TypeKind::SimpleType(x) => {
                let name = &*x.name;
                let is_open = !local.contains(&name);
                match (self.given.get(name), self.holes.get(name)) {
                    (Some(given), _) if is_open => plain(given),
                    (_, Some(at)) if is_open && snippet => format!("${{{at}:{}}}", escaped(name)),
                    _ => plain(name),
                }
            }
            TypeKind::QualifiedType(x) => {
                let member = self.ty(&x.member, local, snippet);
                format!("{}.{member}", plain(&x.module))
            }
            TypeKind::GenericType(x) => format!("{}<{}>", plain(&x.name), all(&x.params)),
            TypeKind::FuncType(x) => {
                let ret = x.ret.as_ref().map(|x| self.ty(x, local, snippet));
                let ret = ret.map_or(String::new(), |x| format!(" -> {x}"));
                format!("({}){ret}", all(&x.params))
            }
            TypeKind::AnonStructType(x) => {
                let fields = x.fields.iter().map(|x| {
                    let ty = x.kind.type_annotation.as_ref();
                    let ty = ty.map_or(String::new(), |x| self.ty(x, local, snippet));
                    format!("{}: {ty}", plain(&x.kind.name))
                });
                format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
            }
            _ => plain(&spelled(of)),
        }
    }
}

/// Finds what `own`, a type that an impl writes where the interface has `of`,
/// gives the parameters that `is_open` answers for.
fn pin<'t>(
    of: Option<&'t TypeExpr>,
    own: Option<&TypeExpr>,
    is_open: &impl Fn(&str) -> bool,
    given: &mut HashMap<&'t str, String>,
) {
    let (Some(of), Some(own)) = (of, own) else {
        return;
    };
    match (&of.kind, &own.kind) {
        (TypeKind::SimpleType(x), _) if is_open(&x.name) => {
            given.entry(&x.name).or_insert_with(|| spelled(own));
        }
        (TypeKind::GenericType(x), TypeKind::GenericType(y))
            if x.name == y.name && x.params.len() == y.params.len() =>
        {
            for (x, y) in x.params.iter().zip(&y.params) {
                pin(Some(x), Some(y), is_open, given);
            }
        }
        (TypeKind::FuncType(x), TypeKind::FuncType(y)) if x.params.len() == y.params.len() => {
            for (x, y) in x.params.iter().zip(&y.params) {
                pin(Some(x), Some(y), is_open, given);
            }
            pin(x.ret.as_deref(), y.ret.as_deref(), is_open, given);
        }
        (TypeKind::QualifiedType(x), TypeKind::QualifiedType(y)) if x.module == y.module => {
            pin(Some(&x.member), Some(&y.member), is_open, given);
        }
        _ => {}
    }
}

/// The name of a type without its module and its arguments.
pub(crate) fn base(of: &TypeExpr) -> Option<&str> {
    match &of.kind {
        TypeKind::SimpleType(x) => Some(&x.name),
        TypeKind::GenericType(x) => Some(&x.name),
        TypeKind::QualifiedType(x) => base(&x.member),
        _ => None,
    }
}

/// Whether `text` is a name, and no keyword.
fn is_name(text: &str) -> bool {
    let tokens = lex(text.as_bytes());
    let first = tokens.first();
    first.is_some_and(|x| x.kind == T::Ident && x.text == *text)
}
