//! What an editor writes between the code: the type that a name takes from its
//! value, the parameter that an argument fills, the impl that a `try` converts
//! an error with, and the type after each stage of a pipe.

use std::collections::{BTreeMap, HashMap};

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::elaborate::{Call as Runs, Fill};
use nomi_check::program::{DeclKind, Meaning, Means, Program, Shape as Declared};
use nomi_hover::signature;
use nomi_hover::types::Values;
use nomi_query::call::runs_for;
use nomi_syntax::ast::{
    AttachedTest, Binary, Binding, Call, FuncDef, Head, Lambda, NamedArg, Node, NodeId, NodeKind,
    OnceBinding, Param, StructField, TryOp,
};
use nomi_syntax::shape::{cast, walk, Field, Shape, View};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::pipes::{flat, Pipes};
use crate::position::Lines;
use crate::reading::At;
use crate::settings::Hints;

/// The kinds of the protocol.
const TYPE: u8 = 1;
const PARAMETER: u8 = 2;

/// One hint.
pub struct Hint {
    pub pos: Pos,
    pub label: String,
    /// `TYPE` or `PARAMETER`
    kind: u8,
    pub tooltip: Option<String>,
    /// Whether there is a space before it.
    is_apart: bool,
}

impl Hint {
    /// A type written after the code before it, with a space between.
    pub fn after(pos: Pos, label: String, tooltip: Option<String>) -> Hint {
        Hint {
            pos,
            label,
            kind: TYPE,
            tooltip,
            is_apart: true,
        }
    }

    /// The type of the name that ends at `pos`.
    fn typed(pos: Pos, ty: &str) -> Hint {
        Hint {
            is_apart: false,
            ..Hint::after(pos, format!(": {ty}"), None)
        }
    }

    fn named(pos: Pos, name: &str) -> Hint {
        Hint {
            pos,
            label: format!("{name}:"),
            kind: PARAMETER,
            tooltip: None,
            is_apart: false,
        }
    }

    fn json(&self, lines: &Lines) -> Value {
        let at = lines.position(self.pos);
        let mut out = json!({
            "position": {"line": at.line, "character": at.character},
            "label": self.label,
            "kind": self.kind,
        });
        if let Some(tooltip) = &self.tooltip {
            out["tooltip"] = json!(tooltip);
        }
        if self.is_apart {
            out["paddingLeft"] = json!(true);
        }
        if self.kind == PARAMETER {
            out["paddingRight"] = json!(true);
        }
        out
    }
}

/// The answer to `textDocument/inlayHint`: the hints that the user wants on the
/// lines of `range`, in the order of the text.
pub fn inlay_hints(at: &At, wanted: Hints, range: &Value) -> Value {
    let text = at.view.text(at.file);
    let lines = Lines::new(text);
    let line = |x: &Value| x["line"].as_u64().map(|x| x as u32 + 1);
    let asked = (
        line(&range["start"]).unwrap_or(1),
        line(&range["end"]).unwrap_or(u32::MAX),
    );
    let mut found = Found {
        at,
        wanted,
        types: types(at),
        decls: declared(at),
        params: HashMap::new(),
        pipes: Pipes::new(text, asked),
        out: Vec::new(),
    };
    for node in &at.view.sources[at.file].tree {
        found.below(node.view());
    }
    let mut out = found.out;
    out.retain(|x| (asked.0..=asked.1).contains(&x.pos.line));
    out.sort_by_key(|x| x.pos);
    out.iter().map(|x| x.json(&lines)).collect()
}

/// The type of each name that the file defines, by where it is.
fn types(at: &At) -> BTreeMap<Pos, TypeId> {
    let program = &at.view.program;
    let locals = program.locals.iter().filter(|x| x.1.file == at.file);
    let mut out: BTreeMap<Pos, TypeId> = locals.filter_map(|(_, x)| Some((x.pos, x.ty?))).collect();
    for (id, _) in program.decls.iter().filter(|x| x.1.file == at.file) {
        let fields = match program.meaning(id) {
            Meaning::Type(x) => match &x.shape {
                Declared::Struct { fields, .. } => &fields[..],
                _ => &[],
            },
            Meaning::Variant(x) => &x.fields[..],
            _ => &[],
        };
        out.extend(fields.iter().map(|x| (x.pos, x.ty)));
    }
    out
}

fn declared(at: &At) -> HashMap<NodeId, DeclId> {
    let decls = at.view.program.decls.iter();
    let own = decls.filter(|x| x.1.file == at.file);
    own.filter_map(|(id, x)| Some((x.node?, id))).collect()
}

struct Found<'a> {
    at: &'a At,
    wanted: Hints,
    /// The first and the last line that are asked for.
    types: BTreeMap<Pos, TypeId>,
    /// What the file declares, by its syntax.
    decls: HashMap<NodeId, DeclId>,
    /// The names of the parameters of each function that is called.
    params: HashMap<DeclId, Vec<&'a str>>,
    pipes: Pipes<'a>,
    out: Vec<Hint>,
}

impl<'a> Found<'a> {
    fn program(&self) -> &'a Program {
        &self.at.view.program
    }

    fn below(&mut self, view: View<'a>) {
        walk(view, &mut |head, shape| match head {
            Some(head) => self.node(head, shape),
            None => {
                if let Some(x) = cast::<Param>(shape) {
                    self.param(x);
                }
                true
            }
        });
    }

    /// Adds the hints of one node. Answers whether to go on to what it holds.
    fn node(&mut self, head: &'a Head, shape: &'a dyn Shape) -> bool {
        if cast::<AttachedTest>(shape).is_some() {
            return false;
        }
        if let Some(x) = cast::<Binding>(shape) {
            if x.type_annotation.is_none() {
                self.typed(head.pos, &x.name);
            }
            self.show(x, head);
        } else if let Some(x) = cast::<StructField>(shape) {
            if x.type_annotation.is_none() {
                self.typed(head.pos, &x.name);
            }
        } else if let Some(x) = cast::<FuncDef>(shape) {
            self.answers(x, head);
        } else if let Some(x) = cast::<OnceBinding>(shape) {
            let own = self.decls.get(&head.id);
            let meaning = own.map(|&x| self.program().meaning(x));
            if let (Some(_), Some(&Meaning::Once(ty))) = (&x.type_annotation, meaning) {
                self.pipes.shown.insert(x.value.head.id, ty);
            }
        } else if let Some(x) = cast::<Call>(shape) {
            self.call(x, head);
        } else if let Some(x) = cast::<TryOp>(shape) {
            if let Some(tried) = &x.expr {
                self.conversion(head, &tried.head);
            }
        } else if let Some(x) = cast::<Binary>(shape).filter(|x| x.op.0 == "|>") {
            return self.pipe(x, head);
        } else if let Some(x) = cast::<Lambda>(shape) {
            // The `it` of a lambda that names no parameter is at its start.
            let written = x.params.iter().filter(|x| x.pos != head.pos);
            for param in written {
                self.param(param);
            }
            self.below(View::Node(&x.body.head, &x.body.kind));
            return false;
        }
        true
    }

    fn text(&self, ty: TypeId) -> String {
        Values::new(self.program()).text_inside(ty)
    }

    /// The type of a name that is written without one.
    fn typed(&mut self, pos: Pos, name: &str) {
        let Some(&ty) = self.types.get(&pos).filter(|_| self.wanted.binding_types) else {
            return;
        };
        let text = self.text(ty);
        self.out.push(Hint::typed(pos.right(name.len()), &text));
    }

    fn param(&mut self, param: &Param) {
        if param.type_annotation.is_none() && param.destructure.is_none() && !param.type_only {
            self.typed(param.pos, &param.name);
        }
    }

    /// The parameter of each argument that names none.
    fn call(&mut self, call: &Call, head: &Head) {
        if !self.wanted.parameter_names {
            return;
        }
        let program = self.program();
        let found = program.elaboration.calls.get(&(self.at.file, head.id));
        let Some((found, decl)) = found.and_then(|x| Some((x, self.named(call, x)?))) else {
            return;
        };
        let sources = &self.at.view.sources;
        let names = self.params.entry(decl);
        let names = names.or_insert_with(|| signature::names(program, sources, decl));
        for (name, fill) in names.iter().zip(&found.slots) {
            let Fill::Argument(i) = *fill else { continue };
            let Some(arg) = call.args.get(i) else {
                continue;
            };
            let is_named = matches!(arg.kind, NodeKind::NamedArg(NamedArg { .. }));
            if let Some(start) = starts(arg).filter(|_| !is_named && !name.is_empty()) {
                self.out.push(Hint::named(start, name));
            }
        }
    }

    /// The function whose parameters the arguments of `call` fill. A call
    /// through the name of an interface has none: each impl has names of its
    /// own.
    fn named(&self, call: &Call, found: &Runs) -> Option<DeclId> {
        let program = self.program();
        let decl = found.decl?;
        let runs = match program.decls[decl].kind {
            DeclKind::Function | DeclKind::HostFunction => decl,
            DeclKind::Member => {
                let NodeKind::FieldAccess(callee) = &call.func.kind else {
                    return None;
                };
                let owner = program.uses.get(&(self.at.file, callee.object.head.pos))?;
                let is_interface = match owner.means {
                    Means::Decl(x) => program.decls[x].kind == DeclKind::Interface,
                    _ => true,
                };
                if is_interface {
                    return None;
                }
                runs_for(program, found).unwrap_or(decl)
            }
            _ => return None,
        };
        // No text writes the function that `derive` or a rule gives.
        Some(program.answered_by(runs).unwrap_or(runs))
    }

    /// The impl of `From` that the `try` at `head` applies to the error that
    /// leaves, after what it is over.
    fn conversion(&mut self, head: &Head, over: &Head) {
        let program = self.program();
        let found = program.elaboration.tries.get(&(self.at.file, head.id));
        let Some(through) = found.and_then(|x| x.converts.as_ref()) else {
            return;
        };
        let end = over.span.end;
        if !self.wanted.binding_types || !end.is_known() {
            return;
        }
        let from: Vec<String> = through.args.iter().map(|&x| self.text(x)).collect();
        let interface = program.text(program.decls[through.interface].name);
        let label = format!("{interface}<{}>", from.join(", "));
        let to = self.text(through.receiver);
        let why = format!("the error converts to {to} through `impl {label} for {to}`");
        self.out.push(Hint::after(end, label, Some(why)));
    }

    /// The type of a value that a text or a hint beside it shows, so that a
    /// pipe that ends in it does not say it again.
    fn show(&mut self, x: &Binding, head: &Head) {
        if x.type_annotation.is_some() || self.wanted.binding_types {
            if let Some(&ty) = self.types.get(&head.pos) {
                self.pipes.shown.insert(x.value.head.id, ty);
            }
        }
    }

    /// The same of what a function answers with.
    fn answers(&mut self, x: &FuncDef, head: &Head) {
        let program = self.program();
        let own = self.decls.get(&head.id);
        let ty = own.and_then(|&x| match program.meaning(x) {
            Meaning::Function(x) => Some(program.types.as_func(x.ty)?.ret),
            _ => None,
        });
        let last = x.body.as_ref().and_then(|x| x.kind.stmts.last());
        let Some((ty, last)) = ty.zip(last).filter(|_| x.return_type_expr.is_some()) else {
            return;
        };
        self.pipes.shown.insert(value_of(last), ty);
    }

    /// The whole of a pipe at once: the ones in it are its stages. Answers
    /// false, since it goes on to what each stage holds.
    fn pipe(&mut self, x: &'a Binary, head: &'a Head) -> bool {
        let (first, stages) = flat(x, head);
        if self.wanted.pipe_types {
            let values = &self.program().values;
            let file = self.at.file;
            let ty = |of: NodeId| values.get(&(file, of)).copied();
            let shown = Values::new(self.program());
            let hints = self
                .pipes
                .hints(first, &stages, &ty, &|x| shown.text_inside(x));
            self.out.extend(hints);
        }
        self.below(first.view());
        let mut before: Option<&Head> = None;
        for stage in stages {
            let right = &*stage.1.right;
            self.below(right.view());
            if let (NodeKind::TryOp(TryOp { expr: None }), Some(before)) = (&right.kind, before) {
                self.conversion(&right.head, before);
            }
            before = Some(&right.head);
        }
        false
    }
}

/// The value that a statement is.
fn value_of(statement: &Node) -> NodeId {
    match &statement.kind {
        NodeKind::ExprStmt(x) => x.expr.head.id,
        _ => statement.head.id,
    }
}

/// Where the name of a parameter goes before an argument. The Go server has
/// none before the kinds that are left out.
fn starts(arg: &Node) -> Option<Pos> {
    match &arg.kind {
        NodeKind::Call(x) => starts(&x.func),
        NodeKind::FieldAccess(x) => starts(&x.object),
        NodeKind::Is(x) => starts(&x.value),
        NodeKind::Ascription(x) => starts(&x.value),
        NodeKind::Binary(x) => starts(&x.left),
        NodeKind::Ident(_)
        | NodeKind::TypeIdent(_)
        | NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_)
        | NodeKind::CodepointLit(_)
        | NodeKind::StringLit(_)
        | NodeKind::StringInterp(_)
        | NodeKind::Lambda(_)
        | NodeKind::ListLit(_)
        | NodeKind::TupleLit(_)
        | NodeKind::MapLit(_)
        | NodeKind::Unary(_)
        | NodeKind::Block(_)
        | NodeKind::If(_)
        | NodeKind::With(_)
        | NodeKind::Case(_)
        | NodeKind::StructLit(_) => Some(arg.head.pos),
        _ => None,
    }
}
