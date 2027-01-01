//! The declaration stage: what each declaration says, without looking into a
//! body.
//!
//! A type may name any other, so every type's parameters are made first, then
//! their defaults and bounds, then what each type holds. An alias or a
//! subtype is worked out when something first asks for it, since an
//! annotation needs an alias's target and `A and B` needs a subtype's
//! parents. After the types come the impls' own types and every signature.
//!
//! What takes its type from a value, such as an unannotated parameter with a
//! default, is left as [`crate::program::Untyped`].

pub(crate) mod annotation;
mod impls;
mod signature;
mod types;
pub mod values;

use std::cell::OnceCell;
use std::rc::Rc;

use nomi_syntax::ast::{
    Block, EnumVariant, InterfaceMethod, Node, NodeId, NodeKind, Param as AstParam, Syntax,
    TypeParam, WhereConstraint,
};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, Id, ParamId, TypeId};
use crate::diagnostic::{Diagnostic, Problem};
use crate::names::Name;
use crate::print::spelled;
use crate::program::{DeclKind, Meaning, Means, Program, Shape, TypeDecl, Use};
use crate::rules::Nodes;
use crate::scope::dependencies_first;
use crate::source::{Extent, Sources};
use crate::table::{HashMap, HashSet};
use crate::types::{Param, TypeKind};

use annotation::{Bare, Env};

/// Works out what every declaration of every file says. The body stage goes on
/// from what this returns, since a body writes annotations too.
pub(crate) fn run(sources: &Sources, program: Program) -> Declaring<'_> {
    let mut stage = Declaring::over(sources, program);
    let start = stage.program.diagnostics.len();
    stage.rules();
    let types = stage.types();
    stage.type_params(&types);
    for &decl in &types {
        stage.demand(decl);
    }
    let mut built = types.clone();
    let order = dependencies_first(sources, &stage.program);
    built.sort_by_cached_key(|&x| {
        let file = stage.program.decls[x].file;
        order.iter().position(|&y| y == file)
    });
    stage.break_cycles(&built);
    for &decl in &types {
        stage.type_body(decl);
    }
    stage.value_cycles(&types);
    stage.impls();
    stage.functions();
    stage.impl_args();
    // A file's are in the order it is written, but for its aliases' targets.
    // What a line names comes before the rules its function breaks.
    stage.program.diagnostics[start..].sort_by_key(|x| {
        let named = matches!(
            x.problem,
            Problem::UnknownType { .. } | Problem::SelfOutsideInterface
        );
        (x.file, x.pos.line, !named, x.pos)
    });
    let again = std::mem::take(&mut stage.again);
    stage.program.diagnostics.extend(again);
    let aliases = std::mem::take(&mut stage.aliases);
    stage.program.diagnostics.extend(aliases);
    stage
}

/// What a `where` asks: a type parameter and the interfaces it implements.
type Wheres = Vec<(ParamId, Box<[TypeId]>)>;

/// A declaration's syntax.
#[derive(Clone, Copy)]
pub(crate) enum Part<'a> {
    Node(&'a Node),
    Variant(&'a Syntax<EnumVariant>),
    Method(&'a Syntax<InterfaceMethod>),
}

/// What is worked out when something first asks for it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Demand {
    /// What an alias or a `type` is over.
    Over(DeclId),
    /// The default of a type's parameter, by its place.
    Default(DeclId, usize),
}

pub(crate) struct Declaring<'a> {
    pub(crate) sources: &'a Sources,
    pub(crate) program: Program,
    /// The syntax of what each file declares, by its [`FileId`], found when it
    /// is first asked for.
    parts: Vec<OnceCell<HashMap<DeclId, Part<'a>>>>,
    /// Each type's parameters.
    params: HashMap<DeclId, Vec<ParamId>>,
    /// What each type's `where` asks of its parameters.
    wheres: HashMap<DeclId, Wheres>,
    /// Everything asked for so far.
    asked: HashSet<Demand>,
    /// What is being worked out, each for the one before it. Asking for one
    /// of these again is a cycle.
    working: Vec<Demand>,
    /// How many annotations are being resolved, each a part of the one before
    /// it or of what that one names.
    depth: u32,
    /// The aliases on a cycle, which stand for nothing.
    cyclic: HashSet<DeclId>,
    /// The aliases of an `and` that joins what cannot be, which stand for
    /// nothing and have their one error.
    unjoined: HashSet<DeclId>,
    /// What is wrong with the types in an impl block's header, by the block,
    /// which is reported before the errors of its functions' bodies.
    pub(crate) headers: HashMap<(FileId, NodeId), Vec<Diagnostic>>,
    /// What is wrong with what aliases stand for, which is said last.
    aliases: Vec<Diagnostic>,
    /// What the `where` of a type names and nothing declares, said once more
    /// for the `option_from` the checker writes for the type.
    again: Vec<Diagnostic>,
    /// Every node of each file that a rule has asked for, by its [`FileId`].
    nodes: Vec<OnceCell<Rc<Nodes<'a>>>>,
}

/// The type parameters and the `where` of a type's declaration, and what an
/// error calls it.
struct Generics<'a> {
    params: &'a [TypeParam],
    wheres: &'a [WhereConstraint],
    what: &'static str,
}

/// What the stage found out beside the program's tables, which outlives the
/// syntax.
#[derive(Clone, Default)]
pub(crate) struct Rest {
    params: HashMap<DeclId, Vec<ParamId>>,
    wheres: HashMap<DeclId, Wheres>,
    asked: HashSet<Demand>,
    cyclic: HashSet<DeclId>,
    unjoined: HashSet<DeclId>,
}

impl<'a> Declaring<'a> {
    /// The type of std with the name of the host type `decl`, when the prelude
    /// has that name: a declaration of another with it does not count. Or
    /// `decl`.
    pub(crate) fn stands_for(&self, decl: DeclId) -> DeclId {
        let program = &self.program;
        let of = &program.decls[decl];
        let reserved = program
            .prelude
            .is_some_and(|x| program.scopes[x].names.contains_key(&of.name));
        let taken = of.kind == DeclKind::HostType && reserved;
        let std = taken.then(|| self.std_named(of.name)).flatten();
        std.unwrap_or(decl)
    }

    pub(crate) fn std_named(&self, name: Name) -> Option<DeclId> {
        let program = &self.program;
        let sources = self.sources;
        let mut std = sources.ids().filter(|&x| sources.is_std(x));
        std.find_map(|file| {
            let found = program.module_scope(file).names.get(&name)?.target.decl()?;
            program.decls[found].kind.is_type().then_some(found)
        })
    }

    /// The stage over `program`, where it was when [`Declaring::leave`] gave
    /// the program back, or at its start.
    pub(crate) fn over(sources: &'a Sources, mut program: Program) -> Declaring<'a> {
        let rest = std::mem::take(&mut program.rest);
        Declaring {
            sources,
            program,
            parts: sources.ids().map(|_| OnceCell::new()).collect(),
            params: rest.params,
            wheres: rest.wheres,
            asked: rest.asked,
            working: Vec::new(),
            depth: 0,
            cyclic: rest.cyclic,
            headers: HashMap::default(),
            unjoined: rest.unjoined,
            aliases: Vec::new(),
            again: Vec::new(),
            nodes: sources.ids().map(|_| OnceCell::new()).collect(),
        }
    }

    /// The program, which keeps what [`Declaring::over`] goes on from.
    pub(crate) fn leave(mut self) -> Program {
        self.program.rest = Rest {
            params: self.params,
            wheres: self.wheres,
            asked: self.asked,
            cyclic: self.cyclic,
            unjoined: self.unjoined,
        };
        self.program
    }

    /// The parameters that the function `decl` writes.
    pub(crate) fn written_params(&self, decl: DeclId) -> Option<&'a [AstParam]> {
        match self.part(decl)? {
            Part::Node(node) => match &node.kind {
                NodeKind::FuncDef(x) => Some(&x.params),
                NodeKind::ExternFunc(x) => Some(&x.params),
                NodeKind::KeywordDecl(x) => Some(&x.params),
                _ => None,
            },
            Part::Method(x) => Some(&x.kind.params),
            Part::Variant(_) => None,
        }
    }

    /// The type that the function `decl` says it gives.
    pub(crate) fn written_return(&self, decl: DeclId) -> Option<&'a nomi_syntax::ast::TypeExpr> {
        match self.part(decl)? {
            Part::Node(node) => match &node.kind {
                NodeKind::FuncDef(x) => x.return_type_expr.as_deref(),
                _ => None,
            },
            Part::Method(_) | Part::Variant(_) => None,
        }
    }

    pub(crate) fn report(&mut self, file: FileId, pos: Pos, width: usize, problem: Problem) {
        let end = if width == 0 {
            Pos::default()
        } else {
            pos.right(width)
        };
        self.report_to(file, pos, end, problem);
    }

    pub(crate) fn report_to(&mut self, file: FileId, pos: Pos, end: Pos, problem: Problem) {
        self.found(Diagnostic::new(file, Extent { start: pos, end }, problem));
    }

    fn found(&mut self, found: Diagnostic) {
        let of_alias = self.working.iter().any(|x| match x {
            Demand::Over(decl) => self.program.decls[*decl].kind == DeclKind::Alias,
            Demand::Default(..) => false,
        });
        match of_alias {
            true => self.aliases.push(found),
            false => self.program.diagnostics.push(found),
        }
    }

    /// Notes what the name at `pos` stands for.
    pub(crate) fn used(&mut self, file: FileId, pos: Pos, means: Means) {
        self.used_as(file, pos, means, None);
    }

    /// [`Declaring::used`], where the name has the type `ty`.
    pub(crate) fn used_as(&mut self, file: FileId, pos: Pos, means: Means, ty: Option<TypeId>) {
        if pos.is_known() {
            self.program.uses.insert((file, pos), Use { means, ty });
        }
    }

    /// Notes the text of the rule of each type that has one.
    fn rules(&mut self) {
        for id in self.program.new_decls() {
            let rule = match self.node(id).map(|x| &x.kind) {
                Some(NodeKind::StructDef(x)) => x.rule.as_deref(),
                Some(NodeKind::TypeDef(x)) => x.rule.as_deref(),
                _ => None,
            };
            if let Some(rule) = rule {
                let file = self.program.decls[id].file;
                let rule = self.sources[file].rule(rule).into();
                self.program.rules.insert(id, rule);
            }
        }
    }

    /// The syntax of `decl`, which one that the checker makes has none of.
    pub(crate) fn part(&self, decl: DeclId) -> Option<Part<'a>> {
        let file = self.program.decls[decl].file;
        let parts = self.parts[file.index()].get_or_init(|| self.syntax_of(file));
        parts.get(&decl).copied()
    }

    /// The syntax of each declaration of `file`.
    fn syntax_of(&self, file: FileId) -> HashMap<DeclId, Part<'a>> {
        let tree = &self.sources[file].tree;
        let mut out = HashMap::default();
        self.index_nodes(file, tree, &mut out);
        let blocks = &self.program.blocks;
        if blocks.keys().any(|x| x.0 == file) {
            walk(tree.view(), &mut |head, shape| {
                let block = head.filter(|x| blocks.contains_key(&(file, x.id)));
                if let Some(block) = block.and_then(|_| cast::<Block>(shape)) {
                    self.index_nodes(file, &block.stmts, &mut out);
                }
                true
            });
        }
        out
    }

    fn index_nodes(&self, file: FileId, nodes: &'a [Node], out: &mut HashMap<DeclId, Part<'a>>) {
        let mut put = |id: NodeId, part: Part<'a>| {
            if let Some(&decl) = self.program.by_node.get(&(file, id)) {
                out.insert(decl, part);
            }
        };
        for node in nodes {
            put(node.head.id, Part::Node(node));
            let items: &[Node] = match &node.kind {
                NodeKind::StructDef(x) => &x.items,
                NodeKind::TypeDef(x) => &x.items,
                NodeKind::ExternType(x) => &x.items,
                NodeKind::ImplBlock(x) => &x.items,
                NodeKind::EnumDef(x) => {
                    for variant in &x.variants {
                        put(variant.head.id, Part::Variant(variant));
                    }
                    &x.items
                }
                NodeKind::InterfaceDef(x) => {
                    for method in &x.methods {
                        put(method.head.id, Part::Method(method));
                    }
                    &[]
                }
                _ => &[],
            };
            for item in items {
                put(item.head.id, Part::Node(item));
            }
        }
    }

    /// Every node and record of `file`.
    pub(crate) fn nodes(&self, file: FileId) -> Rc<Nodes<'a>> {
        let nodes = || Rc::new(Nodes::of(&self.sources[file].tree));
        self.nodes[file.index()].get_or_init(nodes).clone()
    }

    fn types(&self) -> Vec<DeclId> {
        let mut types = self.program.new_decls();
        types.retain(|&x| self.program.decls[x].kind.is_type());
        types
    }

    fn node(&self, decl: DeclId) -> Option<&'a Node> {
        match self.part(decl)? {
            Part::Node(node) => Some(node),
            _ => None,
        }
    }

    fn generics(&self, decl: DeclId) -> Option<Generics<'a>> {
        let (params, wheres, what) = match &self.node(decl)?.kind {
            NodeKind::StructDef(x) => (&x.type_params, &x.where_clauses, "struct"),
            NodeKind::EnumDef(x) => (&x.type_params, &x.where_clauses, "enum"),
            NodeKind::TypeDef(x) => (&x.type_params, &x.where_clauses, "type"),
            NodeKind::ExternType(x) => (&x.type_params, &x.where_clauses, "host type"),
            NodeKind::InterfaceDef(x) => (&x.type_params, &x.where_clauses, "interface"),
            NodeKind::TypeAlias(x) => (&x.type_params, &x.where_clauses, "typealias"),
            _ => return None,
        };
        Some(Generics {
            params,
            wheres,
            what,
        })
    }

    pub(crate) fn own_params(&self, decl: DeclId) -> &[ParamId] {
        self.params.get(&decl).map_or(&[], Vec::as_slice)
    }

    /// The names a type's own declaration sees.
    pub(crate) fn env(&self, decl: DeclId) -> Env {
        let mut env = self.outer_env(decl);
        self.add_params(&mut env, self.own_params(decl));
        env
    }

    /// The names around a declaration, without its own parameters.
    pub(crate) fn outer_env(&self, decl: DeclId) -> Env {
        let of = &self.program.decls[decl];
        Env {
            file: of.file,
            scope: of.scope,
            params: Vec::new(),
            interface: match of.kind {
                DeclKind::Interface => Some(decl),
                DeclKind::Member => of.parent,
                _ => None,
            },
            function: None,
            in_body: false,
        }
    }

    pub(crate) fn file_env(&self, file: FileId) -> Env {
        Env {
            file,
            scope: self.program.files[file].scope,
            params: Vec::new(),
            interface: None,
            function: None,
            in_body: false,
        }
    }

    pub(crate) fn add_params(&self, env: &mut Env, params: &[ParamId]) {
        let params = params.iter();
        env.params
            .extend(params.map(|&x| (self.program.types.params[x].name, x)));
    }

    fn make_param(&mut self, file: FileId, name: &str, pos: Pos) -> ParamId {
        let name = self.program.names.intern(name);
        self.program.types.params.push(Param {
            name,
            file,
            pos,
            bounds: Vec::new(),
            written: Vec::new(),
            default: None,
            twin_of: None,
        })
    }

    /// Makes every type's parameters, then their defaults, then their bounds.
    fn type_params(&mut self, types: &[DeclId]) {
        for &decl in types {
            let Some(generics) = self.generics(decl) else {
                continue;
            };
            let file = self.program.decls[decl].file;
            let params = generics.params.iter();
            let params: Vec<ParamId> = params
                .map(|x| self.make_param(file, &x.name, x.pos))
                .collect();
            self.params.insert(decl, params.clone());
            let shape = Shape::Unknown;
            let meaning = Meaning::Type(TypeDecl { params, shape });
            self.program.set_meaning(decl, meaning);
        }
        for &decl in types {
            for i in 0..self.own_params(decl).len() {
                self.demand_default(decl, i);
            }
        }
        for &decl in types {
            let Some(generics) = self.generics(decl) else {
                continue;
            };
            let env = self.env(decl);
            let params = self.own_params(decl).to_vec();
            self.bounds(&env, generics.params, &params);
            let name = self.program.text(self.program.decls[decl].name);
            let context = match generics.what {
                "typealias" => format!("typealias {name}"),
                what => format!("{what} '{name}'"),
            };
            let before = self.program.diagnostics.len();
            let wheres = self.where_bounds(&env, generics.wheres, &context);
            self.apply_wheres(&wheres);
            self.wheres.insert(decl, wheres);
            self.said_again(decl, before);
        }
    }

    /// Notes the names nothing declares, of the errors from `before`, for the
    /// `option_from` that the type `decl` is given. Each is said again at the
    /// type's name (rust/go-defects.md).
    fn said_again(&mut self, decl: DeclId, before: usize) {
        let made = match self.node(decl).map(|x| &x.kind) {
            Some(NodeKind::TypeDef(x)) => {
                x.inner_type_expr.is_some() && (x.subtype || x.rule.is_some())
            }
            _ => false,
        };
        if !made {
            return;
        }
        let of = &self.program.decls[decl];
        let (file, pos) = (of.file, of.pos);
        let unknown = self.program.diagnostics[before..].iter();
        let unknown = unknown.filter(|x| matches!(x.problem, Problem::UnknownType { .. }));
        let again = unknown.map(|x| Diagnostic::new(file, pos, x.problem.clone()));
        self.again.extend(again);
    }

    /// Starts on `demand`. False when it was asked for before, whether it is
    /// finished or one of those being worked out.
    fn start(&mut self, demand: Demand) -> bool {
        let new = self.asked.insert(demand);
        if new {
            self.working.push(demand);
        }
        new
    }

    /// The demands from `demand` to the one being worked out, when `demand` is
    /// among them: a cycle.
    fn cycle(&self, demand: Demand) -> Vec<Demand> {
        let at = self.working.iter().position(|&x| x == demand);
        at.map_or(Vec::new(), |at| self.working[at..].to_vec())
    }

    /// The type a parameter stands for when an annotation leaves it out.
    fn demand_default(&mut self, decl: DeclId, i: usize) {
        let generics = self.generics(decl);
        let Some(written) = generics.as_ref().and_then(|x| x.params.get(i)) else {
            return;
        };
        let Some(default) = &written.default else {
            return;
        };
        let demand = Demand::Default(decl, i);
        if !self.start(demand) {
            let cycle = self.cycle(demand);
            if !cycle.is_empty() {
                let unknown = self.unknown();
                let param = self.own_params(decl)[i];
                self.program.types.params[param].default = Some(unknown);
                self.endless_defaults(&cycle);
            }
            return;
        }
        let env = self.outer_env(decl);
        let param = self.own_params(decl)[i];
        let text = spelled(default);
        let own = generics.as_ref().map_or(&[][..], |x| x.params);
        let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
        let ty = match words.find(|word| own.iter().any(|x| *x.name == **word)) {
            Some(named) => {
                let name = self.program.names.intern(named);
                let problem = Problem::DefaultNamesParam { name };
                self.report(env.file, written.pos, 0, problem);
                None
            }
            None => self.resolve(&env, default, Bare::Filled),
        };
        // An endless default already stands for nothing. One that no type is
        // found for is none, so that each annotation has to say the argument.
        if self.program.types.params[param].default.is_none() {
            self.program.types.params[param].default = ty;
        }
        self.working.pop();
    }

    /// Reports the defaults on a cycle, `<T = Box>` on `Box` itself. Those of
    /// the last type on it have the error.
    fn endless_defaults(&mut self, cycle: &[Demand]) {
        let decls = cycle.iter().filter_map(|x| match x {
            Demand::Default(decl, _) => Some(*decl),
            Demand::Over(_) => None,
        });
        let files = dependencies_first(self.sources, &self.program);
        let last = decls.max_by_key(|&x| {
            let file = self.program.decls[x].file;
            (files.iter().position(|&y| y == file), x)
        });
        for (at, &demand) in cycle.iter().enumerate() {
            let Demand::Default(decl, i) = demand else {
                continue;
            };
            if Some(decl) != last {
                continue;
            }
            let after = cycle[at + 1..].iter().chain(&cycle[..at]);
            let mut others = after.filter_map(|x| match x {
                Demand::Default(other, _) if *other != decl => Some(*other),
                _ => None,
            });
            let through = others.next().map(|x| self.program.decls[x].name);
            let param = self.own_params(decl)[i];
            let of = &self.program.types.params[param];
            let problem = Problem::EndlessDefault {
                owner: self.program.decls[decl].name,
                param: of.name,
                through,
            };
            let pos = of.pos;
            self.report(self.program.decls[decl].file, pos, 0, problem);
        }
    }

    /// The bounds written in a `<T: A>`.
    fn bounds(&mut self, env: &Env, written: &[TypeParam], params: &[ParamId]) {
        for (written, &param) in written.iter().zip(params) {
            for bound in &written.bounds {
                let text = spelled(bound).into();
                self.program.types.params[param].written.push(text);
                // One that names nothing is no error here.
                let before = self.program.diagnostics.len();
                let ty = self.resolve(env, bound, Bare::Filled);
                self.program.diagnostics.truncate(before);
                let interfaces = ty.and_then(|ty| self.program.interfaces_of(ty));
                let bounds = &mut self.program.types.params[param].bounds;
                bounds.extend(interfaces.into_iter().flatten());
            }
        }
    }

    /// What each clause of a `where` asks.
    fn where_bounds(&mut self, env: &Env, clauses: &[WhereConstraint], context: &str) -> Wheres {
        let mut out = Wheres::new();
        for clause in clauses {
            let name = self.program.names.intern(&clause.name);
            let Some(param) = env.param(name) else {
                let context = context.into();
                let problem = if &*clause.name == "self" {
                    Problem::WhereSelfOutsideDefault { context }
                } else {
                    Problem::WhereNamesUnknown { context, name }
                };
                self.report(env.file, clause.pos, 0, problem);
                continue;
            };
            let of = match (&*clause.name, env.interface) {
                ("self", Some(interface)) => Means::Decl(interface),
                _ => Means::Param(param),
            };
            self.used(env.file, clause.pos, of);
            let mut bounds = Vec::new();
            for bound in &clause.bounds {
                let Some(ty) = self.resolve(env, bound, Bare::Filled) else {
                    continue;
                };
                match self.program.interfaces_of(ty) {
                    Some(interfaces) => bounds.extend(interfaces),
                    None => {
                        let problem = Problem::WhereBoundNotInterface {
                            context: context.into(),
                            name,
                            ty,
                        };
                        self.report(env.file, clause.pos, 0, problem);
                    }
                }
            }
            if !bounds.is_empty() {
                out.push((param, bounds.into()));
            }
        }
        out
    }

    /// Makes a type's or an impl's `where` part of its parameters' bounds.
    fn apply_wheres(&mut self, wheres: &Wheres) {
        for (param, bounds) in wheres {
            for &bound in bounds {
                let text = self.program.display(bound).into();
                let param = &mut self.program.types.params[*param];
                param.bounds.push(bound);
                param.written.push(text);
            }
        }
    }

    pub(crate) fn unknown(&mut self) -> TypeId {
        self.program.types.unknown()
    }

    /// Works out the parents of a subtype and theirs, so that they can be
    /// compared.
    fn demand_parents(&mut self, ty: TypeId) {
        let mut named = Vec::new();
        self.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Named(decl, _) = kind {
                named.push(*decl);
            }
        });
        for decl in named {
            if self.asked.contains(&Demand::Over(decl)) {
                continue;
            }
            self.demand(decl);
            if let Some(Shape::Subtype { parents, .. }) =
                self.program.type_decl(decl).map(|x| &x.shape)
            {
                for parent in parents.clone() {
                    self.demand_parents(parent);
                }
            }
        }
    }
}
