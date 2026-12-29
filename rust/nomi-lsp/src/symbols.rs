//! The declarations of a file: its outline, and what a search of the folder
//! finds.

use nomi_check::print::spelled;
use nomi_syntax::ast::*;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::position::{Lines, Range};

/// What an editor shows a symbol as, with the protocol's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Module = 2,
    Class = 5,
    Method = 6,
    Field = 8,
    Enum = 10,
    Interface = 11,
    Function = 12,
    Constant = 14,
    Object = 19,
    EnumMember = 22,
    Struct = 23,
}

/// A declaration that a name leads to from the whole folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Declared {
    pub name: Text,
    pub kind: Kind,
    pub at: Range,
}

/// The named declarations of a file, in its order.
pub fn declared(nodes: &[Node], lines: &Lines) -> Vec<Declared> {
    let named = nodes.iter().filter_map(|node| {
        let (kind, name, at) = declaration(node)?;
        let at = lines.range(at, at.right(name.len()));
        let name = name.into();
        Some(Declared { name, kind, at })
    });
    named.filter(|x| !x.name.is_empty()).collect()
}

/// A declaration's kind, its name, and where the name is.
fn declaration(node: &Node) -> Option<(Kind, &str, Pos)> {
    let at = node.pos();
    Some(match &node.kind {
        NodeKind::FuncDef(x) => (Kind::Function, &x.name, at),
        NodeKind::ExternFunc(x) => (Kind::Function, &x.name, at),
        NodeKind::StructDef(x) => (Kind::Struct, &x.name, at),
        NodeKind::EnumDef(x) => (Kind::Enum, &x.name, at),
        NodeKind::TypeDef(x) => (Kind::Class, &x.name, at),
        NodeKind::ExternType(x) => (Kind::Class, &x.name, at),
        NodeKind::TypeAlias(x) => (Kind::Class, &x.name, at),
        NodeKind::InterfaceDef(x) => (Kind::Interface, &x.name, at),
        NodeKind::OnceBinding(x) => (Kind::Constant, &x.name, at),
        // A phrase is called and a noun is not.
        NodeKind::KeywordDecl(x) if &*x.keyword == "noun" => (Kind::Constant, &x.name, x.name_pos),
        NodeKind::KeywordDecl(x) => (Kind::Function, &x.name, x.name_pos),
        NodeKind::EmbedDecl(x) => (Kind::Constant, &x.name, x.name_pos),
        _ => return None,
    })
}

/// A part of the outline, its places still in the text's bytes.
#[derive(Clone)]
pub struct Symbol {
    name: String,
    kind: Kind,
    detail: Option<String>,
    /// The whole declaration, which has its name and its parts in it.
    pub whole: Span,
    /// Its name.
    pub at: Span,
    parts: Vec<Symbol>,
}

/// The outline of a file, as `textDocument/documentSymbol` answers it.
pub fn outline(nodes: &[Node], lines: &Lines) -> Value {
    let symbols = nodes.iter().filter_map(symbol);
    symbols.map(|x| x.json(lines)).collect()
}

/// What makes calls in a file: its functions, those of its types and its
/// `impl`s, its phrases, its tests and its `once` values.
pub fn callables(nodes: &[Node]) -> Vec<Symbol> {
    let mut out = Vec::new();
    for node in nodes {
        match &node.kind {
            NodeKind::FuncDef(_) | NodeKind::ExternFunc(_) | NodeKind::OnceBinding(_) => {
                out.extend(symbol(node));
            }
            NodeKind::KeywordDecl(_) => {
                out.extend(symbol(node).filter(|x| x.kind == Kind::Function));
            }
            NodeKind::ImplBlock(x) => out.extend(functions(&x.items)),
            NodeKind::StructDef(x) => out.extend(functions(&x.items)),
            NodeKind::EnumDef(x) => out.extend(functions(&x.items)),
            NodeKind::TypeDef(x) => out.extend(functions(&x.items)),
            NodeKind::ExternType(x) => out.extend(functions(&x.items)),
            NodeKind::TestDecl(x) => tests(test(&node.head, x), &mut out),
            _ => {}
        }
    }
    out
}

/// `of`, or the tests in it when it is a group.
fn tests(mut of: Symbol, out: &mut Vec<Symbol>) {
    if of.kind == Kind::Module {
        of.parts.into_iter().for_each(|x| tests(x, out));
        return;
    }
    of.name = format!("test \"{}\"", of.name);
    out.push(of);
}

impl Symbol {
    /// A function that no outline has, as one in a body. Its name is all
    /// that is said of it.
    pub fn unlisted(name: &str, at: Pos) -> Symbol {
        Symbol::new(Kind::Function, name, at, &Head::default())
    }

    fn new(kind: Kind, name: &str, at: Pos, head: &Head) -> Symbol {
        let at = Span {
            start: at,
            end: at.right(name.len()),
        };
        Symbol {
            name: name.to_string(),
            kind,
            detail: None,
            whole: covering(head.span, at),
            at,
            parts: Vec::new(),
        }
    }

    fn detailed(mut self, detail: String) -> Symbol {
        self.detail = Some(detail);
        self
    }

    fn with(mut self, parts: Vec<Symbol>) -> Symbol {
        for part in &parts {
            self.whole = covering(self.whole, part.whole);
        }
        self.parts = parts;
        self
    }

    pub fn json(&self, lines: &Lines) -> Value {
        let mut out = json!({
            "name": self.name,
            "kind": self.kind as u8,
            "range": lines.span(self.whole).json(),
            "selectionRange": lines.span(self.at).json(),
        });
        if let Some(detail) = &self.detail {
            out["detail"] = json!(detail);
        }
        if !self.parts.is_empty() {
            out["children"] = self.parts.iter().map(|x| x.json(lines)).collect();
        }
        out
    }
}

/// `whole` made to hold `part`. Where a declaration's extent was not recorded,
/// it is its name's: an editor refuses an outline with a name outside its
/// declaration.
fn covering(whole: Span, part: Span) -> Span {
    if !whole.is_known() {
        return part;
    }
    Span {
        start: whole.start.min(part.start),
        end: whole.end.max(part.end),
    }
}

fn symbol(node: &Node) -> Option<Symbol> {
    if let NodeKind::TestDecl(x) = &node.kind {
        return Some(test(&node.head, x));
    }
    if let NodeKind::ImplBlock(x) = &node.kind {
        let of = |ty: &Option<Box<TypeExpr>>| ty.as_deref().map_or(String::new(), spelled);
        let receiver = of(&x.receiver);
        let name = match &x.interface {
            Some(_) => format!("impl {} for {receiver}", of(&x.interface)),
            None => format!("impl {receiver}"),
        };
        let mut out = Symbol::new(Kind::Object, "impl", node.pos(), &node.head);
        out.name = name;
        return Some(out.with(functions(&x.items)));
    }
    let (kind, name, at) = declaration(node)?;
    let out = Symbol::new(kind, name, at, &node.head);
    Some(match &node.kind {
        NodeKind::FuncDef(_) | NodeKind::ExternFunc(_) => out.detailed(signature(node)?),
        NodeKind::KeywordDecl(x) if kind == Kind::Function => {
            // The type as Go's server writes it (`go-defects.md`).
            out.detailed(format!("({}) -> phrase$.Phrase", parameters(&x.params)))
        }
        NodeKind::TypeAlias(x) => {
            let bounds = || x.bounds.iter().map(spelled).collect::<Vec<_>>();
            let target = x.target_type_expr.as_deref().map(spelled);
            out.detailed(target.unwrap_or_else(|| bounds().join(" and ")))
        }
        NodeKind::StructDef(x) => {
            let fields = x.fields.iter().map(|field| {
                let ty = field.kind.type_annotation.as_deref();
                Symbol::new(Kind::Field, &field.kind.name, field.pos(), &field.head)
                    .detailed(ty.map_or(String::new(), spelled))
            });
            out.with(fields.chain(functions(&x.items)).collect())
        }
        NodeKind::EnumDef(x) => {
            let variants = x.variants.iter();
            let variants =
                variants.map(|x| Symbol::new(Kind::EnumMember, &x.kind.name, x.pos(), &x.head));
            out.with(variants.chain(functions(&x.items)).collect())
        }
        NodeKind::TypeDef(x) => out.with(functions(&x.items)),
        NodeKind::ExternType(x) => out.with(functions(&x.items)),
        NodeKind::InterfaceDef(x) => {
            let methods = x.methods.iter();
            let methods =
                methods.map(|x| Symbol::new(Kind::Method, &x.kind.name, x.pos(), &x.head));
            out.with(methods.collect())
        }
        _ => out,
    })
}

/// The functions among the items of a type or an `impl`.
fn functions(items: &[Node]) -> Vec<Symbol> {
    let functions = items.iter().filter_map(|item| {
        let detail = signature(item)?;
        let (_, name, at) = declaration(item)?;
        Some(Symbol::new(Kind::Method, name, at, &item.head).detailed(detail))
    });
    functions.collect()
}

/// A `test`, or a `group` with the tests in it. Its name is the quoted one.
fn test(head: &Head, of: &TestDecl) -> Symbol {
    let kind = match of.group {
        true => Kind::Module,
        false => Kind::Function,
    };
    let mut out = match of.name_pos.is_known() {
        true => Symbol::new(kind, &format!("\"{}\"", of.name), of.name_pos, head),
        false => Symbol::new(kind, "test", head.pos, head),
    };
    out.name = of.name.to_string();
    let inside = of.body.iter().filter(|_| of.group);
    let inside = inside.flat_map(|x| &x.kind.stmts);
    let inside = inside.filter_map(|node| match &node.kind {
        NodeKind::TestDecl(x) => Some(test(&node.head, x)),
        _ => None,
    });
    out.with(inside.collect())
}

/// `(a: Int) -> Int`, with `extern` before a host function's.
fn signature(node: &Node) -> Option<String> {
    let (before, params, ret) = match &node.kind {
        NodeKind::FuncDef(x) => ("", &x.params, &x.return_type_expr),
        NodeKind::ExternFunc(x) => ("extern ", &x.params, &x.return_type_expr),
        _ => return None,
    };
    let ret = ret.as_deref();
    let ret = ret.map_or(String::new(), |x| format!(" -> {}", spelled(x)));
    Some(format!("{before}({}){ret}", parameters(params)))
}

fn parameters(params: &[Param]) -> String {
    let one = |x: &Param| {
        let name = match x.destructure {
            // The name Go's server gives it (`go-defects.md`).
            Some(_) => format!("__destr_{}_{}", x.pos.line, x.pos.col),
            None => x.name.to_string(),
        };
        let ty = x.type_annotation.as_deref();
        ty.map_or(name.clone(), |ty| format!("{name}: {}", spelled(ty)))
    };
    params.iter().map(one).collect::<Vec<_>>().join(", ")
}
