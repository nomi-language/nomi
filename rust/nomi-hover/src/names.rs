//! The hover of a name.

use nomi_check::arena::{DeclId, LocalId, ParamId, TypeId};
use nomi_check::elaborate::{Call, Reach};
use nomi_check::print::spelled;
use nomi_check::program::{
    Decl, DeclKind, ImplOrigin, Label, LocalKind, Meaning, Means, Program, Shape,
};
use nomi_check::source::Sources;
use nomi_check::types::TypeKind;
use nomi_query::{self as query, Named};
use nomi_syntax::ast::{
    EnumDef, FieldAccess, KeywordDecl, Node, NodeKind, OnceBinding, Param, TypeDef, TypeIdent,
    VariantKind,
};
use nomi_syntax::shape::{cast, Shape as Syntax};
use nomi_syntax::token::Pos;

use crate::examples::examples;
use crate::signature::{self, For};
use crate::tree::{bound_lambda, declaration, field_at, record_at, variant, Function};
use crate::types::Values;
use crate::{add, fence, flow, locales, modules, type_params, At, Hover};

/// The hover of the name at a place.
pub fn hover(at: At) -> Option<Hover> {
    let At {
        program,
        sources,
        file,
        pos,
    } = at;
    if let Some(part) = dotted(at) {
        return hover(part);
    }
    let Some(named) = query::meaning_at(program, sources, file, pos) else {
        return label(at).or_else(|| modules::missing(at));
    };
    let (start, name) = query::name_at(&sources[file], pos)?;
    // The name of a type `Signal.Level` has a dot.
    let (start, len) = match named.means {
        Means::Decl(_) if named.pos != start => {
            query::written(program, sources, (file, named.pos), named.means)
        }
        _ => (start, name.len()),
    };
    let markdown = match named.means {
        Means::Decl(decl) => of_decl(at, named, decl)?,
        Means::Param(param) => type_params::hover(program, sources, param),
        Means::Local(id) => local(at, named, id),
        Means::Field { .. } => field(at, named)?,
        Means::Module(_) | Means::Directory(_) => modules::hover(at, named, name),
        Means::Wildcard | Means::Old => return None,
    };
    Some(Hover {
        markdown,
        start,
        end: start.right(len),
    })
}

/// The last part of the name of a type `Signal.Level`, for a place at its dot.
fn dotted(at: At) -> Option<At> {
    let At {
        program,
        sources,
        file,
        pos,
    } = at;
    let line = sources[file].line(pos.line)?;
    line.get(pos.col as usize - 1..)
        .filter(|x| x.starts_with('.'))?;
    let part = pos.right(1);
    let of = query::meaning_at(program, sources, file, part)?;
    let is_type = matches!(of.means, Means::Decl(x) if program.decls[x].kind.is_type());
    let (start, _) = query::written(program, sources, (file, of.pos), of.means);
    (is_type && start < pos).then_some(At { pos: part, ..at })
}

/// What a completion shows of a name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Described {
    /// One line: the first of its signature.
    pub signature: String,
    /// What its hover says below the signature, in Markdown.
    pub doc: String,
}

/// What a completion in `at.file` shows of `name`, which means `means` there.
/// It is the hover of the name where it is defined, without what comes
/// after the doc comment.
pub fn described(at: At, name: &str, means: Means) -> Described {
    let named = Named {
        // No place in the text has the name yet.
        pos: Pos::new(u32::MAX, 1),
        means,
        ty: None,
        defines: true,
    };
    let markdown = match means {
        Means::Decl(decl) => of_decl(at, named, decl).or_else(|| derived(at, decl, false)),
        Means::Param(param) => Some(type_params::hover(at.program, at.sources, param)),
        Means::Local(id) => Some(local(at, named, id)),
        Means::Module(_) | Means::Directory(_) => Some(modules::hover(at, named, name)),
        Means::Field { .. } | Means::Wildcard | Means::Old => None,
    };
    let markdown = markdown.unwrap_or_default();
    let ending = match means {
        Means::Decl(decl) => ending(at, decl),
        _ => String::new(),
    };
    let markdown = markdown.strip_suffix(&*ending).unwrap_or(&markdown);
    let fenced = markdown
        .strip_prefix("```nomi\n")
        .and_then(|x| x.split_once("\n```"));
    if let Some((code, doc)) = fenced {
        let line = code.lines().next().unwrap_or_default().trim();
        return Described {
            signature: line.trim_end_matches('{').trim_end().to_string(),
            doc: doc.trim().to_string(),
        };
    }
    let (first, doc) = markdown.split_once("\n\n").unwrap_or((markdown, ""));
    let first = first.trim();
    match first.is_empty() || first.contains('\n') {
        true => Described {
            signature: String::new(),
            doc: markdown.trim().to_string(),
        },
        false => Described {
            signature: first.replace('`', ""),
            doc: doc.trim().to_string(),
        },
    }
}

/// The hover of the label of an argument, `size:` in `area(size: 2)`.
fn label(at: At) -> Option<Hover> {
    let (start, name) = query::name_at(&at.sources[at.file], at.pos)?;
    let Label::Parameter { name: of, ty, .. } =
        query::label_at(at.program, at.sources, at.file, at.pos)?
    else {
        return None;
    };
    let ty = Values::new(at.program).text(ty);
    Some(Hover {
        markdown: fence(&format!("{}: {ty}", at.program.text(of))),
        start,
        end: start.right(name.len()),
    })
}

fn of_decl(at: At, named: Named, decl: DeclId) -> Option<String> {
    let program = at.program;
    match program.decls[decl].kind {
        DeclKind::Function | DeclKind::HostFunction | DeclKind::Member => function(at, named, decl),
        DeclKind::Variant => of_variant(at, named, decl, false),
        DeclKind::Once => once(at, decl),
        DeclKind::Distinct => match constructor(at, named, decl) {
            Some(text) => Some(text),
            None => type_of(at, decl, true),
        },
        _ => type_of(at, decl, true),
    }
}

/// What the page about `decl`'s module says of it: its hover where it is
/// declared, without the interfaces that a type has impls of, each of which
/// the page shows with its functions, and without its examples.
pub fn in_reference(program: &Program, sources: &Sources, decl: DeclId) -> Option<String> {
    let of = &program.decls[decl];
    let (file, pos) = (of.file, of.pos);
    let at = At {
        program,
        sources,
        file,
        pos,
    };
    let head = match of.kind {
        DeclKind::Function if of.node.is_none() => return made(at, decl, &Vec::new()),
        DeclKind::Function | DeclKind::HostFunction | DeclKind::Member => {
            as_declared(at, decl, true)?
        }
        DeclKind::Once => once_line(at, decl)?,
        DeclKind::Variant => return variant_text(at, decl, &[], false),
        _ => return type_with(at, decl, false, false),
    };
    Some(with_doc(at, decl, head))
}

/// The function that the name of the distinct type `decl` is as a value.
fn constructor(at: At, named: Named, decl: DeclId) -> Option<String> {
    let program = at.program;
    if query::is_callee(at.sources, at.file, named.pos) {
        return None;
    }
    let path = query::nodes_at(&at.sources[at.file], named.pos);
    let mut own = path.iter().rev().filter(|x| {
        let access = cast::<FieldAccess>(x.shape);
        x.shape.name() == "TypeIdent" || access.is_some_and(|x| x.field.head.pos == named.pos)
    });
    let ty = own.find_map(|x| program.values.get(&(at.file, x.head.id)))?;
    let ty = program.types.as_func(*ty)?;
    let values = Values::new(program);
    let params: Vec<String> = ty.params.iter().map(|x| values.text(*x)).collect();
    let name = program.text(program.decls[decl].name);
    let (params, ret) = (params.join(", "), values.text(ty.ret));
    Some(fence(&format!("fn {name}({params}) -> {ret}")))
}

/// A function's signature, for the call at a place, and then what it is of
/// and its doc.
fn function(at: At, named: Named, decl: DeclId) -> Option<String> {
    let (program, sources) = (at.program, at.sources);
    if let Some(text) = flow::checked(at, named.pos) {
        return Some(text);
    }
    let call = (!named.defines)
        .then(|| query::call_at(program, sources, at.file, named.pos))
        .flatten();
    // `String.contains?` is a function for each type that it looks for, and the
    // call says which.
    let is_same = |x: &DeclId| {
        let (own, of) = (&program.decls[*x], &program.decls[decl]);
        own.name == of.name && own.kind == of.kind && own.node.is_some()
    };
    let decl = call
        .and_then(|x| query::runs_for(program, x).or(x.decl))
        .filter(|x| is_same(x))
        .unwrap_or(decl);
    // The call of an interface's function shows the impl that it runs.
    if let Some((runs, receiver)) = call.and_then(|x| dispatched(program, x, decl)) {
        let signature = signature::function(program, sources, runs, For::Receiver(&receiver))?;
        return Some(with_docs(at, runs, fence(&signature.text())));
    }
    // A function that an impl writes has the type of its `self` written out.
    let is_member = program.decls[decl].kind == DeclKind::Member;
    let given = call.map(|x| match is_member {
        true => instance(program, x),
        false => x.instance.clone(),
    });
    let given = given.unwrap_or_default();
    if program.decls[decl].node.is_none() {
        return made(at, decl, &given);
    }
    let answers = call.and_then(|x| answers(program, x, decl));
    let is_open = given.iter().any(|x| program.types.has_params(x.1));
    if !given.is_empty() && (answers.is_some() || !is_open) {
        let receiver = answers.or_else(|| reached_through(at, named));
        let of = For::Call {
            given: &given,
            receiver: receiver.as_deref(),
        };
        let signature = signature::function(program, sources, decl, of)?;
        return Some(with_docs(at, decl, fence(&signature.text())));
    }
    // The call of one of `Divide<Int, Int>` shows what it does alone.
    let through = call.and_then(|x| x.through.as_ref());
    let is_open = |x: &TypeId| program.types.has_params(*x);
    let has_role = through.is_none_or(|x| x.args.iter().all(is_open));
    Some(with_docs(at, decl, as_declared(at, decl, has_role)?))
}

/// The signature of the function `decl` as it is written, and what it is of
/// when `has_role`.
fn as_declared(at: At, decl: DeclId, has_role: bool) -> Option<String> {
    let owner = signature::owner(at.program, decl);
    let of = For::Declared(owner);
    let signature = signature::function(at.program, at.sources, decl, of)?;
    let mut out = fence(&signature.text());
    if has_role {
        add(&mut out, &role(at.program, decl, &at.program.decls[decl]));
    }
    Some(out)
}

/// Whether `decl` is the `option_from` that a rule gives a type.
pub(crate) fn is_option_from(program: &Program, decl: DeclId) -> bool {
    let block = program.decls[decl].holder.map(|x| program.impls[x].origin);
    matches!(
        block,
        Some(ImplOrigin::OwnOptionFrom | ImplOrigin::OptionFrom)
    )
}

/// A function that no text writes: the `option_from` that a rule gives a type,
/// or one that a `derive` makes. `given` is what its call has for the type
/// parameters.
fn made(at: At, decl: DeclId, given: &crate::types::Instance) -> Option<String> {
    let program = at.program;
    let of = &program.decls[decl];
    let block = &program.impls[of.holder?];
    let name = signature::owner(program, decl)?;
    if matches!(block.origin, ImplOrigin::Derive | ImplOrigin::NameOnlyDebug) {
        return derived(at, decl, given.is_empty());
    }
    // One that no call has filled in is generic as its type is.
    let open = &program.type_decl(block.receiver?)?.params;
    let open = if given.is_empty() { &open[..] } else { &[] };
    let answers = match block.origin {
        ImplOrigin::OwnOptionFrom => "",
        ImplOrigin::OptionFrom => "`OptionFrom.option_from` for {}, which its rule supplies: ",
        _ => return None,
    };
    let Meaning::Function(own) = program.meaning(decl) else {
        return None;
    };
    let ty = program.types.as_func(own.ty)?;
    let values = Values {
        given,
        ..Values::new(program)
    };
    let text = |ty: TypeId| match given.is_empty() {
        true => program.display(ty),
        false => values.text(ty),
    };
    let takes = ty.params.first().map(|x| text(*x))?;
    let ret = text(ty.ret);
    let given_bounds = given.iter().map(|x| (values.text(x.1), x.0));
    let open_bounds = open.iter().map(|&x| (param_name(program, x), x));
    let bounds: Vec<String> = given_bounds
        .chain(open_bounds)
        .map(|(name, x)| (name, signature::bounds_of(program, x, &[])))
        .filter(|x| !x.1.is_empty())
        .map(|(name, bounds)| format!("{name}: {}", bounds.join(" and ")))
        .collect();
    let bounds = signature::clause(&bounds);
    let params = param_list(program, open);
    let mut out = fence(&format!(
        "fn option_from{params}(value: {takes}) -> {ret}{bounds}"
    ));
    if given.is_empty() {
        add(&mut out, &role(program, decl, of));
    }
    let answers = answers.replace("{}", name);
    add(
        &mut out,
        &format!(
            "{answers}`Some` of the value when it satisfies {name}'s rules, `None` when it does \
             not."
        ),
    );
    Some(out)
}

fn param_name(program: &Program, param: ParamId) -> String {
    program.text(program.types.params[param].name).to_string()
}

/// `<K, V>`, and nothing for no parameters.
fn param_list(program: &Program, params: &[ParamId]) -> String {
    let names = params.iter().map(|&x| param_name(program, x));
    let names: Vec<String> = names.collect();
    match names.is_empty() {
        true => String::new(),
        false => format!("<{}>", names.join(", ")),
    }
}

/// The type `decl` with its type parameters: `Map<K, V>`.
pub fn with_params(program: &Program, decl: DeclId) -> String {
    let params = program.type_decl(decl).map_or(&[][..], |x| &x.params);
    let name = program.text(program.decls[decl].name);
    format!("{name}{}", param_list(program, params))
}

/// The function that a `derive` makes, as its interface declares it for the
/// type. One that `is_open` is generic as the type is, and asks the same
/// interface of each parameter.
fn derived(at: At, decl: DeclId, is_open: bool) -> Option<String> {
    let program = at.program;
    let member = interface_function(program, decl)?;
    let block = &program.impls[program.decls[decl].holder?];
    let params = &program.type_decl(block.receiver?)?.params;
    let params = if is_open { &params[..] } else { &[] };
    let name = program.text(program.decls[block.receiver?].name);
    let receiver = format!("{name}{}", param_list(program, params));
    let of = For::Receiver(&receiver);
    let mut signature = signature::function(program, at.sources, member, of)?;
    if !params.is_empty() {
        let open = format!("{}(", param_list(program, params));
        signature.label = signature.label.replacen('(', &open, 1);
        let interface = program.text(program.decls[block.interface?].name);
        let bounds = params.iter().map(|&x| param_name(program, x));
        let bounds: Vec<String> = bounds.map(|x| format!("{x}: {interface}")).collect();
        signature.clauses = signature::clause(&bounds);
    }
    let mut out = fence(&signature.text());
    add(&mut out, &role(program, decl, &program.decls[decl]));
    Some(out)
}

/// The function of an interface that the impl's function `decl` is for.
pub fn interface_function(program: &Program, decl: DeclId) -> Option<DeclId> {
    let of = &program.decls[decl];
    let interface = program.impls[of.holder?].interface?;
    let Shape::Interface { members, .. } = &program.type_decl(interface)?.shape else {
        return None;
    };
    let is_it = |x: &&DeclId| program.decls[**x].name == of.name;
    members.iter().find(is_it).copied()
}

/// The function of an impl that `call`, of the interface's function `member`,
/// runs, and the type of the value it is for. Nothing when no impl writes it.
fn dispatched(program: &Program, call: &Call, member: DeclId) -> Option<(DeclId, String)> {
    if program.decls[member].kind != DeclKind::Member {
        return None;
    }
    let through = call.through.as_ref()?;
    let Some(Reach::Impl(block)) = through.reach else {
        return None;
    };
    let runs = program.runs(block, member);
    let is_written = program.decls[runs].node.is_some() && runs != member;
    is_written.then(|| (runs, Values::new(program).text(through.receiver)))
}

/// The type of the value that `call`, of the interface's function `member`, is
/// for. Nothing where that is a type parameter.
fn answers(program: &Program, call: &Call, member: DeclId) -> Option<String> {
    let through = call.through.as_ref()?;
    if program.decls[member].kind != DeclKind::Member {
        return None;
    }
    let is_open = program.types.has_params(through.receiver);
    (!is_open).then(|| Values::new(program).text(through.receiver))
}

/// What `call` gives the type parameters of what it calls, with those of its
/// interface.
pub(crate) fn instance(
    program: &Program,
    call: &Call,
) -> Vec<(nomi_check::arena::ParamId, TypeId)> {
    let mut given = call.instance.clone();
    if let Some(through) = &call.through {
        if let Some(interface) = program.type_decl(through.interface) {
            if let Shape::Interface { self_param, .. } = interface.shape {
                given.push((self_param, through.receiver));
            }
            let params = interface.params.iter().copied();
            given.extend(params.zip(through.args.iter().copied()));
        }
    }
    given
}

/// The name of the type before the dot of `List.map`.
fn reached_through(at: At, named: Named) -> Option<String> {
    let path = query::nodes_at(&at.sources[at.file], named.pos);
    let access = path.iter().find_map(|x| {
        let access = cast::<FieldAccess>(x.shape)?;
        (access.field.head.pos == named.pos).then_some(access)
    })?;
    match &access.object.kind {
        NodeKind::TypeIdent(TypeIdent { name }) => Some(name.to_string()),
        _ => None,
    }
}

/// The interface that the impl's function `decl` is for.
pub fn answers_for(program: &Program, decl: DeclId) -> Option<DeclId> {
    let block = &program.impls[program.decls[decl].holder?];
    // A function in a type's declaration may be the one of an impl there.
    let conforming = || {
        let own = block.receiver?;
        let conforms = program.impls.iter().map(|x| x.1);
        let mut conforms = conforms.filter(|y| y.receiver == Some(own));
        conforms.find_map(|x| x.interface.filter(|_| x.items.contains(&decl)))
    };
    block.interface.or_else(conforming)
}

/// What a function is of: the type it is in, or the interface.
fn role(program: &Program, decl: DeclId, of: &Decl) -> String {
    let name = |x: DeclId| program.text(program.decls[x].name);
    if of.kind == DeclKind::Member {
        let owner = of.parent.map(name);
        return owner.map_or(String::new(), |x| format!("*interface* `{x}`"));
    }
    let Some(block) = of.holder.map(|x| &program.impls[x]) else {
        return String::new();
    };
    match (answers_for(program, decl), block.receiver) {
        (Some(interface), _) => format!("*impl* `{}.{}`", name(interface), program.text(of.name)),
        (None, Some(owner)) => format!("*type function on* `{}`", name(owner)),
        (None, None) => String::new(),
    }
}

/// `out` with the doc comment of `decl` below it.
fn with_doc(at: At, decl: DeclId, mut out: String) -> String {
    let path = declaration(at.program, at.sources, decl).unwrap_or_default();
    add(&mut out, path.last().map_or("", |x| doc(x.shape)));
    out
}

/// `out` with the doc comment and the examples of `decl` below it.
pub(crate) fn with_docs(at: At, decl: DeclId, out: String) -> String {
    let mut out = with_doc(at, decl, out);
    if at.program.decls[decl].kind != DeclKind::Member {
        out.push_str(&ending(at, decl));
    }
    out
}

/// What the hover of `decl` has after its doc comment, with the blank line
/// before it: its examples, and the texts of a phrase or a noun.
fn ending(at: At, decl: DeclId) -> String {
    let path = declaration(at.program, at.sources, decl).unwrap_or_default();
    let mut out = String::new();
    add(
        &mut out,
        &path
            .last()
            .and_then(|x| examples(x.shape))
            .unwrap_or_default(),
    );
    add(&mut out, &locales::texts(at, decl).unwrap_or_default());
    out
}

/// The doc comment of a declaration.
pub(crate) fn doc(shape: &dyn Syntax) -> &str {
    let mut doc = "";
    shape.fields(&mut |name, view| {
        if let ("doc", nomi_syntax::shape::View::Text(text)) = (name, view) {
            doc = text;
        }
    });
    doc
}

/// A type's declaration, the interfaces it has impls of, and its doc, with its
/// examples when `has_examples`.
pub(crate) fn type_of(at: At, decl: DeclId, has_examples: bool) -> Option<String> {
    type_with(at, decl, true, has_examples)
}

fn type_with(at: At, decl: DeclId, has_impls: bool, has_examples: bool) -> Option<String> {
    let program = at.program;
    let path = declaration(program, at.sources, decl)?;
    let own = path.last()?;
    let rule = signature::rule(program, decl);
    let mut out = fence(&signature::type_of(own.shape, rule)?);
    let of = &program.decls[decl];
    if has_impls && !matches!(of.kind, DeclKind::Interface | DeclKind::Alias) {
        add(&mut out, &implements(program, decl));
    }
    if of.opaque {
        add(
            &mut out,
            "*opaque — construction surface is private to its file*",
        );
    }
    add(&mut out, doc(own.shape));
    add(&mut out, &note(program, decl));
    if let Some(examples) = examples(own.shape).filter(|_| has_examples) {
        add(&mut out, &examples);
    }
    Some(out)
}

/// The interfaces that the text gives a type impls of.
fn implements(program: &Program, decl: DeclId) -> String {
    let is_written = |x: &nomi_check::arena::ImplId| {
        let origin = program.impls[*x].origin;
        origin != ImplOrigin::OptionFrom
    };
    let of_type = program.answers.iter().filter(|x| x.0 .0 == decl);
    let written = of_type.filter(|x| x.1.iter().any(is_written));
    let mut names: Vec<&str> = written
        .map(|x| program.text(program.decls[x.0 .1].name))
        .collect();
    names.sort_unstable();
    names.dedup();
    let names: Vec<String> = names.iter().map(|x| format!("`{x}`")).collect();
    match names.is_empty() {
        true => String::new(),
        false => format!("*impl* {}", names.join(", ")),
    }
}

/// What a type with a rule is, the types it narrows, and how a value becomes
/// one.
fn note(program: &Program, decl: DeclId) -> String {
    let Some(of) = program.type_decl(decl) else {
        return String::new();
    };
    let name = program.text(program.decls[decl].name);
    let mut out = match &of.shape {
        Shape::Struct { rule: Some(_), .. } => "*validated struct*".to_string(),
        Shape::Distinct { .. } if checks(program, decl) => {
            format!("*validated type*: `{name}` converts to nothing")
        }
        Shape::Subtype { .. } => "*subtype*".to_string(),
        _ => return String::new(),
    };
    if let Shape::Subtype { parents, .. } = &of.shape {
        out.push_str(&narrows(program, name, parents));
    }
    out.push_str(&checked_when(name));
    out
}

/// When a value of the type `name`, which has a rule, is checked.
fn checked_when(name: &str) -> String {
    format!(
        ". A literal where a {name} is expected is checked when the program is compiled; \
         `{name}.option_from(...)` checks a value when it runs."
    )
}

/// What a hover says below the doc of the subtype that `of` writes, as far as
/// its text tells: the types above those that it names are left out. Nothing
/// for a type that is no subtype.
pub fn subtype_note(of: &TypeDef) -> String {
    let Some(first) = of.inner_type_expr.as_ref().filter(|_| of.subtype) else {
        return String::new();
    };
    let parents = [&**first].into_iter().chain(&of.more_parents);
    let parents: Vec<String> = parents.map(|x| format!("`{}`", spelled(x))).collect();
    let (name, when) = (&of.name, checked_when(&of.name));
    let parents = joined(&parents);
    format!("*subtype*: `{name}` is a subtype of {parents}{when}")
}

/// Whether a value of the distinct type `decl` is checked when it is made: by
/// a rule of its own, or by that of the type it is over.
fn checks(program: &Program, decl: DeclId) -> bool {
    let Some(of) = program.type_decl(decl) else {
        return false;
    };
    match &of.shape {
        Shape::Distinct { rule: Some(_), .. } => true,
        Shape::Distinct {
            inner: Some(inner), ..
        } => program
            .types
            .as_named(*inner)
            .is_some_and(|x| x.0 != decl && is_checked(program, x.0)),
        _ => false,
    }
}

fn is_checked(program: &Program, decl: DeclId) -> bool {
    match program.type_decl(decl).map(|x| &x.shape) {
        Some(Shape::Subtype { .. }) => true,
        Some(Shape::Distinct { .. }) => checks(program, decl),
        _ => false,
    }
}

/// The types above a subtype: a chain, or its several parents and what is
/// above those.
fn narrows(program: &Program, own: &str, parents: &[TypeId]) -> String {
    let above = |ty: TypeId| -> Vec<TypeId> {
        let of = program
            .types
            .as_named(ty)
            .and_then(|x| program.type_decl(x.0));
        match of.map(|x| &x.shape) {
            Some(Shape::Subtype { parents, .. }) => parents.clone(),
            _ => Vec::new(),
        }
    };
    // `NonEmptyRange<Float>` narrows a `Range<Float>`.
    let mut given: Vec<(ParamId, TypeId)> = Vec::new();
    let mut chain = vec![own.to_string()];
    let mut next = parents.to_vec();
    while let [one] = next[..] {
        chain.push(match given.is_empty() {
            true => program.display(one),
            false => {
                let values = Values {
                    given: &given,
                    ..Values::new(program)
                };
                values.text(one)
            }
        });
        given = args_of(program, one, &given);
        next = above(one);
    }
    if next.is_empty() {
        return format!(": `{}`", chain.join("` is a subtype of `"));
    }
    let direct: Vec<String> = parents.iter().map(|x| program.display(*x)).collect();
    // The nearest first: a type is before each that it narrows.
    let mut order: Vec<TypeId> = Vec::new();
    parents_first(&above, parents, &mut order);
    let (bases, mut further): (Vec<TypeId>, Vec<TypeId>) =
        order.into_iter().rev().partition(|x| above(*x).is_empty());
    further.extend(bases);
    let further: Vec<String> = further.iter().map(|x| program.display(*x)).collect();
    // `Ordered<T>` and `Unique<U>` are both over a `List<T>`, each by its own
    // parameter.
    let mut shown: Vec<String> = Vec::new();
    for text in further {
        if !direct.contains(&text) && !shown.contains(&text) {
            shown.push(text);
        }
    }
    let further = shown;
    let quoted = |x: &[String]| joined(&x.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>());
    let mut out = format!(": `{own}` is a subtype of {}", quoted(&direct));
    if !further.is_empty() {
        out.push_str(&format!(", and through them {}", quoted(&further)));
    }
    out
}

/// What the type `ty` gives its parameters, when none of it is a parameter of
/// the declaration that names it. `given` has what the place gives those.
fn args_of(program: &Program, ty: TypeId, given: &[(ParamId, TypeId)]) -> Vec<(ParamId, TypeId)> {
    let Some((decl, args)) = program.types.as_named(ty) else {
        return Vec::new();
    };
    let own = |x: &TypeId| {
        let param = given.iter().find(|y| match program.types.kind(*x) {
            TypeKind::Param(x) => *x == y.0,
            _ => false,
        });
        param.map_or(*x, |x| x.1)
    };
    let args: Vec<TypeId> = args.iter().map(own).collect();
    if args.iter().any(|x| program.types.has_params(*x)) {
        return Vec::new();
    }
    let params = program.type_decl(decl).map_or(&[][..], |x| &x.params);
    params.iter().copied().zip(args).collect()
}

/// Adds each type of `of` to `out` after the types above it.
fn parents_first(above: &dyn Fn(TypeId) -> Vec<TypeId>, of: &[TypeId], out: &mut Vec<TypeId>) {
    for &ty in of {
        if !out.contains(&ty) {
            parents_first(above, &above(ty), out);
            out.push(ty);
        }
    }
}

/// `A`, `A and B` or `A, B and C`.
pub(crate) fn joined(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// A variant with its enum, for the value at a place when the text gives its
/// type, and its own doc or its enum's. `is_expected` is of one whose enum the
/// place says.
pub(crate) fn of_variant(at: At, named: Named, decl: DeclId, is_expected: bool) -> Option<String> {
    let program = at.program;
    let mut given = Vec::new();
    if !named.defines {
        if let Some(call) = query::call_at(program, at.sources, at.file, named.pos) {
            given = call.instance.clone();
        } else if let Some(ty) = matched(at, named, decl) {
            let (of, args) = program.types.as_named(ty)?;
            let params = program.type_decl(of)?.params.iter().copied();
            given = params.zip(args.iter().copied()).collect();
            // A pattern in a generic function shows the variant as declared.
            let is_open = |x: TypeId| matches!(program.types.kind(x), TypeKind::Param(_));
            if given.iter().any(|x| is_open(x.1)) {
                given.clear();
            }
        }
    }
    variant_text(at, decl, &given, is_expected)
}

/// The type of the value that a pattern with the variant `decl` at a place is
/// matched with.
fn matched(at: At, named: Named, decl: DeclId) -> Option<TypeId> {
    let path = query::nodes_at(&at.sources[at.file], named.pos);
    path.iter().rev().find_map(|x| {
        let of = at.program.elaboration.patterns.get(&(at.file, x.head.id))?;
        (of.variant == Some(decl)).then_some(of.ty)
    })
}

/// The hover of the variant `decl`, with what `given` has for the type
/// parameters of its enum. `is_expected` is of one whose enum the place says.
fn variant_text(
    at: At,
    decl: DeclId,
    given: &crate::types::Instance,
    is_expected: bool,
) -> Option<String> {
    let program = at.program;
    let path = declaration(program, at.sources, decl)?;
    let of = path.iter().rev().find_map(|x| cast::<EnumDef>(x.shape))?;
    let own = variant(of, program.text(program.decls[decl].name))?;
    let is_given = !given.is_empty();
    let values = Values {
        given,
        ..Values::new(program)
    };
    let Meaning::Variant(meaning) = program.meaning(decl) else {
        return None;
    };
    let mut out = format!("{}.{}", of.name, own.kind.name);
    match meaning.data {
        Some(data) if is_given && own.kind.data_type_expr.is_some() => {
            let data = values.text(data);
            let is_tuple = signature::is_tuple(&data) && meaning.written_as_parts;
            out.push_str(&match is_tuple {
                true => data,
                false => format!("({data})"),
            });
        }
        _ => out.push_str(&signature::payload(&own.kind)),
    }
    let has_data = matches!(
        own.kind.kind,
        VariantKind::Positional | VariantKind::Embedded
    );
    if is_given && has_data {
        let ty = program
            .types
            .as_func(meaning.ty)
            .map_or(meaning.ty, |x| x.ret);
        out.push_str(&format!(" -> {}", values.text(ty)));
    }
    let mut out = fence(&out);
    if is_expected {
        add(&mut out, &format!("*`{}` from the expected type*", of.name));
    }
    let doc = if own.kind.doc.is_empty() {
        &of.doc
    } else {
        &own.kind.doc
    };
    add(&mut out, doc);
    Some(out)
}

fn once(at: At, decl: DeclId) -> Option<String> {
    if let Some(line) = once_line(at, decl) {
        return Some(with_docs(at, decl, line));
    }
    let path = declaration(at.program, at.sources, decl)?;
    modules::embed(at, decl, path.last()?.shape)
}

/// A `once` with its type and, when it is a literal, its value. None for an
/// `embed`.
fn once_line(at: At, decl: DeclId) -> Option<String> {
    let program = at.program;
    let path = declaration(program, at.sources, decl)?;
    let shape = path.last()?.shape;
    let name = program.text(program.decls[decl].name);
    if let Some(noun) = cast::<KeywordDecl>(shape) {
        return Some(fence(&format!("{} {name}: Noun", noun.keyword)));
    }
    let of = cast::<OnceBinding>(shape)?;
    let ty = match program.meaning(decl) {
        Meaning::Once(ty) => Some(*ty),
        _ => None,
    };
    let mut text = format!("once {name}");
    match (ty, &of.type_annotation) {
        (Some(ty), _) => text.push_str(&format!(": {}", Values::new(program).text(ty))),
        (None, Some(ty)) => text.push_str(&format!(": {}", spelled(ty))),
        (None, None) => {}
    }
    if let Some(value) = constant(&of.value) {
        text.push_str(&format!(" = {value}"));
    }
    if let Some(fields) = ty.and_then(|x| struct_of(program, x)) {
        text.push_str(&format!("\n\n{fields}"));
    }
    Some(fence(&text))
}

/// The value of a `once` that is a literal, or an operation on literals.
pub(crate) fn constant(of: &Node) -> Option<String> {
    Some(match &of.kind {
        NodeKind::IntLit(x) => x.value.to_string(),
        NodeKind::FloatLit(x) => float(x.value),
        NodeKind::DecimalLit(x) => x.lexeme.to_string(),
        NodeKind::PercentLit(x) => x.lexeme.to_string(),
        NodeKind::CodepointLit(x) => format!("'{}'", x.lexeme),
        NodeKind::StringLit(x) => format!("{:?}", x.value),
        NodeKind::Binary(x) => {
            format!("{} {} {}", constant(&x.left)?, x.op.0, constant(&x.right)?)
        }
        _ => return None,
    })
}

/// A Float in digits, and with an exponent when it is far from 1.
fn float(of: f64) -> String {
    let text = format!("{of:e}");
    let parts = text.split_once('e');
    let parts = parts.and_then(|x| Some((x.0, x.1.parse::<i32>().ok()?)));
    match parts {
        Some((digits, by)) if !(-4..6.max(digits.len() as i32 - 1)).contains(&by) => {
            let sign = if by < 0 { '-' } else { '+' };
            format!("{digits}e{sign}{:02}", by.abs())
        }
        _ => of.to_string(),
    }
}

/// The fields of the struct `ty`, unless it hides them.
fn struct_of(program: &Program, ty: TypeId) -> Option<String> {
    let (decl, args) = program.types.as_named(ty)?;
    let of = program.type_decl(decl)?;
    let Shape::Struct { fields, .. } = &of.shape else {
        return None;
    };
    if program.decls[decl].opaque {
        return None;
    }
    let given: Vec<_> = of
        .params
        .iter()
        .copied()
        .zip(args.iter().copied())
        .collect();
    let values = Values {
        given: &given,
        ..Values::new(program)
    };
    let mut out = format!("struct {}\n", program.display(ty));
    for field in fields {
        let name = program.text(field.name);
        out.push_str(&format!("    {name}: {}\n", values.text(field.ty)));
    }
    Some(out + "end")
}

/// A parameter or a binding, with its type.
fn local(at: At, named: Named, id: LocalId) -> String {
    let program = at.program;
    let of = program.locals[id];
    let source = &at.sources[of.file];
    let name = program.text(of.name);
    let is_param = of.kind == LocalKind::Param;
    let written = is_param
        .then(|| record_at::<Param>(source, of.pos, |x| x.pos == of.pos && &*x.name == name))
        .flatten();
    let receiver = receiver(at, id);
    let values = Values {
        receiver: receiver.as_deref(),
        ..Values::new(program)
    };
    let narrowed = named.ty.filter(|x| Some(*x) != of.ty);
    let ty = narrowed.or(of.ty);
    let around = written.filter(|_| narrowed.is_none());
    let declared = around.and_then(|(around, param)| {
        let function = Function::of(around.shape)?;
        Some((function, param.type_annotation.as_deref()?))
    });
    let shown = match (declared, ty) {
        (Some((_, written)), _) if !crate::types::has_self(written) => Some(spelled(written)),
        (Some((_, written)), _) if crate::types::is_self(written) && receiver.is_some() => {
            receiver.clone()
        }
        (_, Some(ty)) => Some(lambda(source, of.pos, &values, ty).unwrap_or(values.text(ty))),
        (_, None) => None,
    };
    let mut text = match shown {
        Some(shown) => format!("{name}: {shown}"),
        None => name.to_string(),
    };
    if ty.is_some_and(|x| program.types.has_params(x)) {
        let around = around.and_then(|x| Function::of(x.0.shape));
        if let Some(of) = around.filter(|x| !x.is_member && !x.type_params.is_empty()) {
            text.push_str(&format!("\n\n{}", signature::plain(program, of)));
        }
    }
    if let Some(fields) = ty.and_then(|x| struct_of(program, x)) {
        text.push_str(&format!("\n\n{fields}"));
    }
    fence(&text)
}

/// The type `ty` of a name bound to a lambda, with the names of the lambda's
/// parameters.
fn lambda(
    source: &nomi_check::source::Source,
    pos: nomi_syntax::token::Pos,
    values: &Values,
    ty: TypeId,
) -> Option<String> {
    let lambda = bound_lambda(source, pos)?;
    let of = values.program.types.as_func(ty)?;
    if of.params.len() != lambda.params.len() {
        return None;
    }
    let params = of.params.iter().zip(&lambda.params);
    let params = params.map(|(ty, param)| match param.name.is_empty() {
        true => values.text(*ty),
        false => format!("{}: {}", param.name, values.text(*ty)),
    });
    let params: Vec<String> = params.collect();
    Some(format!(
        "({}) -> {}",
        params.join(", "),
        values.text(of.ret)
    ))
}

/// The name of the type whose function a local is in.
fn receiver(at: At, id: LocalId) -> Option<String> {
    let program = at.program;
    let of = program.locals[id];
    let path = query::nodes_at(&at.sources[of.file], of.pos);
    let ids: Vec<_> = path.iter().map(|x| x.head.id).collect();
    let mut decls = program.decls.iter().filter(|x| x.1.file == of.file);
    let decl =
        decls.find(|x| x.1.holder.is_some() && x.1.node.is_some_and(|x| ids.contains(&x)))?;
    signature::owner(program, decl.0).map(str::to_string)
}

/// A field with its type, where another file declares it, and its doc.
fn field(at: At, named: Named) -> Option<String> {
    let Means::Field { file, name, pos } = named.means else {
        return None;
    };
    let program = at.program;
    let ty = named.ty.or_else(|| declared_field(program, named.means));
    let ty = ty.filter(|x| !matches!(program.types.kind(*x), TypeKind::Unknown));
    let name = program.text(name);
    let mut out = fence(&match ty {
        Some(ty) => format!("{name}: {}", Values::new(program).text(ty)),
        None => name.to_string(),
    });
    let path = query::nodes_at(&at.sources[at.file], named.pos);
    let app = path.iter().rev().find_map(|x| {
        let read = program.elaboration.app_reads.get(&(at.file, x.head.id))?;
        _ = read;
        let access = cast::<FieldAccess>(x.shape)?;
        (access.field.head.pos == named.pos).then_some(access)
    });
    if let Some(app) = app {
        if let NodeKind::TypeIdent(x) = &app.object.kind {
            add(&mut out, &format!("*app field of* `{}`", x.name));
        }
    }
    if let Some(of) = field_at(&at.sources[file], pos) {
        add(&mut out, &of.doc);
    }
    // A field of another package's struct is found by the struct's name.
    let is_near = declared_field(program, named.means).is_none()
        || at.sources[file].package == at.sources[at.file].package;
    if app.is_none() && is_near && file != at.file {
        let source = &at.sources[file];
        add(
            &mut out,
            &format!("*declared at* `{}:{}`", source.file_name(), pos.line),
        );
    }
    Some(out)
}

/// The type that a field is declared with.
fn declared_field(program: &Program, of: Means) -> Option<TypeId> {
    let Means::Field { file, pos, .. } = of else {
        return None;
    };
    let decls = program.decls.iter().filter(|x| x.1.file == file);
    let mut fields = decls.flat_map(|(id, _)| match program.meaning(id) {
        Meaning::Variant(x) => &x.fields[..],
        Meaning::Type(x) => match &x.shape {
            Shape::Struct { fields, .. } => &fields[..],
            _ => &[],
        },
        _ => &[],
    });
    fields.find(|x| x.pos == pos).map(|x| x.ty)
}
