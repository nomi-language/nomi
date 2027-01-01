//! A place in a program with the nodes around it, and what the checker says
//! of them.

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::elaborate::{Call as Called, Fill, Place, Within};
use nomi_check::known::Item;
use nomi_check::program::{DeclKind, Meaning, Means};
use nomi_check::types::TypeKind;
use nomi_query::{self as query, Around, Named};
use nomi_syntax::ast::{Binary, Call, Lambda, Node, NodeId, NodeKind, Param, Syntax, TestDecl};
use nomi_syntax::shape::{cast, Shape};
use nomi_syntax::token::Pos;

use crate::names;
use crate::signature;
use crate::tree::{bound_lambda, declaration, Function};
use crate::types::Values;
use crate::At;

/// A place, and the nodes that hold it, from the declaration to the innermost.
pub(crate) struct Site<'a> {
    pub at: At<'a>,
    pub path: Vec<Around<'a>>,
}

impl<'a> Site<'a> {
    pub fn new(at: At<'a>) -> Site<'a> {
        let mut path = query::nodes_at(&at.sources[at.file], at.pos);
        // The word of `x |> case f()` is before `f()`, which is a stage above.
        let word = path.iter().enumerate().find_map(|(i, x)| {
            let stage = &cast::<Binary>(x.shape)?.right;
            let is_word = matches!(stage.kind, NodeKind::Case(_) | NodeKind::If(_));
            (is_word && stage.head.pos == at.pos).then_some((i, stage))
        });
        if let Some((i, stage)) = word {
            path.truncate(i + 1);
            path.push(Around {
                head: &stage.head,
                shape: stage.kind.inner(),
            });
        }
        Site { at, path }
    }

    /// The same program at another place of the file.
    pub fn moved(&self, pos: Pos) -> At<'a> {
        At { pos, ..self.at }
    }

    /// The type of an expression.
    pub fn value(&self, of: NodeId) -> Option<TypeId> {
        self.at.program.values.get(&(self.at.file, of)).copied()
    }

    /// What the place of an expression asks for.
    pub fn asked(&self, of: NodeId) -> Option<&'a Place> {
        let program = self.at.program;
        program.elaboration.places.get(&(self.at.file, of))
    }

    pub fn call(&self, of: NodeId) -> Option<&'a Called> {
        let program = self.at.program;
        program.elaboration.calls.get(&(self.at.file, of))
    }

    /// The type of the value that a pattern is matched with.
    pub fn matched(&self, of: NodeId) -> Option<TypeId> {
        let patterns = &self.at.program.elaboration.patterns;
        patterns.get(&(self.at.file, of)).map(|x| x.ty)
    }

    /// A type, with `_` where nothing says it.
    pub fn text(&self, ty: TypeId) -> String {
        Values::new(self.at.program).text(ty)
    }

    /// A type that is known whole, with the type parameters of the body by
    /// their names.
    pub fn known(&self, ty: Option<TypeId>) -> Option<String> {
        let types = &self.at.program.types;
        let ty = ty?;
        let mut is_open = types.has_vars(ty);
        types.walk(ty, &mut |x| is_open |= matches!(x, TypeKind::Unknown));
        match (is_open, types.has_params(ty)) {
            (true, _) => None,
            (false, true) => Some(self.at.program.display(ty)),
            (false, false) => Some(self.text(ty)),
        }
    }

    /// Whether `ty` is a type of std, with its arguments.
    pub fn args(&self, ty: TypeId, item: Item) -> Option<&'a [TypeId]> {
        let program = self.at.program;
        let (decl, args) = program.types.as_named(ty)?;
        program.known.is(decl, item).then_some(args)
    }

    /// What the name at `pos` stands for.
    pub fn named(&self, pos: Pos) -> Option<Named> {
        query::meaning_at(self.at.program, self.at.sources, self.at.file, pos)
    }

    /// Whether the name `name` at `pos` is a `todo` with no reason, which is a
    /// name that nothing defines.
    pub fn is_bare_todo(&self, name: &str, pos: Pos) -> bool {
        name == "todo" && self.named(pos).is_none()
    }

    /// What a call calls, by the name written for it.
    pub fn callee(&self, of: &Node) -> Option<Named> {
        self.named(match &of.kind {
            NodeKind::Ident(_) | NodeKind::TypeIdent(_) => of.head.pos,
            NodeKind::FieldAccess(x) => x.field.head.pos,
            NodeKind::DotVariant(_) => of.head.pos.right(1),
            _ => return None,
        })
    }

    /// The syntax of the function `decl`.
    pub fn declared(&self, decl: DeclId) -> Option<Function<'a>> {
        let path = declaration(self.at.program, self.at.sources, decl)?;
        Function::of(path.last()?.shape)
    }

    /// The parameter that the argument `of` of a call around the place fills,
    /// with the call.
    pub fn filled(&self, i: usize) -> Option<Filled<'a>> {
        let own = self.path[i].head.id;
        let (mut above, mut argument) = (i.checked_sub(1)?, own);
        if self.path[above].shape.name() == "NamedArg" {
            argument = self.path[above].head.id;
            above = above.checked_sub(1)?;
        }
        let call = cast::<Call>(self.path[above].shape)?;
        let index = call.args.iter().position(|x| x.head.id == argument)?;
        let slots = &self.call(self.path[above].head.id)?.slots;
        let slot = slots.iter().position(|x| *x == Fill::Argument(index))?;
        let means = self.callee(&call.func)?.means;
        // `Key.Pos(1, 2)` writes the parts of the one tuple that it takes.
        let of = match means {
            Means::Decl(decl) => Some(decl),
            _ => None,
        };
        let parts = call.args.len() > 1 && of.is_some_and(|x| self.takes_one(x));
        let is_type = |x: &DeclId| self.at.program.decls[*x].kind == DeclKind::Distinct;
        let makes = of.filter(is_type).map(|x| (self.path[above].head.id, x));
        if parts && makes.is_some() {
            return None;
        }
        let params = match means {
            Means::Decl(decl) => self.declared(decl).map(|x| x.params),
            Means::Local(id) => {
                let of = &self.at.program.locals[id];
                bound_lambda(&self.at.sources[of.file], of.pos).map(|x| &x.params[..])
            }
            _ => None,
        };
        Some(Filled {
            callee: callee_text(&call.func)?,
            slot,
            param: params.and_then(|x| x.get(slot)),
            is_local: matches!(means, Means::Local(_)),
            is_made: of.is_some_and(|x| names::is_option_from(self.at.program, x)),
            makes,
            ty: match parts {
                true => self.value(own).map(|x| self.text(x)),
                false => self.takes(&call.func, self.path[above].head.id, slot),
            },
        })
    }

    /// Whether `decl` makes a value from one other: a `type`, or a variant
    /// with one payload.
    fn takes_one(&self, decl: DeclId) -> bool {
        let program = self.at.program;
        match program.meaning(decl) {
            Meaning::Variant(x) => {
                let of = program.types.as_func(x.ty);
                of.is_some_and(|x| x.params.len() == 1)
            }
            _ => program.decls[decl].kind == DeclKind::Distinct,
        }
    }

    /// What a parameter of what `of` names takes, in the call `id`. A type
    /// parameter has the type that an earlier argument or the piped value
    /// gives it, and is `_` where this argument is the first to say it.
    fn takes(&self, of: &Node, id: NodeId, slot: usize) -> Option<String> {
        let Means::Decl(decl) = self.callee(of)?.means else {
            return None;
        };
        let program = self.at.program;
        let params = match program.meaning(decl) {
            Meaning::Function(x) => &program.types.as_func(x.ty)?.params[..],
            Meaning::Variant(x) => &program.types.as_func(x.ty)?.params[..],
            Meaning::Member(x) => &x.params[..],
            _ => return None,
        };
        let call = self.call(id)?;
        let mut said = Vec::new();
        for (i, ty) in params.iter().enumerate() {
            if i < slot || call.slots.get(i) == Some(&Fill::Piped) && i != slot {
                program.types.walk(*ty, &mut |x| {
                    if let TypeKind::Param(x) = x {
                        said.push(*x);
                    }
                });
            }
        }
        let mut given = names::instance(program, call);
        given.retain(|x| said.contains(&x.0));
        let values = Values {
            given: &given,
            ..Values::new(program)
        };
        params.get(slot).map(|x| values.text(*x))
    }

    /// What a function takes for the value that a pipe passes it, when the node
    /// `i` is that value.
    pub fn piped(&self, i: usize) -> Option<String> {
        let pipe = cast::<Binary>(self.path[i.checked_sub(1)?].shape)?;
        let is_passed = pipe.op.0 == "|>" && pipe.left.head.id == self.path[i].head.id;
        let NodeKind::Call(call) = &pipe.right.kind else {
            return None;
        };
        let slots = &self.call(pipe.right.head.id).filter(|_| is_passed)?.slots;
        let slot = slots.iter().position(|x| *x == Fill::Piped)?;
        self.takes(&call.func, pipe.right.head.id, slot)
    }

    /// The body that a `try` or an assertion leaves, as a hover names it.
    pub fn within(&self, of: Within) -> Option<String> {
        let program = self.at.program;
        let name = |decl: DeclId| program.text(program.decls[decl].name);
        let group = |id: NodeId| {
            let of = self.path.iter().find(|x| x.head.id == id)?;
            Some(cast::<TestDecl>(of.shape)?.name.to_string())
        };
        Some(match of {
            Within::Function(decl) => format!("fn {}", name(decl)),
            Within::Lambda => "lambda".to_string(),
            Within::Test(id) => format!("test {:?}", group(id)?),
            Within::Setup(id) => format!("setup of group {:?}", group(id)?),
            Within::Attached(id) => {
                let of = self.path.iter().find(|x| x.head.id == id)?;
                format!("attached test for {}", name_of(of.shape))
            }
            Within::Row => "subtests row".to_string(),
        })
    }
}

/// What a declaration is called.
fn name_of(shape: &dyn Shape) -> String {
    let mut name = String::new();
    shape.fields(&mut |field, view| {
        if let ("name", nomi_syntax::shape::View::Text(text)) = (field, view) {
            name = text.to_string();
        }
    });
    name
}

/// The parameter that an argument fills.
pub(crate) struct Filled<'a> {
    /// What is called, as it is written.
    pub callee: String,
    pub slot: usize,
    /// None for a value that is called, and is no lambda with a name.
    pub param: Option<&'a Param>,
    /// Whether a local is called.
    pub is_local: bool,
    /// Whether an `option_from` is called that a rule gives a type.
    pub is_made: bool,
    /// The call and the type it calls, when that is a `type` or a `subtype`.
    pub makes: Option<(NodeId, DeclId)>,
    /// What it takes: see [`Site::takes`].
    pub ty: Option<String>,
}

impl Filled<'_> {
    /// `size: Int`, or None for a value that is called.
    pub fn text(&self) -> Option<String> {
        if self.is_made {
            return Some(format!("value: {}", self.ty.as_ref()?));
        }
        let of = self.param.filter(|_| !self.is_local)?;
        let ty = of.type_annotation.as_ref();
        let ty = ty.map(|x| nomi_check::print::spelled(x));
        Some(signature::parameter(of, ty.as_deref()))
    }
}

/// What a call calls, as it is written: a name, or a path of names.
pub(crate) fn callee_text(of: &Node) -> Option<String> {
    Some(match &of.kind {
        NodeKind::Ident(x) => x.name.to_string(),
        NodeKind::TypeIdent(x) => x.name.to_string(),
        NodeKind::DotVariant(x) => format!(".{}", x.name),
        NodeKind::FieldAccess(x) => {
            format!("{}.{}", callee_text(&x.object)?, x.field.kind.name)
        }
        NodeKind::FilePath(_) => nomi_format::render_node(of),
        _ => return None,
    })
}

/// The node whose value a block has: its last statement.
pub(crate) fn result(of: &[Node]) -> Option<&Node> {
    let last = of.last()?;
    Some(match &last.kind {
        NodeKind::ExprStmt(x) => &x.expr,
        _ => last,
    })
}

/// The names of a lambda's parameters.
pub(crate) fn lambda_params(of: &Syntax<Lambda>) -> String {
    let names = of.kind.params.iter().map(|x| signature::parameter(x, None));
    names.collect::<Vec<_>>().join(", ")
}

/// A type as code with its article: "a `List<Int>`", "an `Int`".
pub(crate) fn a_type(ty: &str) -> String {
    // The letters of an initialism are read one by one: an `Html`, a `Url`.
    let is_any = |of: &[&str]| of.iter().any(|x| ty.starts_with(x));
    let is_vowel = !is_any(&["Url", "Uuid", "Utf"]) && ty.starts_with(['A', 'E', 'I', 'O', 'U']);
    match is_any(&["Html", "Http"]) || is_vowel {
        true => format!("an `{ty}`"),
        false => format!("a `{ty}`"),
    }
}
