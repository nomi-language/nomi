//! What a load of the program checks before it runs: the rules that a value
//! written in the text is held to, and the rule of each generic subtype.

use std::rc::Rc;

use nomi_build::body::{Block, Check, Site};
use nomi_build::input::*;
use nomi_check::arena::{self, DeclId, FileId, Id};
use nomi_check::elaborate::Rule;
use nomi_syntax::ast::*;
use nomi_syntax::shape::{cast, Field};
use nomi_syntax::token::Pos;

use crate::reader::Reader;
use crate::syntax::{place, point, At};
use crate::texts::ungrouped;
use crate::world::World;

pub struct SiteOf {
    file: FileId,
    at: NodeId,
    of: Of,
}

#[derive(Clone, Copy)]
enum Of {
    /// The value is what the type's rule reads.
    Literal(Ty),
    /// The value keeps the rules of the type.
    Check(Ty),
    /// The rule of a type that has one, at the type it is tried at.
    Rule(DeclId, Ty),
}

/// A literal that a load holds to the rules of its type. Each number is one of
/// a site.
pub struct Held {
    pub file: FileId,
    pub at: NodeId,
    pub ty: arena::TypeId,
    /// What only makes the value. A plain literal has none.
    pub made: Option<u32>,
    /// The rules, each after those of the types that its own is over, and the
    /// site that tries it.
    pub rules: Vec<(Rule, u32)>,
}

/// What a load of the program tries.
#[derive(Default)]
pub struct Sites {
    pub all: Vec<SiteOf>,
    /// How many of them are in the program's image: the values in the order
    /// of the text, and then the declarations. The machine that loads one in
    /// Go calls an `option_from` by itself on a value it has made, so the
    /// others are only for this compiler, which tries each by a call.
    pub in_image: usize,
    pub held: Vec<Held>,
    /// The types of the program that have a rule, each with what tries it: at
    /// itself, or at each of the types that a generic one is tried at.
    pub ruled: Vec<(DeclId, Vec<u32>)>,
}

impl Sites {
    /// Those of the image that are in `file`, from `line` on.
    pub fn since_line(&self, world: &World<'_>, file: FileId, line: u32) -> Vec<u32> {
        let of_image = self.all.iter().take(self.in_image).enumerate();
        let is_there = |x: &SiteOf| {
            let at = world.node((x.file, x.at));
            x.file == file && at.is_some_and(|at| at.head.pos.line >= line)
        };
        let there = of_image.filter(|(_, x)| is_there(x));
        there.map(|(n, _)| n as u32).collect()
    }
}

pub fn of(world: &World<'_>) -> Sites {
    let p = world.program.borrow();
    let order = |(file, at): (FileId, NodeId)| {
        let head = world.node((file, at)).map(|x| x.head);
        let place = |x: Pos| (x.line, x.col);
        let key = head.map(|x| (place(x.pos), place(x.span.end)));
        (file.index(), key)
    };
    let mut out = Vec::new();
    let mut held: Vec<Held> = Vec::new();
    // The sites that are in no image, each with its place in `held`.
    let mut others = Vec::new();
    let ruled = p.elaboration.ruled.iter();
    let mut ruled: Vec<_> = ruled.filter(|x| world.is_own(x.0 .0)).collect();
    ruled.sort_by_key(|x| order(*x.0));
    for (&(file, at), ruled) in ruled {
        let own = world.checked(world.ty(&p, ruled.ty)).ok();
        let own = own.map(|x| world.tables().plain(x));
        let rules = ruled.of.iter().map(|x| world.ty(&p, x.ty));
        let rules: Vec<(Ty, bool)> = rules.map(|x| (x, apart(world, x, own))).collect();
        let node = world.node((file, at));
        let plain = node.is_some_and(|x| plain_literal(x));
        let read = rules.iter().find(|x| !x.1).or(rules.first());
        let mut add = |of| {
            out.push(SiteOf { file, at, of });
            out.len() as u32 - 1
        };
        let made = read.filter(|_| !plain);
        let made = made.map(|&(ty, _)| add(Of::Literal(ty)));
        let mut checks = Vec::new();
        for (&of, &(ty, apart)) in ruled.of.iter().zip(&rules) {
            let of_rule = Of::Check(ty);
            match apart {
                true => checks.push((of, add(of_rule))),
                false => {
                    others.push((held.len(), checks.len(), of_rule));
                    checks.push((of, 0));
                }
            }
        }
        held.push(Held {
            file,
            at,
            ty: ruled.ty,
            made,
            rules: checks,
        });
    }
    let mut tried = Vec::new();
    for (&decl, all) in &p.tried {
        let of = &p.decls[decl];
        if let (Some(at), Some(first), true) = (of.node, all.first(), world.is_own(of.file)) {
            let args = first.args.iter().map(|&x| world.ty(&p, x)).collect();
            if let Ok(id) = world.type_id(decl) {
                let ty = world.tables().ty(Type::Named(id, args));
                tried.push((order((of.file, at)), of.file, at, Of::Rule(decl, ty)));
            }
        }
    }
    tried.sort_by_key(|x| x.0);
    out.extend(
        tried
            .into_iter()
            .map(|(_, file, at, of)| SiteOf { file, at, of }),
    );
    let in_image = out.len();
    for (literal, rule, of) in others {
        let Held { file, at, .. } = held[literal];
        held[literal].rules[rule].1 = out.len() as u32;
        out.push(SiteOf { file, at, of });
    }
    let own = p.rules.keys().filter(|&&x| world.is_own(p.decls[x].file));
    let own = own.filter_map(|&x| Some((p.decls[x].file, p.decls[x].node?, x)));
    let mut own: Vec<_> = own.collect();
    own.sort_by_key(|x| order((x.0, x.1)));
    let mut ruled = Vec::new();
    for (file, at, decl) in own {
        let Ok(id) = world.type_id(decl) else {
            continue;
        };
        let args: Vec<Vec<Ty>> = match p.tried.get(&decl) {
            Some(all) => {
                let all = all.iter().map(|x| x.args.iter());
                all.map(|x| x.map(|&x| world.ty(&p, x)).collect()).collect()
            }
            None => vec![Vec::new()],
        };
        let mut tries = Vec::new();
        for args in args {
            let ty = world.tables().ty(Type::Named(id, args.into()));
            tries.push(out.len() as u32);
            let of = Of::Rule(decl, ty);
            out.push(SiteOf { file, at, of });
        }
        ruled.push((decl, tries));
    }
    Sites {
        all: out,
        in_image,
        held,
        ruled,
    }
}

/// Whether the rule of `ty` is called by itself: it is for some type
/// arguments, or reads another value than `own`, which the rule of the
/// literal's type reads.
fn apart(world: &World<'_>, ty: Ty, own: Option<Ty>) -> bool {
    let t = world.tables();
    let kind = t.kind(ty);
    let Type::Named(id, args) = &*kind else {
        return true;
    };
    let wraps = matches!(t.decl(*id).shape, Shape::Wrapper { .. });
    let reads = world.checked(ty).ok().map(|x| t.plain(x));
    !args.is_empty() || wraps || reads != own
}

/// Whether a load reads the value of a literal from the tree: a number of
/// its own type, a String or a Bool.
fn plain_literal(at: At<'_>) -> bool {
    let inner = |x: &Node| {
        let shape = match x.view() {
            nomi_syntax::shape::View::Node(_, shape) => shape,
            _ => return false,
        };
        let head = &x.head;
        plain_literal(At { head, shape })
    };
    if let Some(x) = at.is::<GroupedExpr>() {
        return inner(&x.expr);
    }
    if let Some(x) = at.is::<Unary>() {
        return x.op.0 == "-" && inner(&x.right);
    }
    let name = at.is::<TypeIdent>().map(|x| &*x.name);
    at.is::<IntLit>().is_some()
        || at.is::<FloatLit>().is_some()
        || at.is::<StringLit>().is_some()
        || matches!(name, Some("True" | "False"))
}

/// The expression at `at`, which the table of a file holds by its kind.
pub fn node(at: At<'_>) -> Option<Node> {
    macro_rules! of {
        ($($kind:ident)*) => {
            $(if let Some(x) = cast::<$kind>(at.shape) {
                return Some(Syntax { head: at.head.clone(), kind: x.clone().into() });
            })*
        };
    }
    of! {
        IntLit FloatLit DecimalLit PercentLit CodepointLit StringLit ListLit MapLit TupleLit
        TypeIdent Ident DotVariant Unary GroupedExpr Call FieldAccess StructLit RangeLit
        TaggedString Ascription StringInterp
    }
    None
}

/// The struct literal that `node` is, or is around: the one `{low: 2}` in
/// `Held({low: 2})`.
fn record(node: &Node) -> Option<&StructLit> {
    match &ungrouped(node).kind {
        NodeKind::StructLit(x) => Some(x),
        NodeKind::NamedArg(x) => record(&x.value),
        NodeKind::Call(x) => match &x.args[..] {
            [arg] => record(arg),
            _ => None,
        },
        _ => None,
    }
}

pub fn read(world: &World<'_>, of: &SiteOf) -> Result<Site> {
    let Some(at) = world.node((of.file, of.at)) else {
        return gap("a check of no text");
    };
    let written = node(at);
    let mut r = Reader::new(world, of.file);
    let pos = place(at.head).pos;
    let (rule, check, name) = match of.of {
        Of::Literal(ty) => {
            let name = format!("subtype literal at {}:{}", pos.line, pos.col);
            (ty, Check::Reads(world.checked(ty)?), name)
        }
        Of::Check(ty) => {
            let name = format!("subtype check at {}:{}", pos.line, pos.col);
            (ty, Check::Rules(ty), name)
        }
        Of::Rule(decl, ty) => {
            let p = world.program.borrow();
            let name = format!("subtype rule of {}", p.text(p.decls[decl].name));
            (ty, Check::Rules(ty), name)
        }
    };
    let value = match (of.of, &written) {
        (Of::Rule(..), _) => None,
        (_, Some(node)) => {
            r.see(node.view(), false);
            let t = world.tables();
            let of_struct = match &*t.kind(rule) {
                Type::Named(id, _) => matches!(t.decl(*id).shape, Shape::Struct(_)),
                _ => false,
            };
            let record = match of_struct {
                true => Some(match record(node) {
                    Some(x) => x,
                    None => return gap("a checked struct with no literal"),
                }),
                false => None,
            };
            Some(r.site_value(node, record, world.checked(rule)?)?)
        }
        _ => return gap("a checked value of another form"),
    };
    let block = Block {
        pos,
        stmts: Vec::new(),
    };
    Ok(Site {
        name: name.into(),
        pos: point(at.head.pos).unwrap_or(pos),
        value,
        check,
        body: Rc::new(r.done(Vec::new(), block)),
    })
}
