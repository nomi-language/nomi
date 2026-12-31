//! The literals that a rule is held against (vmhost/subtypes.go).

use std::collections::{HashMap, HashSet};

use nomi_build::input::{Checker, FnId, Home};
use nomi_build::program::Made;
use nomi_check::arena::{DeclId, FileId, Id, TypeId};
use nomi_check::elaborate::Rule;
use nomi_check::misfit::article;
use nomi_check::program::{DeclKind, Shape};
use nomi_check::render::Report;
use nomi_effects::{lacks, Evaluation};
use nomi_image::{FuncId, Image};
use nomi_syntax::ast::{Call, NodeId, NodeKind, StructDef, TypeDef};
use nomi_syntax::token::Pos;
use nomi_vm::held;

use super::{Barred, By, Pass, Unvalued, SAID_STEPS};
use crate::sites::{node, Held};
use crate::syntax::{place, At};
use crate::texts::ungrouped;

const BREAKS: &str = "literal-breaks-rule";
const UNCHECKED: &str = "unchecked-literal";

const WITHOUT_APP: &str = "a rule is checked with the value alone, and an app field exists only \
                           while the program runs";

const PURE_RULE: &str =
    "a rule runs when the program is compiled, on each literal checked as the type; it may read \
     an effect-free `once` and call pure functions that read no hash and whose cost its value's \
     size bounds, and nothing else";

const A_BUG: &str = "this is a bug in Nomi, not in your program; please report it at \
                     https://github.com/nomi-language/nomi/issues";

/// A literal with the rules that an error of it is about.
struct Literal<'a> {
    file: FileId,
    at: At<'a>,
    ty: TypeId,
    made: Option<u32>,
    rules: Vec<(Rule, u32)>,
}

/// A literal as its errors name it.
struct Named {
    text: String,
    ty: String,
    /// It is made of parts, and is named by its type.
    compound: bool,
}

/// The type whose rule it breaks.
struct Broken {
    ty: String,
    rule: String,
    /// The types from the literal's down to this one, without it, and whether
    /// each wraps the next.
    way: Vec<(String, bool)>,
}

/// Why a literal is not let through: a code, a message and a hint.
type Refused = (&'static str, String, Option<String>);

impl<'a> Pass<'_, 'a> {
    /// The errors of the rules that no literal can be held against, and then
    /// those of the literals. `within` is where the typed literals are.
    pub(super) fn subtypes(
        &self,
        files: &[FileId],
        sites: &HashMap<u32, FuncId>,
        within: &[(FileId, Pos)],
    ) -> Vec<Report> {
        let mut out = Vec::new();
        let mut refused = HashSet::new();
        for (decl, what) in &self.rules {
            let Some((file, pos)) = self.rule_pos(*decl) else {
                continue;
            };
            refused.insert(*decl);
            let why = match what.by {
                By::Effects => "a rule is a pure function of the value it checks",
                By::AppFields => WITHOUT_APP,
                By::Cost => "a rule must be bounded",
                By::Seed => "a rule must give the same answer in every run",
            };
            let name = {
                let p = self.world.program.borrow();
                p.text(p.decls[*decl].name).to_string()
            };
            let message = format!("the rule of {name} {}: {why}", what.says());
            let (code, hint) = what.told(BREAKS, Some(PURE_RULE.into()));
            out.push(self.report((file, pos, Pos::default()), code, message, hint));
        }
        for x in &self.held(files) {
            let last = x.rules.last().and_then(|x| self.declared(x.0.ty));
            if last.is_some_and(|x| refused.contains(&x)) {
                continue;
            }
            if let Some((code, message, hint)) = self.subtype(x, sites, within) {
                let (start, end) = extent(x.at);
                out.push(self.report((x.file, start, end), code, message, hint));
            }
        }
        out
    }

    /// The rules that do what one called for its value may not. A rule is
    /// tried where it is declared, in the image of `tries` when one of those
    /// does so. A generic type's is also what the program has for other types:
    /// each instance of it, and each function of an impl of an interface that
    /// its parameters are bound by.
    pub(super) fn barred_rules(
        &self,
        files: &[FileId],
        tries: Option<(&Image, &HashMap<u32, FuncId>)>,
        made: &Made,
    ) -> Vec<(DeclId, Barred)> {
        let mut out = Vec::new();
        for (decl, all) in &self.world.sites.ruled {
            if !files.contains(&self.world.program.borrow().decls[*decl].file) {
                continue;
            }
            let mut found = tries.map_or_else(Evaluation::default, |(image, sites)| {
                let funcs = all.iter().filter_map(|x| sites.get(x).copied());
                of_whole(image, funcs.collect())
            });
            let more = of_whole(&made.image, self.instances(*decl, made));
            found.effects.extend(more.effects);
            found.app_fields.extend(more.app_fields);
            found.unbounded.extend(more.unbounded);
            found.seeded.extend(more.seeded);
            out.extend(self.barred_by(&found).map(|x| (*decl, x)));
        }
        out
    }

    /// The functions of a program that the rule of a generic type can be, or
    /// can call.
    fn instances(&self, decl: DeclId, made: &Made) -> Vec<FuncId> {
        let bounds: HashSet<String> = {
            let p = self.world.program.borrow();
            let params = p
                .type_decl(decl)
                .map(|x| x.params.clone())
                .unwrap_or_default();
            if params.is_empty() {
                return Vec::new();
            }
            let bounds = params.iter().flat_map(|&x| &p.types.params[x].bounds);
            let bounds = bounds.filter_map(|&x| p.types.as_named(x));
            bounds
                .map(|x| p.text(p.decls[x.0].name).to_string())
                .collect()
        };
        let id = self.world.type_id(decl).ok();
        let own = id.and_then(|x| self.world.option_from(x).ok());
        let t = self.world.tables();
        let is_one = |func: FnId| match t.func(func).home {
            _ if Some(func) == own => true,
            Home::Impl(x) => {
                let interface = t.implementation(x).interface.clone();
                interface.is_some_and(|x| bounds.contains(&*x))
            }
            _ => false,
        };
        let all = made.functions.iter().filter(|x| is_one(x.0.func));
        all.map(|x| x.1).collect()
    }

    /// The literals that rules are for. The checker says of `UserId(0)` that it
    /// is a UserId, and of `0` that it is what a UserId wraps. The rules of the
    /// first hold those of the second, and the errors are about the `0`, as a
    /// UserId (`checkSubtypeLiteralAs` in internal/analysis/subtype_check.go).
    fn held(&self, files: &[FileId]) -> Vec<Literal<'a>> {
        let held = self.world.sites.held.iter();
        let held: Vec<&Held> = held.filter(|x| files.contains(&x.file)).collect();
        let by_place: HashMap<_, _> = held.iter().map(|x| ((x.file, x.at), *x)).collect();
        let mut within = HashSet::new();
        let mut out = Vec::new();
        for x in held {
            let Some(at) = self.world.node((x.file, x.at)) else {
                continue;
            };
            let mut of = Literal {
                file: x.file,
                at,
                ty: x.ty,
                made: x.made,
                rules: self.rules_of(x, at, &by_place),
            };
            if let Some((of_type, arg)) = self.wrapped(x, at) {
                let same = self.declared(x.ty) == Some(of_type);
                if same && self.is_of_inner(of_type, (x.file, arg)) {
                    continue;
                }
                if self.is_checked(of_type) {
                    within.insert((x.file, arg));
                    let arg = self.world.node((x.file, arg));
                    of.at = arg.filter(|_| same).unwrap_or(at);
                } else if let Some(inner) = by_place.get(&(x.file, arg)) {
                    // The type has no rule but its struct's.
                    of.rules
                        .retain(|x| !inner.rules.iter().any(|y| y.0.ty == x.0.ty));
                }
            }
            out.push(((x.file, x.at), of));
        }
        let entry = self.world.entry_file();
        out.retain(|(key, x)| !within.contains(key) && !x.rules.is_empty());
        let mut out: Vec<Literal> = out.into_iter().map(|x| x.1).collect();
        out.sort_by_key(|x| (x.file != entry, x.file.index(), x.at.head.pos));
        out
    }

    /// The rules of the literal `x`, and those of a type that the value in it
    /// names: `Over(S3["a"])` is an S3 too.
    fn rules_of(
        &self,
        x: &Held,
        at: At<'_>,
        by_place: &HashMap<(FileId, NodeId), &Held>,
    ) -> Vec<(Rule, u32)> {
        let inner = || {
            let (of_type, arg) = self.wrapped(x, at)?;
            let inner = by_place.get(&(x.file, arg))?;
            let node = self.world.node((x.file, arg))?;
            let is_one = self.is_checked(of_type) && inner.at != x.at;
            is_one.then(|| self.rules_of(inner, node, by_place))
        };
        let Some(inner) = inner() else {
            return x.rules.clone();
        };
        let rules = |all: &[(Rule, u32)]| all.iter().map(|x| x.0).collect();
        let both = Rule::beside(rules(&inner), rules(&x.rules));
        let site = |rule: &Rule| {
            let mut all = x.rules.iter().chain(&inner);
            all.find(|x| x.0.ty == rule.ty).map(|x| x.1)
        };
        both.into_iter()
            .filter_map(|x| Some((x, site(&x)?)))
            .collect()
    }

    /// The type that a literal with a type's name in front of one value names,
    /// and that value.
    fn wrapped(&self, x: &Held, at: At<'_>) -> Option<(DeclId, NodeId)> {
        let [arg] = &at.is::<Call>()?.args[..] else {
            return None;
        };
        let arg = match &arg.kind {
            NodeKind::NamedArg(x) => &x.value,
            _ => arg,
        };
        let inner = ungrouped(arg);
        let is_plain = matches!(
            inner.kind,
            NodeKind::IntLit(_)
                | NodeKind::FloatLit(_)
                | NodeKind::DecimalLit(_)
                | NodeKind::StringLit(_)
                | NodeKind::Unary(_)
        );
        let arg = if is_plain { arg } else { inner };
        let p = self.world.program.borrow();
        let called = p.elaboration.calls.get(&(x.file, x.at))?.decl?;
        let is_type = matches!(p.decls[called].kind, DeclKind::Distinct);
        is_type.then_some((called, arg.head.id))
    }

    /// Whether the literal `arg`, in the call form of `of_type`, is one of the
    /// type that this is over: it is written from parts, and `of_type` adds no
    /// rule (`checkedCtorArg` in internal/analysis/subtype_check.go).
    fn is_of_inner(&self, of_type: DeclId, arg: (FileId, NodeId)) -> bool {
        let of_parts = self.world.node(arg).and_then(node).is_some_and(|x| {
            matches!(
                x.kind,
                NodeKind::ListLit(_)
                    | NodeKind::MapLit(_)
                    | NodeKind::TupleLit(_)
                    | NodeKind::RangeLit(_)
                    | NodeKind::StructLit(_)
            )
        });
        let p = self.world.program.borrow();
        let shape = p.type_decl(of_type).map(|x| &x.shape);
        let adds = !matches!(shape, Some(Shape::Distinct { .. })) || p.rules.contains_key(&of_type);
        of_parts && !adds
    }

    /// Whether a value of a type is made one through a rule: the type has one,
    /// or wraps a type that is made so.
    fn is_checked(&self, decl: DeclId) -> bool {
        let p = self.world.program.borrow();
        let mut seen = HashSet::new();
        let mut at = decl;
        while seen.insert(at) {
            let shape = p.type_decl(at).map(|x| x.shape.clone());
            let inner = match shape {
                Some(Shape::Subtype { .. }) => return true,
                Some(Shape::Distinct { .. }) if p.rules.contains_key(&at) => return true,
                Some(Shape::Distinct { inner, .. }) => inner,
                _ => return false,
            };
            let Some(inner) = inner else { return false };
            match p.types.as_named(inner).map(|x| x.0) {
                Some(next) => at = next,
                None => return p.is_subtype(inner),
            }
        }
        false
    }

    fn declared(&self, ty: TypeId) -> Option<DeclId> {
        let p = self.world.program.borrow();
        p.types.as_named(ty).map(|x| x.0)
    }

    /// Where the rule of `decl` is, when a file of the program's has it.
    fn rule_pos(&self, decl: DeclId) -> Option<(FileId, Pos)> {
        let p = self.world.program.borrow();
        let of = &p.decls[decl];
        let at = self.world.node((of.file, of.node?))?;
        let of_type = at.is::<TypeDef>().map(|x| x.rule_pos);
        let pos = of_type.or(at.is::<StructDef>().map(|x| x.rule_pos))?;
        Some((of.file, pos))
    }

    fn subtype(
        &self,
        x: &Literal<'_>,
        sites: &HashMap<u32, FuncId>,
        within: &[(FileId, Pos)],
    ) -> Option<Refused> {
        let of = self.named(x.at, x.ty);
        let ty = &of.ty;
        let owner = ty.split('<').next().unwrap_or(ty);
        let instead = format!("build the value with `{owner}.option_from(...)`");
        let unable = |why: String| {
            let message = format!(
                "this {ty} literal cannot be checked when the program is compiled: its check \
                 reaches what the compiler does not support yet ({why})"
            );
            let hint = format!(
                "a literal of a subtype is checked by running its rule when the program is \
                 compiled; until its rule can run, {instead}"
            );
            Some((UNCHECKED, message, Some(hint)))
        };
        let value = |site: u32| match sites.get(&site) {
            Some(&func) => self.value(func),
            None => Err(Unvalued::Lacks("its value is not lowered".into())),
        };
        let made = x.made.map(|site| match value(site) {
            // Its cost is one that a run pays too.
            Err(Unvalued::Barred(what)) if what.by == By::Cost => sites
                .get(&site)
                .map_or(Err(Unvalued::OverSteps), |&x| self.call(x, Vec::new())),
            answer => answer,
        });
        match made {
            None | Some(Ok(_)) => {}
            Some(Err(Unvalued::Barred(what))) => {
                let mut why = what.says();
                if what.by == By::AppFields {
                    why += ", which exists only while the program runs";
                }
                let message = format!(
                    "this {ty} literal cannot be checked when the program is compiled: it leaves \
                     out a field whose default {why}"
                );
                let hint = format!("write the field as a literal, or {instead}");
                return Some((BREAKS, message, Some(hint)));
            }
            Some(Err(Unvalued::Lacks(why))) => return unable(why),
            Some(Err(why)) => {
                // A typed literal in it that is wrong has its own error.
                let (start, end) = extent(x.at);
                let inside = |x: &&(FileId, Pos)| (start..=end).contains(&x.1);
                let mut within = within.iter().filter(|y| y.0 == x.file);
                if within.any(|x| inside(&x)) {
                    return None;
                }
                let why = match why {
                    Unvalued::Failed(why) => why,
                    _ => format!("it did not finish within {SAID_STEPS}"),
                };
                let message = format!(
                    "internal: the check for this {ty} literal could not be built: making its \
                     value failed: {why}"
                );
                return Some((UNCHECKED, message, Some(A_BUG.into())));
            }
        }
        for &(rule, site) in &x.rules {
            let of = &self.named(x.at, rule.by);
            let answer = value(site);
            if matches!(&answer, Ok(x) if held(x).is_none_or(|x| x.0 != "None")) {
                continue;
            }
            let broken = self.broken(rule.by, rule.ty);
            let (step, text) = (&broken.ty, &broken.rule);
            let not_run = format!(
                "{} cannot be checked as {} {step} when the program is compiled: its rule `{text}`",
                of.text,
                article(step)
            );
            let (code, message, hint) = match answer {
                Ok(_) => (BREAKS, of.breaks(&broken), Some(of.at_run_time())),
                Err(Unvalued::Failed(why)) => {
                    let not = of.not_a(&broken);
                    let message = format!(
                        "{} is not {not}: {step}'s rule `{text}` failed: {why}",
                        of.text
                    );
                    (BREAKS, message, None)
                }
                Err(Unvalued::OverSteps) => {
                    let message = format!("{not_run} did not finish within {SAID_STEPS}");
                    (BREAKS, message, None)
                }
                Err(Unvalued::Lacks(why)) => return unable(why),
                Err(Unvalued::Barred(what)) => {
                    let mut message = format!("{not_run} {}", what.says());
                    let hint = match what.by {
                        By::Effects => Some("a rule must be a pure function of its value"),
                        By::Cost => Some("a rule must be bounded"),
                        By::AppFields => {
                            message = format!("{message}: {WITHOUT_APP}");
                            None
                        }
                        By::Seed => None,
                    };
                    let (code, hint) = what.told(BREAKS, hint.map(Into::into));
                    (code, message, hint)
                }
            };
            return Some((code, message, hint));
        }
        None
    }

    /// The literal at `at` as a `ty`.
    fn named(&self, at: At<'_>, ty: TypeId) -> Named {
        let node = node(at);
        let ty = self.world.program.borrow().display(ty);
        Named {
            text: node
                .as_ref()
                .map(nomi_format::render_node)
                .unwrap_or_default(),
            ty,
            compound: node.is_some_and(|x| {
                matches!(
                    x.kind,
                    NodeKind::StructLit(_)
                        | NodeKind::ListLit(_)
                        | NodeKind::MapLit(_)
                        | NodeKind::RangeLit(_)
                        | NodeKind::TupleLit(_)
                        | NodeKind::Call(_)
                )
            }),
        }
    }

    fn broken(&self, ty: TypeId, rule: TypeId) -> Broken {
        let mut p = self.world.program.borrow_mut();
        let way = p.way(ty, rule);
        let decl = p.types.as_named(rule).map(|x| x.0);
        let text = decl.and_then(|x| p.rules.get(&x));
        Broken {
            ty: p.display(rule),
            rule: text.map(|x| x.to_string()).unwrap_or_default(),
            way: way
                .iter()
                .map(|&(x, wraps)| (p.display(x), wraps))
                .collect(),
        }
    }
}

/// What those of `funcs` do that reach nothing `image` lacks.
fn of_whole(image: &Image, mut funcs: Vec<FuncId>) -> Evaluation {
    funcs.retain(|&x| lacks(image, x).is_none());
    match funcs.is_empty() {
        true => Evaluation::default(),
        false => Evaluation::of(image, &funcs),
    }
}

fn extent(at: At<'_>) -> (Pos, Pos) {
    let span = at.head.span;
    match span.is_known() {
        true => (span.start, span.end),
        false => (super::pos(place(at.head).pos), Pos::default()),
    }
}

impl Named {
    /// The member whose rule is broken, or is over the one that is.
    fn member<'b>(&self, broken: &'b Broken) -> Option<&'b str> {
        if self.compound || members(&self.ty).len() < 2 || broken.ty == self.ty {
            return None;
        }
        Some(broken.way.get(1).map_or(&*broken.ty, |x| &*x.0))
    }

    /// What it is not.
    fn not_a(&self, broken: &Broken) -> String {
        match self.member(broken) {
            Some(x) => format!("{} {x}, as {} requires", article(x), self.ty),
            None => format!("{} {}", article(&self.ty), self.ty),
        }
    }

    fn breaks(&self, broken: &Broken) -> String {
        let (Named { text, ty, .. }, Broken { ty: step, rule, .. }) = (self, broken);
        let not = self.not_a(broken);
        let is_false = format!("`{rule}` is false");
        if let Some(member) = self.member(broken) {
            if member == step {
                return format!("{text} is not {not}: {is_false}");
            }
            let below = broken.way.iter().skip(2).map(|x| &*x.0);
            let below: Vec<&str> = below.chain([&**step]).collect();
            let below = below.join(", which is a subtype of ");
            return format!(
                "{text} is not {not}: {member} is a subtype of {below}, and {step}'s rule \
                 {is_false}"
            );
        }
        match (self.compound, step == ty) {
            (true, true) => format!("this {ty} literal breaks its rule: {is_false}"),
            (true, false) if broken.way.iter().any(|x| x.1) => format!(
                "this {ty} literal breaks the rule of {step}: {}, and its rule {is_false}",
                broken.path()
            ),
            (true, false) => {
                format!(
                    "this {ty} literal breaks the rule of {step}, a supertype of it: {is_false}"
                )
            }
            (false, true) => format!("{text} is not {not}: {is_false}"),
            (false, false) => format!(
                "{text} is not {not}: {}, and {step}'s rule {is_false}",
                broken.path()
            ),
        }
    }

    /// How a value that is known only when the program runs is made one.
    fn at_run_time(&self) -> String {
        const START: &str = "a literal is checked when the program is compiled; a value known \
                             only when it runs";
        let owner = |x: &str| x.split('<').next().unwrap_or(x).to_string();
        let members = members(&self.ty);
        if members.len() < 2 {
            let (owner, ty) = (owner(&self.ty), &self.ty);
            return format!("{START} goes through `{owner}.option_from(...)`, an `Option<{ty}>`");
        }
        let calls = members.into_iter().map(owner);
        let calls: Vec<String> = calls.map(|x| format!("`{x}.option_from(...)`")).collect();
        let calls = calls.join(" and ");
        format!("{START} is {} when each of {calls} is Some", self.ty)
    }
}

impl Broken {
    /// How the literal's type comes to this one: `Positive is a subtype of
    /// NonNegative`, `UserId wraps PositiveInt, which is a subtype of …`.
    fn path(&self) -> String {
        let names = self.way.iter().map(|x| &*x.0).skip(1);
        let next = names.chain([&*self.ty]);
        let mut out = self.way.first().map(|x| x.0.clone()).unwrap_or_default();
        for (i, (next, (_, wraps))) in next.zip(&self.way).enumerate() {
            out += if i > 0 { ", which" } else { "" };
            out += if *wraps {
                " wraps "
            } else {
                " is a subtype of "
            };
            out += next;
        }
        out
    }
}

/// `text`, a type, at each ` and ` outside its brackets.
fn members(text: &str) -> Vec<&str> {
    const AND: &str = " and ";
    let (mut out, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in text.char_indices() {
        match c {
            '<' | '(' | '[' | '{' => depth += 1,
            '>' | ')' | ']' | '}' => depth -= 1,
            ' ' if depth == 0 && text[i..].starts_with(AND) => {
                out.push(&text[start..i]);
                start = i + AND.len();
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}
