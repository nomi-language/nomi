//! What a file names and nothing reads: the names it imports, and the locals
//! of its bodies.
//!
//! It runs once every body of the program is checked, since a file may be
//! imported for its impls alone, which any other file may use.

use nomi_syntax::ast::{
    Binary, Binding, CaseBranch, ConcurrentBlock, DotVariant, DotVariantType, EnumDef, ExternFunc,
    FieldAccess, FuncDef, GenericType, GroupSubtests, Ident, If, ImportStmt, InterfaceMethod, Is,
    KeywordDecl, Lambda, Node, NodeId, NodeKind, OrPattern, Param, PatternBinding,
    PatternDestructure, QualifiedType, SimpleType, StructDef, Subtests, TaggedString, TestDecl,
    Todo, TypeDef, TypeIdent,
};
use nomi_syntax::shape::{cast, walk, Field, View};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ImplId, LocalId};
use crate::body::syntax::names_among;
use crate::declare::{Declaring, Part};
use crate::diagnostic::{Diagnostic, Problem};
use crate::elaborate::{Reach, Through};
use crate::mispattern::Mispattern;
use crate::names::{is_discard, Name};
use crate::program::{DeclKind, ImplOrigin, LocalKind, Means, Program, Target};
use crate::scope::{imports, name_of, Import};
use crate::table::{HashMap, HashSet};

use crate::OfFile;

use super::{At, Rules};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unused {
    Local {
        name: Box<str>,
        kind: LocalKind,
        /// Whether a string writes it as `$name`, which is text.
        in_text: bool,
    },
    Module(Name),
    Directory(Name),
    /// The `self` among an import's braces, with the name it binds.
    Parent(Name),
    Name {
        bound: Name,
        /// What the import calls it, when it gives it another name.
        written: Option<Box<str>>,
    },
    /// A name that every file has without an import.
    InPrelude(Name),
}

impl Unused {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Unused::Local { .. } => "unused-binding",
            Unused::Module(_) | Unused::Directory(_) | Unused::Parent(_) | Unused::Name { .. } => {
                "unused-import"
            }
            Unused::InPrelude(_) => "redundant-prelude-import",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let text = |name: &Name| program.text(*name);
        match self {
            Unused::Local { name, kind, .. } => {
                format!("{} '{name}' is never read", kind.label())
            }
            Unused::Module(name) => format!(
                "imported module '{}' is unused — remove the import",
                text(name)
            ),
            Unused::Directory(name) => format!(
                "imported directory '{}' is unused — remove the import",
                text(name)
            ),
            Unused::Parent(name) => format!(
                "imported name 'self' (binding '{}') is unused — remove it from the import",
                text(name)
            ),
            Unused::Name { bound, written } => {
                let bound = text(bound);
                let (name, alias) = match written {
                    Some(written) => (&**written, format!(" (bound as '{bound}')")),
                    None => (bound, String::new()),
                };
                format!("imported name '{name}'{alias} is unused — remove it from the import")
            }
            Unused::InPrelude(name) => format!(
                "imported name '{}' is already in scope from the prelude — remove it from the \
                 import",
                text(name)
            ),
        }
    }
}

/// What the program reads, with where.
struct Reads {
    /// By file, what a name outside its imports stands for.
    targets: HashMap<FileId, HashSet<Target>>,
    locals: HashSet<LocalId>,
    /// The impls whose functions something reaches, with its file.
    impls: HashSet<(FileId, ImplId)>,
}

impl Reads {
    fn of(declared: &Declaring<'_>) -> Reads {
        let program = &declared.program;
        let mut lines: HashSet<(FileId, Pos)> = HashSet::default();
        for file in program.files_of(declared.sources) {
            for import in imports(&declared.sources[file].tree) {
                walk(View::Node(import.head, import.stmt), &mut |head, _| {
                    lines.extend(head.map(|x| (file, x.pos)));
                    true
                });
            }
        }
        let mut out = Reads {
            targets: HashMap::default(),
            locals: HashSet::default(),
            impls: HashSet::default(),
        };
        // What the language gives a type implements an interface it names.
        for (_, of) in program.impls.iter() {
            if matches!(of.origin, ImplOrigin::Block | ImplOrigin::TypeBody) {
                continue;
            }
            let target = of.interface.map(Target::Decl);
            out.targets.entry(of.file).or_default().extend(target);
        }
        let locals = program.locals.iter();
        let defined: HashSet<(FileId, Pos)> = locals.map(|x| (x.1.file, x.1.pos)).collect();
        for (at, used) in &program.uses {
            let target = match used.means {
                // A later alternative of a pattern binds the first one's name.
                Means::Local(_) if defined.contains(at) => continue,
                Means::Local(local) => {
                    out.locals.insert(local);
                    continue;
                }
                Means::Decl(decl) => Target::Decl(decl),
                Means::Module(file) => Target::Module(file),
                _ => continue,
            };
            if lines.contains(at) {
                continue;
            }
            out.targets.entry(at.0).or_default().insert(target);
            let held = target.decl().and_then(|x| program.decls[x].holder);
            out.impls.extend(held.map(|x| (at.0, x)));
        }
        let steps = &program.elaboration;
        let calls = steps.calls.iter().chain(&steps.references);
        let calls = calls.filter_map(|(at, x)| Some((at.0, x.through.as_ref()?)));
        let operators = steps.operators.iter().map(|(at, x)| (at.0, x));
        for (file, through) in calls.chain(operators) {
            if let &Through {
                reach: Some(Reach::Impl(by)),
                ..
            } = through
            {
                out.impls.insert((file, by));
            }
        }
        out
    }
}

/// Whether nothing is written yet in a place, but for a `todo`.
fn holds_todo(rules: &Rules<'_, '_>, body: &dyn Field) -> bool {
    let mut found = false;
    walk(body.view(), &mut |head, shape| {
        let name = cast::<Ident>(shape).filter(|x| &*x.name == "todo");
        let unread = name.and(head).is_some_and(|x| rules.means(x.pos).is_none());
        found |= unread || cast::<Todo>(shape).is_some();
        !found
    });
    found
}

/// What the body of the type that `at` declares holds beside its fields.
fn items_of<'a>(at: At<'a>) -> &'a [Node] {
    let of_struct = at.cast::<StructDef>().map(|x| &*x.items);
    let of_enum = || at.cast::<EnumDef>().map(|x| &*x.items);
    let of_type = || at.cast::<TypeDef>().map(|x| &*x.items);
    of_struct
        .or_else(of_enum)
        .or_else(of_type)
        .unwrap_or_default()
}

/// What the text says of the locals of a file, by where each is defined.
#[derive(Default)]
struct Sites<'a> {
    /// The names the text binds, whether or not the checker came to them.
    written: Vec<(Pos, &'a str)>,
    /// The names that a parameter's pattern binds, which are parameters too.
    params: HashSet<Pos>,
    /// Those that may go unread.
    excused: HashSet<Pos>,
}

impl<'a> Sites<'a> {
    fn excuse(&mut self, pattern: &Node) {
        self.excused.extend(positions(pattern));
    }

    fn bind(&mut self, pattern: &'a Node) {
        let names = names_among(pattern, false).into_iter();
        self.written.extend(names.map(|x| (x.pos, x.name)));
    }

    fn function(&mut self, params: &'a [Param], written: bool) {
        for param in params {
            let names = match &param.destructure {
                Some(pattern) => {
                    self.bind(pattern);
                    positions(pattern)
                }
                None if param.type_only => continue,
                None => {
                    self.written.push((param.pos, &param.name));
                    vec![param.pos]
                }
            };
            if !written {
                self.excused.extend(&names);
            }
            self.params.extend(names);
        }
    }
}

fn positions(pattern: &Node) -> Vec<Pos> {
    let names = names_among(pattern, true).into_iter();
    names.map(|x| x.pos).collect()
}

/// The names a file writes that are read by their spelling.
#[derive(Default)]
struct Words {
    /// Every one that stands alone.
    alone: HashSet<String>,
    /// The ones before a dot, with each start of a longer one.
    heads: HashSet<String>,
    /// The ones that stand for nothing where they are, by where: in a part
    /// that an error kept the checker from, or one that no body holds, such
    /// as the options of a `derive`.
    unreached: HashMap<String, Vec<Pos>>,
    /// Where a variant is written after a lone dot, which reads no import.
    short: HashSet<Pos>,
}

impl Words {
    fn of(rules: &Rules<'_, '_>, known: &Known<'_>) -> Words {
        let mut out = Words::default();
        let head = |out: &mut Words, path: &str| {
            let dots = path.match_indices(['.', ':']).map(|x| x.0);
            let ends = dots.chain([path.len()]);
            out.heads.extend(ends.map(|x| path[..x].to_string()));
        };
        rules.declared.nodes(rules.file).walk(&mut |at| {
            if at.cast::<ImportStmt>().is_some() {
                return false;
            }
            let mut name = None;
            if let Some(x) = at.cast::<FieldAccess>() {
                match &x.object.kind {
                    NodeKind::FilePath(x) => head(&mut out, &x.segments[0].name),
                    _ => head(&mut out, &At::node(&x.object).name_text()),
                }
            } else if let Some(x) = at.cast::<QualifiedType>() {
                head(&mut out, &x.module);
            } else if at.cast::<Binary>().is_some_and(|x| x.op.0 == "in") {
                head(&mut out, "Contains");
            } else if let Some(x) = at.cast::<Ident>() {
                name = Some(&x.name);
            } else if let Some(x) = at.cast::<TypeIdent>() {
                name = Some(&x.name);
            } else if let Some(x) = at.cast::<SimpleType>() {
                name = Some(&x.name);
            } else if let Some(x) = at.cast::<GenericType>() {
                name = Some(&x.name);
            } else if let Some(x) = at.cast::<TaggedString>() {
                name = Some(&x.tag);
            } else if at.cast::<DotVariant>().is_some() || at.cast::<DotVariantType>().is_some() {
                out.short.extend(at.head.map(|x| x.pos));
            }
            if let (Some(name), Some(of)) = (name, at.head) {
                out.alone.insert(name.to_string());
                if rules.means(of.pos).is_none() && !known.undefined.contains(&of.pos) {
                    out.unreached
                        .entry(name.to_string())
                        .or_default()
                        .push(of.pos);
                }
            }
            true
        });
        out
    }

    fn read(&self, name: &str) -> bool {
        self.heads.contains(name) || self.unreached.contains_key(name)
    }

    fn read_after(&self, name: &str, pos: Pos) -> bool {
        let all = self.unreached.get(name);
        all.is_some_and(|x| x.iter().any(|x| *x > pos))
    }
}

/// What the bodies of one file show of its names.
struct Known<'r> {
    reads: &'r Reads,
    /// The locals, by where each is.
    locals: HashMap<Pos, LocalId>,
    /// The names that nothing has.
    undefined: HashSet<Pos>,
    /// The patterns' names that a `once` has too, which is an error of its
    /// own.
    shadows: HashSet<Pos>,
    /// The bindings whose name stands for another declaration, which has all
    /// its reads.
    taken: HashSet<Pos>,
}

/// Adds to `files` what each of them names and nothing reads. `scopes` is
/// what the names of the program do wrong, outside blocks and inside them.
pub(crate) fn unused(
    declared: &mut Declaring<'_>,
    files: &mut [OfFile],
    scopes: [&[Diagnostic]; 2],
) {
    let reads = Reads::of(declared);
    for of in files {
        let file = of.file;
        let at = |is: fn(&Problem) -> bool| {
            let found = of.bodies.iter().filter(|x| is(&x.problem));
            found.map(|x| x.pos).collect()
        };
        let locals = declared.program.locals_of(file);
        let known = Known {
            reads: &reads,
            locals: locals.map(|(id, x)| (x.pos, id)).collect(),
            undefined: at(|x| matches!(x, Problem::UndefinedName { .. })),
            shadows: at(|x| matches!(x, Problem::Pattern(Mispattern::ShadowsOnce { .. }))),
            taken: {
                let is = |x: &&Diagnostic| matches!(x.problem, Problem::AlreadyDefined { .. });
                let found = scopes
                    .into_iter()
                    .flatten()
                    .filter(|x| x.file == file)
                    .filter(is);
                found.map(|x| x.pos).collect()
            },
        };
        let rules = Rules { declared, file };
        let error = |(pos, unused)| Diagnostic::new(file, pos, Problem::Unused(unused));
        let (mut names, late) = match rules.declared.sources.session {
            Some(_) => (Vec::new(), Vec::new()),
            None => rules.unused_imports(&known),
        };
        names.extend(rules.in_prelude());
        names.extend(rules.unread(&known));
        of.names.extend(names.into_iter().map(error));
        of.late.extend(late.into_iter().map(error));
    }
}

type Found = Vec<(Pos, Unused)>;

/// One thing an import brings.
struct Item {
    /// Where the import writes it.
    pos: Pos,
    /// Where it binds its name.
    bound: Pos,
    unused: fn(Name, Option<Box<str>>) -> Unused,
    written: Option<Box<str>>,
}

fn items(import: Import<'_>) -> Vec<Item> {
    let stmt = import.stmt;
    let mut out = Vec::new();
    let last = stmt.module_path.last();
    if stmt.names.is_empty() {
        let node = stmt.module_alias.as_deref().or(last);
        out.extend(node.map(|x| Item {
            pos: x.head.pos,
            bound: x.head.pos,
            unused: |name, _| Unused::Module(name),
            written: None,
        }));
        return out;
    }
    if stmt.public {
        return out;
    }
    for (i, node) in stmt.names.iter().enumerate() {
        let alias = stmt.aliases.get(i).and_then(Option::as_ref);
        out.push(Item {
            pos: node.head.pos,
            bound: alias.unwrap_or(node).head.pos,
            unused: |bound, written| Unused::Name { bound, written },
            written: alias.map(|_| name_of(node).into()),
        });
    }
    if let Some(last) = last.filter(|_| stmt.include_parent) {
        let at = stmt.self_pos;
        out.push(Item {
            pos: if at.is_known() { at } else { last.head.pos },
            bound: last.head.pos,
            unused: |name, _| Unused::Parent(name),
            written: None,
        });
    }
    out
}

impl<'a> Rules<'_, 'a> {
    /// The name and what it stands for that an import binds at `pos`.
    fn imported(&self, pos: Pos) -> Option<(Name, Target)> {
        let mut all = self.program().files[self.file].imported.iter();
        let found = all.find(|x| x.pos == pos)?;
        let resolved = found.target != Target::Unresolved;
        resolved.then_some((found.name, found.target))
    }

    /// The imports that nothing in the file names, and then those of which
    /// only the whole program could say.
    fn unused_imports(&self, known: &Known<'_>) -> (Found, Found) {
        let (mut found, mut late) = (Vec::new(), Vec::new());
        let none = HashSet::default();
        let targets = known.reads.targets.get(&self.file).unwrap_or(&none);
        let mut words = None;
        let all: Vec<Item> = imports(self.tree()).flat_map(items).collect();
        for (i, item) in all.iter().enumerate() {
            let Some((name, target)) = self.imported(item.bound) else {
                continue;
            };
            let again = all[i + 1..].iter().any(|x| {
                let other = self.imported(x.bound);
                other == Some((name, target))
            });
            // Two names of one thing are each read by their own spelling.
            let renamed = all.iter().any(|x| {
                let other = self.imported(x.bound);
                other.is_some_and(|x| x.0 != name && x.1 == target)
            });
            let read = targets.contains(&target) && !again;
            if read && !renamed && !self.is_variant(target) {
                continue;
            }
            let words = words.get_or_insert_with(|| Words::of(self, known));
            let read = read
                && match renamed {
                    true => {
                        let text = self.program().text(name);
                        words.alone.contains(text) || words.heads.contains(text)
                    }
                    false => self.names(target, &words.short),
                };
            if read || !again && words.read(self.program().text(name)) {
                continue;
            }
            let unused = match target {
                Target::Directory(_) => Unused::Directory(name),
                _ => (item.unused)(name, item.written.clone()),
            };
            let used = match target {
                // A whole file is imported for its impls too, and one beside
                // names of it is not.
                Target::Module(home)
                    if &*self.declared.sources[home].package != "std"
                        && !matches!(unused, Unused::Parent(_)) =>
                {
                    self.uses_impls_of(home, known.reads)
                }
                Target::Decl(decl) if self.names_rule(decl) => {
                    self.program().proves.contains(&(self.file, decl))
                }
                _ => {
                    found.push((item.pos, unused));
                    continue;
                }
            };
            if !used {
                late.push((item.pos, unused));
            }
        }
        (found, late)
    }

    fn is_variant(&self, target: Target) -> bool {
        let decl = target.decl().map(|x| &self.program().decls[x]);
        decl.is_some_and(|x| x.kind == DeclKind::Variant)
    }

    /// Whether the file names `target` other than at one of `short`.
    fn names(&self, target: Target, short: &HashSet<Pos>) -> bool {
        let mut uses = self.program().uses.iter();
        uses.any(|(at, x)| {
            let near = short.contains(&at.1)
                || short.contains(&Pos::new(at.1.line, at.1.col.saturating_sub(1)));
            at.0 == self.file && target.decl().is_some_and(|y| x.means == Means::Decl(y)) && !near
        })
    }

    /// Whether `decl` is a subtype whose rule is a function's name, so that
    /// a call of the function may prove it.
    fn names_rule(&self, decl: DeclId) -> bool {
        let Some(Part::Node(node)) = self.declared.part(decl) else {
            return false;
        };
        let NodeKind::TypeDef(x) = &node.kind else {
            return false;
        };
        let rule = x.rule.as_deref().filter(|_| x.subtype);
        rule.is_some_and(|x| match &x.kind {
            NodeKind::Ident(_) => true,
            NodeKind::FieldAccess(x) => matches!(x.object.kind, NodeKind::Ident(_)),
            _ => false,
        })
    }

    /// Whether the program uses an impl that `home` writes for a type of
    /// another file, which is in the program only while a file imports
    /// `home`.
    fn uses_impls_of(&self, home: FileId, reads: &Reads) -> bool {
        let program = self.program();
        program.impls_of(home).any(|(id, of)| {
            let Some(receiver) = of.receiver.filter(|_| of.origin == ImplOrigin::Block) else {
                return false;
            };
            if program.decls[receiver].file == home {
                return false;
            }
            let mut files = self.declared.sources.ids().filter(|&x| x != home);
            let asked = of.interface.map(|x| (receiver, x));
            // One that std has too is an error, and std uses its own.
            let in_std = |x: &ImplId| {
                let file = program.impls[*x].file;
                &*self.declared.sources[file].package == "std"
            };
            files.any(|x| reads.impls.contains(&(x, id)))
                || asked.is_some_and(|x| {
                    let of_both = program.answers.get(&x);
                    program.demanded.contains(&x) || of_both.is_some_and(|x| x.iter().any(in_std))
                })
        })
    }

    /// The imports of names that every file has.
    fn in_prelude(&self) -> Found {
        let program = self.program();
        let std = &*self.declared.sources[self.file].package == "std";
        let Some(prelude) = program.prelude.filter(|_| !std) else {
            return Vec::new();
        };
        let named = imports(self.tree()).filter(|x| !x.stmt.public && !x.stmt.names.is_empty());
        let own = named.flat_map(items).filter(|x| x.written.is_none());
        let found = own.filter_map(|item| {
            let (name, target) = self.imported(item.bound)?;
            let own = program.scopes[prelude].names.get(&name)?;
            (own.target == target).then_some((item.pos, Unused::InPrelude(name)))
        });
        found.collect()
    }

    /// The locals of the file that nothing reads.
    fn unread(&self, known: &Known<'_>) -> Found {
        let program = self.program();
        let sites = self.sites();
        let is = |pos: Pos, of: &HashSet<LocalId>| {
            let local = known.locals.get(&pos);
            local.is_some_and(|x| of.contains(x))
        };
        let mut unread = sites.written;
        unread.retain(|&(pos, name)| {
            !is_discard(name)
                && !is(pos, &known.reads.locals)
                && !is(pos, &program.hidden)
                && !sites.excused.contains(&pos)
                && !known.shadows.contains(&pos)
        });
        if unread.is_empty() {
            return Vec::new();
        }
        let words = Words::of(self, known);
        unread.retain(|&(pos, name)| known.taken.contains(&pos) || !words.read_after(name, pos));
        unread.sort();
        let found = unread.into_iter().map(|(pos, name)| {
            let unused = Unused::Local {
                name: name.into(),
                kind: match sites.params.contains(&pos) {
                    true => LocalKind::Param,
                    false => LocalKind::Binding,
                },
                in_text: is(pos, &program.in_text),
            };
            (pos, unused)
        });
        found.collect()
    }

    fn sites(&self) -> Sites<'a> {
        let mut out = Sites::default();
        let written = |body: &dyn Field| !holds_todo(self, body);
        let tops: HashSet<NodeId> = self.tree().iter().map(|x| x.head.id).collect();
        // The functions of types that are declared in a body, which has none.
        let mut refused: HashSet<NodeId> = HashSet::default();
        self.declared.nodes(self.file).walk(&mut |at| {
            if at.head.is_some_and(|x| refused.contains(&x.id)) {
                return false;
            }
            if at.head.is_some_and(|x| !tops.contains(&x.id)) {
                refused.extend(items_of(at).iter().map(|x| x.head.id));
            }
            if let Some(x) = at.cast::<FuncDef>() {
                let body = x.body.as_ref();
                out.function(&x.params, body.is_some_and(|x| written(x)));
            } else if let Some(x) = at.cast::<Lambda>() {
                out.function(&x.params, written(&x.body));
            } else if let Some(x) = at.cast::<InterfaceMethod>() {
                let body = x.body.as_ref();
                out.function(&x.params, body.is_some_and(|x| written(x)));
            } else if let Some(x) = at.cast::<ExternFunc>() {
                out.function(&x.params, false);
            } else if let Some(x) = at.cast::<KeywordDecl>() {
                out.function(&x.params, false);
            } else if let Some(x) = at.cast::<Is>() {
                out.excuse(&x.pattern);
            } else if let Some(x) = at.cast::<Binding>() {
                out.written.extend(at.head.map(|of| (of.pos, &*x.name)));
            } else if let Some(x) = at.cast::<PatternDestructure>() {
                out.bind(&x.pattern);
            } else if let Some(x) = at.cast::<PatternBinding>() {
                out.bind(&x.pattern);
            } else if let Some(x) = at.cast::<GroupSubtests>() {
                if let Some(pattern) = &x.pattern {
                    out.bind(pattern);
                }
            } else if let Some(x) = at.cast::<Subtests>() {
                if let Some(pattern) = &x.pattern {
                    out.bind(pattern);
                }
            } else if let Some(x) = at.cast::<ConcurrentBlock>() {
                let scope = x.scope.iter();
                out.written
                    .extend(scope.map(|x| (x.head.pos, &*x.kind.name)));
            } else if let Some(x) = at.cast::<CaseBranch>() {
                out.bind(&x.pattern);
                if !written(&x.body) {
                    out.excuse(&x.pattern);
                }
            } else if let Some(x) = at.cast::<If>() {
                let compares = |x: &Node| matches!(x.kind, NodeKind::IdentPattern(_));
                if let Some(pattern) = &x.cond_pattern {
                    out.bind(pattern);
                    if compares(pattern) || !written(&x.then) {
                        out.excuse(pattern);
                    }
                }
            } else if let Some(x) = at.cast::<TestDecl>() {
                if let (Some(pattern), Some(body)) = (&x.context_pattern, &x.body) {
                    out.bind(pattern);
                    if !written(body) {
                        out.excuse(pattern);
                    }
                }
            } else if let Some(x) = at.cast::<OrPattern>() {
                // The first alternative stands for the names of all.
                for other in x.alternatives.iter().skip(1) {
                    out.excuse(other);
                }
            }
            true
        });
        out
    }
}
