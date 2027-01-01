//! The search through the standard library's public functions, by a name, by a
//! word of their docs or by their types.

use std::collections::HashMap;

use nomi_check::arena::{DeclId, Id, ParamId, TypeId};
use nomi_check::print::spelled;
use nomi_check::program::{ImplOrigin, Meaning, Program, Shape};
use nomi_hover::signature;
use nomi_hover::tree::Function;
use nomi_lsp::view::View;
use nomi_syntax::ast::{Node, NodeKind, TypeExpr, TypeParam, Visibility, WhereConstraint};
use nomi_syntax::shape::Shape as Syntax;
use serde_json::{json, Value};

use crate::types::{Search, Signature, Step, Steps, Taken, Type};

/// How many answers there are when no number is asked for.
const LIMIT: usize = 20;

/// Std's public functions, and what its types implement.
pub struct Index {
    entries: Vec<Entry>,
    steps: Steps,
}

struct Entry {
    /// The function as a program calls it, `Iter.map` or `io.print`.
    name: String,
    module: String,
    signature: String,
    /// The first paragraph of its doc comment.
    doc: String,
    types: Signature,
}

/// What std declares that answers `query`, the nearest first.
pub fn search_std(index: &Index, query: &str, limit: i64) -> Result<Value, String> {
    let limit = usize::try_from(limit).ok().filter(|x| *x > 0);
    let search = Search::parse(query);
    let name = query.trim().to_lowercase();
    let score = |x: &Entry| match &search {
        Some(search) => search.score(&x.types, &index.steps),
        None => x.score(&name),
    };
    let entries = index.entries.iter();
    let mut found: Vec<(u8, &Entry)> = entries.filter_map(|x| Some((score(x)?, x))).collect();
    found.sort_by_key(|x| x.0);
    let nearest = found.into_iter().take(limit.unwrap_or(LIMIT));
    let results: Vec<Value> = nearest.map(|x| x.1.json()).collect();
    Ok(json!({"results": results}))
}

impl Entry {
    /// How near the lower-case `query` is to the name: 0 for the name or the
    /// end of it after a dot, 1 for a part of it, 2 for a part of the doc.
    fn score(&self, query: &str) -> Option<u8> {
        let name = self.name.to_lowercase();
        let before = name.strip_suffix(query);
        if before.is_some_and(|x| x.is_empty() || x.ends_with('.')) {
            Some(0)
        } else if name.contains(query) {
            Some(1)
        } else {
            self.doc.to_lowercase().contains(query).then_some(2)
        }
    }

    fn json(&self) -> Value {
        let (name, module, signature) = (&self.name, &self.module, &self.signature);
        let mut out = json!({"name": name, "module": module, "signature": signature});
        if !self.doc.is_empty() {
            out["doc"] = json!(self.doc);
        }
        out
    }
}

/// What the functions of one owner share.
struct Owner<'a> {
    /// What a call writes before the function's name: a type's name, or a
    /// module's.
    name: &'a str,
    module: &'a str,
    /// The type that `self` is.
    receiver: Option<&'a str>,
    wheres: &'a [WhereConstraint],
}

impl Index {
    pub fn of(std: &View) -> Index {
        let sources = &std.sources;
        let modules = sources.ids().filter_map(|file| {
            let module = sources[file].module.strip_prefix("std/")?;
            (!module.starts_with('_')).then_some((module, file))
        });
        let mut modules: Vec<_> = modules.collect();
        modules.sort_by_key(|x| x.0);
        let mut entries = Vec::new();
        for (module, file) in modules {
            for node in &sources[file].tree {
                declared(module, node, &mut entries);
            }
            let impls = std.program.impls.iter();
            let made = impls.filter(|(_, x)| x.file == file);
            let made = made.filter(|(_, x)| x.origin == ImplOrigin::OwnOptionFrom);
            let items = made.flat_map(|(_, x)| x.items.iter().copied());
            entries.extend(items.filter_map(|x| option_from(&std.program, module, x)));
        }
        let steps = steps(&std.program);
        Index { entries, steps }
    }
}

/// Adds the public functions that `node` declares.
fn declared(module: &str, node: &Node, out: &mut Vec<Entry>) {
    // A type's own functions.
    let mut body =
        |name: &str, params: &[TypeParam], wheres: &[WhereConstraint], items: &[Node]| {
            let names: Vec<&str> = params.iter().map(|x| &*x.name).collect();
            let receiver = match names.is_empty() {
                true => name.to_string(),
                false => format!("{name}<{}>", names.join(", ")),
            };
            let owner = Owner {
                name,
                module,
                receiver: Some(&receiver),
                wheres,
            };
            out.extend(items.iter().filter_map(|x| function(&owner, x)));
        };
    match &node.kind {
        NodeKind::StructDef(x) => body(&x.name, &x.type_params, &x.where_clauses, &x.items),
        NodeKind::EnumDef(x) => body(&x.name, &x.type_params, &x.where_clauses, &x.items),
        NodeKind::TypeDef(x) => body(&x.name, &x.type_params, &x.where_clauses, &x.items),
        NodeKind::ExternType(x) => body(&x.name, &x.type_params, &x.where_clauses, &x.items),
        NodeKind::ImplBlock(x) => {
            let receiver = x.receiver.as_deref().filter(|_| x.interface.is_none());
            if let Some(receiver) = receiver.map(spelled) {
                let owner = Owner {
                    name: receiver.split('<').next().unwrap_or_default(),
                    module,
                    receiver: Some(&receiver),
                    wheres: &x.where_clauses,
                };
                out.extend(x.items.iter().filter_map(|x| function(&owner, x)));
            }
        }
        NodeKind::InterfaceDef(x) if x.visibility == Visibility::Public => {
            let owner = Owner {
                name: &x.name,
                module,
                receiver: Some(&x.name),
                wheres: &x.where_clauses,
            };
            out.extend(x.methods.iter().filter_map(|x| {
                let of = Function::of(&x.kind)?;
                // A member has no keyword here, since a type gives it a body.
                let text = signature::written(&Function { answers: "", ..of });
                let text = text.trim_start_matches("fn ").to_string();
                Some(entry(&owner, &of, text, &x.kind.doc))
            }));
        }
        _ => {
            let owner = Owner {
                name: module,
                module,
                receiver: None,
                wheres: &[],
            };
            out.extend(function(&owner, node));
        }
    }
}

/// The function that `node` is, when it is a public one.
fn function(owner: &Owner, node: &Node) -> Option<Entry> {
    let (shape, visibility, doc): (&dyn Syntax, _, _) = match &node.kind {
        NodeKind::FuncDef(x) => (&**x, x.visibility, &x.doc),
        NodeKind::ExternFunc(x) => (&**x, x.visibility, &x.doc),
        _ => return None,
    };
    let of = Function::of(shape).filter(|_| visibility == Visibility::Public)?;
    let text = signature::written(&Function {
        answers: "",
        wheres: &[],
        ..of
    });
    Some(entry(owner, &of, text, doc))
}

fn entry(owner: &Owner, of: &Function, signature: String, doc: &str) -> Entry {
    let ty = |written: &TypeExpr| match (spelled(written), owner.receiver) {
        (text, Some(receiver)) if text == "self" => Type::parse(receiver),
        (text, _) => Type::parse(&text),
    };
    let takes = of.params.iter().map(|x| Taken {
        ty: x.type_annotation.as_deref().map_or(Type::named("?"), ty),
        has_default: x.default.is_some(),
    });
    let own = of.type_params.iter().map(|x| (&x.name, &x.bounds));
    let wheres = owner.wheres.iter().chain(of.wheres);
    let mut bounds: HashMap<String, Vec<String>> = HashMap::new();
    for (name, of) in own.chain(wheres.map(|x| (&x.name, &x.bounds))) {
        let all = bounds.entry(name.to_string()).or_default();
        all.extend(of.iter().map(|x| Type::parse(&spelled(x)).name));
    }
    let doc = doc.trim().split("\n\n").next().unwrap_or_default();
    Entry {
        name: format!("{}.{}", owner.name, of.name),
        module: owner.module.to_string(),
        signature,
        doc: doc.split_whitespace().collect::<Vec<_>>().join(" "),
        types: Signature {
            takes: takes.collect(),
            answers: of.ret.map_or(Type::named("Unit"), ty),
            bounds,
        },
    }
}

/// The function `decl`, which a type's rule makes and no text writes.
fn option_from(program: &Program, module: &str, decl: DeclId) -> Option<Entry> {
    let of = &program.decls[decl];
    if of.visibility != Visibility::Public {
        return None;
    }
    let Meaning::Function(own) = program.meaning(decl) else {
        return None;
    };
    let own = program.types.as_func(own.ty)?;
    let owner = program.impls[of.holder?].receiver?;
    let name = program.text(program.decls[owner].name);
    let params = names(program, &program.type_decl(owner)?.params);
    let params = match params.is_empty() {
        true => String::new(),
        false => format!("<{}>", params.join(", ")),
    };
    let takes = program.display(*own.params.first()?);
    let answers = program.display(own.ret);
    Some(Entry {
        name: format!("{name}.option_from"),
        module: module.to_string(),
        signature: format!("fn option_from{params}(value: {takes}) -> {answers}"),
        doc: format!(
            "`Some` of the value when it satisfies {name}'s rules, `None` when it does not."
        ),
        types: Signature {
            takes: vec![Taken {
                ty: Type::parse(&takes),
                has_default: false,
            }],
            answers: Type::parse(&answers),
            bounds: HashMap::new(),
        },
    })
}

fn names<'a>(program: &'a Program, params: &[ParamId]) -> Vec<&'a str> {
    let name = |x: &ParamId| program.text(program.types.params[*x].name);
    params.iter().map(name).collect()
}

/// What each type of std implements, and what each subtype is one of.
fn steps(program: &Program) -> Steps {
    let shown = |x: TypeId| Type::parse(&program.display(x));
    let mut steps = Steps::default();
    for (id, own) in program.impls.iter() {
        let head = program.heads[id.index()].as_ref();
        let Some((interface, head)) = own.interface.zip(head) else {
            continue;
        };
        // One with an argument that nothing says is an interface of no type.
        let args: Option<Vec<Type>> = head.args.iter().map(|x| Some(shown((*x)?))).collect();
        let Some(args) = args else { continue };
        let (from, name) = (shown(head.receiver), program.decls[interface].name);
        let name = program.text(name).to_string();
        let to = Type { name, args };
        let all = steps.impls.entry(from.name.clone()).or_default();
        all.push(Step { from, to });
    }
    for (decl, of) in program.decls.iter() {
        let Some(ty) = program.type_decl(decl) else {
            continue;
        };
        let Shape::Subtype { parents, .. } = &ty.shape else {
            continue;
        };
        let name = program.text(of.name).to_string();
        let args = names(program, &ty.params).into_iter().map(Type::named);
        let from = Type {
            args: args.collect(),
            name: name.clone(),
        };
        let parents = parents.iter().map(|x| Step {
            from: from.clone(),
            to: shown(*x),
        });
        steps.parents.insert(name, parents.collect());
    }
    steps
}
