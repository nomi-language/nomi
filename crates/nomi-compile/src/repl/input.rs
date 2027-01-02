//! One input, taken apart: what it declares, what it binds and the names that
//! it says.

use std::collections::BTreeSet;

use nomi_check::print::spelled;
use nomi_syntax::ast::{Node, NodeKind, TypeExpr};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::token::{Pos, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A function or a `once`. One of the same name is another.
    Function,
    Type,
    Impl,
    /// Each later file has it again.
    Import,
    /// A `phrase`, a `noun` or an `embed`.
    Value,
    /// A test, which nothing names.
    Other,
}

/// A declaration of an input.
#[derive(Clone, Debug)]
pub(super) struct Decl {
    pub kind: Kind,
    /// What it declares. Two of one key are not both in force.
    pub key: String,
    pub text: String,
    /// The text with its spaces as one, by which a type is the one in force.
    pub flat: String,
    pub name: String,
    /// The type that an impl is for, when it is a name alone, and the file that
    /// declares the version of it that is meant.
    pub receiver: Option<String>,
    pub of_file: Option<u32>,
    /// The impl is the type's own functions.
    pub is_inherent: bool,
    /// It is a type that is in force already.
    pub is_held: bool,
    /// Its first line in the input.
    pub first: u32,
    /// Its file, and its first line there, once the input ran.
    pub file: u32,
    pub line: u32,
}

impl Decl {
    /// How the linkage name of a function of the impl starts after its module's.
    pub fn path(&self) -> String {
        match &self.receiver {
            Some(ty) if self.is_inherent => ty.clone(),
            _ => self.key.strip_prefix("impl ").unwrap_or_default().into(),
        }
    }
}

/// A statement, and its first line in the input.
pub(super) struct Statement {
    pub text: String,
    pub first: u32,
}

#[derive(Default)]
pub(super) struct Input {
    pub decls: Vec<Decl>,
    pub statements: Vec<Statement>,
    pub ends_in_a_value: bool,
    /// The names that its statements bind, in order.
    pub bound: Vec<String>,
    /// The functions, `once`s and values that it declares.
    pub functions: BTreeSet<String>,
    /// The names that its text says, and maybe more.
    pub words: BTreeSet<String>,
}

impl Input {
    pub fn read(text: &str) -> Result<Input, String> {
        let tokens = lex(text.as_bytes());
        let nodes = parse_file(&tokens).map_err(|why| why.at(Pos::default()).to_string())?;
        let mut out = Input::default();
        for t in &tokens {
            match t.kind {
                TokenKind::Ident | TokenKind::TypeIdent => {
                    out.words.insert(t.text.to_string());
                }
                // What a string of another language names is in its text.
                _ => out
                    .words
                    .extend(t.dollars().iter().flat_map(|_| words(&t.text))),
            }
        }
        let lines: Vec<&str> = text.split('\n').collect();
        let starts: Vec<usize> = nodes
            .nodes
            .iter()
            .map(|x| x.head.pos.line as usize)
            .collect();
        for (i, node) in nodes.nodes.iter().enumerate() {
            let first = if i == 0 { 1 } else { starts[i] };
            let end = starts.get(i + 1).copied().unwrap_or(lines.len() + 1);
            let Some(own) = lines.get(first.wrapping_sub(1)..end.saturating_sub(1)) else {
                return Err(format!("repl: cannot place input line {first}"));
            };
            let own = own.join("\n");
            match declared(node, &own) {
                Some(decl) => {
                    if matches!(decl.kind, Kind::Function | Kind::Value) {
                        out.functions.insert(decl.name.clone());
                    }
                    out.decls.push(Decl {
                        first: first as u32,
                        ..decl
                    });
                }
                None => {
                    out.ends_in_a_value = matches!(node.kind, NodeKind::ExprStmt(_));
                    out.statements.push(Statement {
                        text: own,
                        first: first as u32,
                    });
                    out.bind(node);
                }
            }
        }
        Ok(out)
    }

    fn bind(&mut self, node: &Node) {
        let mut names = Vec::new();
        match &node.kind {
            NodeKind::Binding(x) => names.push(x.name.to_string()),
            NodeKind::PatternDestructure(x) => pattern(&x.pattern, &mut names),
            NodeKind::PatternBinding(x) => pattern(&x.pattern, &mut names),
            _ => {}
        }
        for name in names {
            if !name.is_empty() && name != "_" && !self.bound.contains(&name) {
                self.bound.push(name);
            }
        }
    }
}

/// The names in `text`.
fn words(text: &str) -> Vec<String> {
    let is_part = |c: char| c == '_' || c.is_ascii_alphanumeric();
    let all = text.split(|c| !is_part(c)).filter(|x| !x.is_empty());
    all.map(str::to_string).collect()
}

/// `node` as a declaration, whose text is `text`.
fn declared(node: &Node, text: &str) -> Option<Decl> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let of = |kind, before: &str, name: &str| Decl {
        kind,
        key: format!("{before} {name}"),
        text: text.into(),
        flat: flat.clone(),
        name: name.into(),
        receiver: None,
        of_file: None,
        is_inherent: false,
        is_held: false,
        first: 0,
        file: 0,
        line: 0,
    };
    let simple = |ty: &TypeExpr| Some(spelled(ty)).filter(|x| words(x) == [x.as_str()]);
    let of_interface = |interface: &TypeExpr, receiver: &TypeExpr| Decl {
        key: format!("impl impl {} for {}", spelled(interface), spelled(receiver)),
        receiver: simple(receiver),
        ..of(Kind::Impl, "", "")
    };
    Some(match &node.kind {
        NodeKind::FuncDef(x) => of(Kind::Function, "fn", &x.name),
        NodeKind::ExternFunc(x) => of(Kind::Function, "fn", &x.name),
        NodeKind::OnceBinding(x) => of(Kind::Function, "fn", &x.name),
        NodeKind::StructDef(x) => of(Kind::Type, "type", &x.name),
        NodeKind::EnumDef(x) => of(Kind::Type, "type", &x.name),
        NodeKind::TypeDef(x) => of(Kind::Type, "type", &x.name),
        NodeKind::TypeAlias(x) => of(Kind::Type, "type", &x.name),
        NodeKind::InterfaceDef(x) => of(Kind::Type, "type", &x.name),
        NodeKind::ExternType(x) => of(Kind::Type, "type", &x.name),
        NodeKind::ImplBlock(x) => match (x.interface.as_deref(), x.receiver.as_deref()) {
            (Some(interface), Some(receiver)) => of_interface(interface, receiver),
            (_, receiver) => {
                let head = text.lines().next().unwrap_or_default();
                let head = head.split_whitespace().collect::<Vec<_>>().join(" ");
                let head = head.strip_suffix(" end").unwrap_or(&head).trim();
                Decl {
                    receiver: receiver.and_then(simple),
                    is_inherent: true,
                    ..of(Kind::Impl, "impl", head)
                }
            }
        },
        NodeKind::ImplConformance(x) => {
            let interface = x.interface.as_deref().or(x.interfaces.first());
            match (interface, x.receiver.as_deref()) {
                (Some(interface), Some(receiver)) => of_interface(interface, receiver),
                _ => of(Kind::Impl, "impl", &flat),
            }
        }
        NodeKind::ImportStmt(_) | NodeKind::ImportBlock(_) => of(Kind::Import, "import", &flat),
        NodeKind::TestDecl(_) => of(Kind::Other, "text", &flat),
        NodeKind::EmbedDecl(x) => of(Kind::Value, "value", &x.name),
        NodeKind::KeywordDecl(x) => of(Kind::Value, "value", &x.name),
        _ => return None,
    })
}

/// Adds the names that a pattern binds.
fn pattern(node: &Node, out: &mut Vec<String>) {
    match &node.kind {
        NodeKind::IdentPattern(x) => out.push(x.name.to_string()),
        NodeKind::AsPattern(x) => {
            pattern(&x.pattern, out);
            out.push(x.name.to_string());
        }
        // Every alternative binds the same names.
        NodeKind::OrPattern(x) => x.alternatives.iter().take(1).for_each(|x| pattern(x, out)),
        NodeKind::EnumPattern(x) => {
            out.push(x.binding.to_string());
            x.payload.iter().for_each(|x| pattern(x, out));
        }
        NodeKind::StructPattern(x) => {
            for field in &x.fields {
                match &field.pattern {
                    Some(x) => pattern(x, out),
                    None => out.push(field.binding.to_string()),
                }
            }
        }
        NodeKind::TuplePattern(x) => x.patterns.iter().for_each(|x| pattern(x, out)),
        NodeKind::ListPattern(x) => {
            x.heads.iter().for_each(|x| pattern(x, out));
            x.tail_spread.iter().for_each(|x| pattern(x, out));
            x.tails.iter().for_each(|x| pattern(x, out));
        }
        NodeKind::MapPattern(x) => x.entries.iter().for_each(|x| pattern(&x.pattern, out)),
        _ => {}
    }
}
