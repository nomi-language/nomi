//! How a declaration is spelled: the text a hover, a signature's help and a
//! completion show for it.

use nomi_check::arena::{DeclId, ParamId, TypeId};
use nomi_check::print::spelled;
use nomi_check::program::{Meaning, Program};
use nomi_check::source::Sources;
use nomi_format::render_node;
use nomi_syntax::ast::{
    EnumDef, EnumVariant, ExternType, InterfaceDef, Node, NodeKind, Param, StructDef, StructField,
    Syntax, TypeAlias, TypeDef, TypeExpr, TypeParam, VariantKind, WhereConstraint,
};
use nomi_syntax::shape::{cast, Shape, View};

use crate::tree::{declaration, Function};
use crate::types::{has_self, is_self, spelled_with, Instance, Values};

/// A function as one line, with the text of each parameter in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    pub label: String,
    pub parameters: Vec<String>,
    /// Its `where` clauses, from the space before them, or nothing.
    pub clauses: String,
}

impl Signature {
    /// The whole signature on one line.
    pub fn text(&self) -> String {
        format!("{}{}", self.label, self.clauses)
    }
}

/// What a signature is written for.
#[derive(Clone, Copy)]
pub enum For<'a> {
    /// The declaration as it is written. An impl's `self` is the type that
    /// this names, when it is given.
    Declared(Option<&'a str>),
    /// The function of an impl that a call through its interface runs, for a
    /// value of the type with this text.
    Receiver(&'a str),
    /// One call, which gives every type parameter a type. `receiver` is the
    /// name of the type that the function was reached through.
    Call {
        given: &'a Instance,
        receiver: Option<&'a str>,
    },
}

/// What the function `decl` is called with and answers. None for a
/// declaration that is no function.
pub fn function(program: &Program, sources: &Sources, decl: DeclId, of: For) -> Option<Signature> {
    let path = declaration(program, sources, decl)?;
    let written = Function::of(path.last()?.shape)?;
    let ty = match program.meaning(decl) {
        Meaning::Function(x) => program.types.as_func(x.ty),
        _ => None,
    };
    let takes = |i: usize| ty.and_then(|x| x.params.get(i).copied());
    let returns = ty.map(|x| x.ret);
    let is_member = written.is_member;
    Some(match of {
        For::Declared(receiver) => {
            let values = Values {
                receiver,
                ..Values::new(program)
            };
            let text = |written: &TypeExpr, ty: Option<TypeId>| match receiver {
                _ if is_member || !has_self(written) => spelled(written),
                Some(receiver) if is_self(written) => receiver.to_string(),
                _ => ty.map_or_else(|| spelled(written), |x| values.text(x)),
            };
            declared(program, written, &takes, returns, &text)
        }
        For::Receiver(receiver) => {
            let to_self = |name: &str| (name == "self").then(|| receiver.to_string());
            let text = |written: &TypeExpr, _: Option<TypeId>| spelled_with(written, &to_self);
            declared(program, written, &takes, returns, &text)
        }
        For::Call { given, receiver } => {
            let member = program.member(decl);
            let member_takes = |i: usize| member.and_then(|x| x.params.get(i).copied());
            let takes = |i: usize| takes(i).or_else(|| member_takes(i));
            let returns = returns.or_else(|| member?.ret);
            called(program, written, &takes, returns, given, receiver)
        }
    })
}

type Takes<'a> = &'a dyn Fn(usize) -> Option<TypeId>;

fn declared(
    program: &Program,
    of: Function,
    takes: Takes,
    returns: Option<TypeId>,
    text: &dyn Fn(&TypeExpr, Option<TypeId>) -> String,
) -> Signature {
    let mut parameters = Vec::new();
    let mut shown = Vec::new();
    for (i, param) in of.params.iter().enumerate() {
        let ty = match &param.type_annotation {
            Some(written) => Some(text(written, takes(i))),
            // `limit = 10` has the type of its default.
            None if param.default.is_some() && param.destructure.is_none() => {
                takes(i).map(|x| program.display(x))
            }
            None => None,
        };
        let parameter = parameter(param, ty.as_deref());
        shown.push(match of.is_member {
            true => parameter.clone(),
            false => format!("{parameter}{}", default(param.default.as_deref())),
        });
        parameters.push(parameter);
    }
    let mut label = String::new();
    if of.export {
        label.push_str("export ");
    }
    label.push_str(&format!(
        "fn {}{}({})",
        of.name,
        type_params(of.type_params),
        shown.join(", ")
    ));
    match of.ret {
        Some(ret) => label.push_str(&format!(" -> {}", text(ret, returns))),
        None if returns.is_some() => label.push_str(&format!(" -> {}", of.answers)),
        None => {}
    }
    let mut clauses = String::new();
    if of.wheres.is_empty() || !of.is_member {
        clauses.push_str(&bounds(of.type_params));
    }
    clauses.push_str(&wheres(of.wheres));
    Signature {
        label,
        parameters,
        clauses,
    }
}

fn called(
    program: &Program,
    of: Function,
    takes: Takes,
    returns: Option<TypeId>,
    given: &Instance,
    receiver: Option<&str>,
) -> Signature {
    let values = Values {
        given,
        ..Values::new(program)
    };
    let to_self = |name: &str| receiver.filter(|_| name == "self").map(str::to_string);
    let text = |written: Option<&TypeExpr>, ty: TypeId| match written {
        Some(written) if receiver.is_some() && has_self(written) => spelled_with(written, &to_self),
        _ => values.text(ty),
    };
    let mut parameters = Vec::new();
    let mut shown = Vec::new();
    for (i, param) in of.params.iter().enumerate() {
        let Some(ty) = takes(i) else { break };
        let ty = text(param.type_annotation.as_deref(), ty);
        // An interface's parameters are shown by their types.
        let parameter = match of.is_member {
            true => ty,
            false => format!("{}: {ty}", param_name(param)),
        };
        shown.push(match of.is_member {
            true => parameter.clone(),
            false => format!("{parameter}{}", default(param.default.as_deref())),
        });
        parameters.push(parameter);
    }
    let export = if of.export { "export " } else { "" };
    let mut label = format!("{export}fn {}({})", of.name, shown.join(", "));
    if let Some(ret) = returns {
        label.push_str(&format!(" -> {}", text(of.ret, ret)));
    }
    let mut clauses = String::new();
    if !of.is_member {
        let to_type = |name: &str| {
            let param = given.iter().find(|x| {
                let param = &program.types.params[x.0];
                program.text(param.name) == name
            })?;
            let is_own = of.type_params.iter().any(|x| &*x.name == name);
            is_own.then(|| Values::new(program).text(param.1))
        };
        clauses.push_str(&wheres_with(of.wheres, &to_type));
    }
    Signature {
        label,
        parameters,
        clauses,
    }
}

/// What the parameters of the function `decl` are called, in order. One that
/// takes its argument apart is "".
pub fn names<'a>(program: &Program, sources: &'a Sources, decl: DeclId) -> Vec<&'a str> {
    let path = declaration(program, sources, decl).unwrap_or_default();
    let own = path.last().and_then(|x| Function::of(x.shape));
    let params = own.map_or(&[][..], |x| x.params);
    params.iter().map(|x| &*x.name).collect()
}

/// The signature of a function as it is written, for one that no check has
/// read.
pub fn written(of: &Function) -> String {
    let one = |x: &Param| {
        let ty = x.type_annotation.as_deref().map(spelled);
        parameter(x, ty.as_deref()) + &default(x.default.as_deref())
    };
    let params: Vec<String> = of.params.iter().map(one).collect();
    let ret = match of.ret {
        Some(ret) => format!(" -> {}", spelled(ret)),
        None if of.answers.is_empty() => String::new(),
        None => format!(" -> {}", of.answers),
    };
    format!(
        "fn {}{}({}){ret}{}{}",
        of.name,
        type_params(of.type_params),
        params.join(", "),
        bounds(of.type_params),
        wheres(of.wheres)
    )
}

/// A parameter as it is written, with its type.
pub fn parameter(param: &Param, ty: Option<&str>) -> String {
    match ty {
        Some(ty) if param.type_only => ty.to_string(),
        Some(ty) => format!("{}: {ty}", param_name(param)),
        None => param_name(param),
    }
}

/// The name of a parameter, or what is written for one: the pattern that
/// takes it apart, or its type.
pub fn param_name(param: &Param) -> String {
    match (&param.destructure, &param.type_annotation) {
        (Some(pattern), _) => self::pattern(pattern),
        (None, Some(ty)) if param.type_only => spelled(ty),
        _ => param.name.to_string(),
    }
}

/// A pattern that takes a parameter apart, on one line.
pub fn pattern(of: &Node) -> String {
    match &of.kind {
        NodeKind::IdentPattern(x) => x.name.to_string(),
        NodeKind::WildcardPattern(_) => "_".to_string(),
        NodeKind::AsPattern(x) => format!("{} as {}", pattern(&x.pattern), x.name),
        NodeKind::OrPattern(x) => {
            let alternative = |x: &Node| match &x.kind {
                NodeKind::AsPattern(_) => format!("({})", pattern(x)),
                _ => pattern(x),
            };
            let all: Vec<String> = x.alternatives.iter().map(alternative).collect();
            all.join(" or ")
        }
        NodeKind::EnumPattern(x) => {
            let variant = spelled(&x.variant);
            match &x.payload {
                Some(payload) => format!("{variant}({})", pattern(payload)),
                None if !x.binding.is_empty() => format!("{variant}({})", x.binding),
                None => variant,
            }
        }
        NodeKind::StructPattern(x) => {
            let fields = x.fields.iter().map(|x| match &x.pattern {
                Some(of) => format!("{}: {}", x.name, pattern(of)),
                None if !x.binding.is_empty() && x.binding != x.name => {
                    format!("{}: {}", x.name, x.binding)
                }
                None => format!("{}:", x.name),
            });
            let rest = x.rest.then(|| "..".to_string());
            let fields: Vec<String> = fields.chain(rest).collect();
            let name = x.type_name.as_ref().map_or(String::new(), |x| spelled(x));
            format!("{name}{{{}}}", fields.join(", "))
        }
        NodeKind::TuplePattern(x) => {
            let parts: Vec<String> = x.patterns.iter().map(pattern).collect();
            match x.flat {
                true => parts.join(", "),
                false => format!("({})", parts.join(", ")),
            }
        }
        NodeKind::ErrorNode(_) => String::new(),
        _ => render_node(of),
    }
}

/// ` = 10`, or nothing.
pub fn default(of: Option<&Node>) -> String {
    match of {
        None => String::new(),
        // The formatter has no text for what the parser could not read.
        Some(x) if is_broken(View::Node(&x.head, x.kind.inner())) => " = …".to_string(),
        Some(x) => format!(" = {}", render_node(x)),
    }
}

fn is_broken(view: View) -> bool {
    let mut found = false;
    let mut fields = |shape: &dyn Shape| {
        found |= shape.name() == "ErrorNode";
        shape.fields(&mut |_, view| found |= is_broken(view));
    };
    match view {
        View::Node(_, shape) | View::Record(shape) => fields(shape),
        View::List(list) => list.each(&mut |view| found |= is_broken(view)),
        _ => {}
    }
    found
}

/// `<K, V = Int>`, or nothing.
pub fn type_params(of: &[TypeParam]) -> String {
    let one = |x: &TypeParam| match &x.default {
        Some(default) => format!("{} = {}", x.name, spelled(default)),
        None => x.name.to_string(),
    };
    let all: Vec<String> = of.iter().map(one).collect();
    match all.is_empty() {
        true => String::new(),
        false => format!("<{}>", all.join(", ")),
    }
}

/// The interfaces that the type parameter `of` has as its bounds, each once:
/// its own, and those that the `where` clauses of a function add.
pub(crate) fn bounds_of(
    program: &Program,
    of: ParamId,
    wheres: &[(ParamId, Box<[TypeId]>)],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let more = wheres.iter().filter(|x| x.0 == of).flat_map(|x| &x.1);
    for bound in program.types.params[of].bounds.iter().chain(more) {
        let text = program.display(*bound);
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// The bounds that type parameters have beside their names, as a clause.
fn bounds(of: &[TypeParam]) -> String {
    let bound = of.iter().filter(|x| !x.bounds.is_empty());
    let all: Vec<String> = bound
        .map(|x| format!("{}: {}", x.name, joined(&x.bounds)))
        .collect();
    clause(&all)
}

pub fn joined(bounds: &[TypeExpr]) -> String {
    let all: Vec<String> = bounds.iter().map(spelled).collect();
    all.join(" and ")
}

pub fn wheres(of: &[WhereConstraint]) -> String {
    wheres_with(of, &|_| None)
}

fn wheres_with(of: &[WhereConstraint], given: &dyn Fn(&str) -> Option<String>) -> String {
    let one = |x: &WhereConstraint| {
        let name = given(&x.name).unwrap_or_else(|| x.name.to_string());
        let bounds: Vec<String> = x.bounds.iter().map(|x| spelled_with(x, given)).collect();
        format!("{name}: {}", bounds.join(" and "))
    };
    let all: Vec<String> = of.iter().map(one).collect();
    clause(&all)
}

/// ` where A, B`, or nothing.
pub(crate) fn clause(all: &[String]) -> String {
    match all.is_empty() {
        true => String::new(),
        false => format!(" where {}", all.join(", ")),
    }
}

/// A field as its declaration writes it: `limit: Int = 10`.
fn field(of: &Syntax<StructField>) -> String {
    let of = &of.kind;
    let ty = of.type_annotation.as_ref();
    let ty = ty.map_or(String::new(), |x| format!(": {}", spelled(x)));
    format!("{}{ty}{}", of.name, default(of.default.as_deref()))
}

/// The declaration of a type as a hover shows it, without its functions. An
/// opaque one is its first line alone. None for a node that declares no type.
/// `rule` is the text of its rule.
pub fn type_of(shape: &dyn Shape, rule: Option<&str>) -> Option<String> {
    let head = |keyword: &str, name: &str, params: &[TypeParam], of: &[WhereConstraint]| {
        format!("{keyword} {name}{}{}", type_params(params), wheres(of))
    };
    if let Some(x) = cast::<StructDef>(shape) {
        let head = head("struct", &x.name, &x.type_params, &x.where_clauses);
        if x.opaque {
            return Some(head);
        }
        let mut out = head + "\n";
        for x in &x.fields {
            out.push_str(&format!("    {}\n", field(x)));
        }
        if let Some(rule) = rule {
            out.push_str(&format!("\n    when {rule}\n"));
        }
        return Some(out + "end");
    }
    if let Some(x) = cast::<EnumDef>(shape) {
        let head = head("enum", &x.name, &x.type_params, &x.where_clauses);
        if x.opaque {
            return Some(head);
        }
        let variants = x
            .variants
            .iter()
            .map(|x| format!("    {}\n", line(&x.kind)));
        return Some(format!("{head}\n{}end", variants.collect::<String>()));
    }
    if let Some(x) = cast::<InterfaceDef>(shape) {
        let head = head("interface", &x.name, &x.type_params, &x.where_clauses);
        let members = x.methods.iter().map(|x| {
            let x = &x.kind;
            let params = x.params.iter().map(|x| match &x.type_annotation {
                Some(ty) => format!("{}: {}", x.name, spelled(ty)),
                None => x.name.to_string(),
            });
            let params: Vec<String> = params.collect();
            let ret = x.return_type_expr.as_ref();
            let ret = ret.map_or(String::new(), |x| format!(" -> {}", spelled(x)));
            format!("    fn {}({}){ret}\n", x.name, params.join(", "))
        });
        return Some(format!("{head}\n{}end", members.collect::<String>()));
    }
    if let Some(x) = cast::<TypeDef>(shape) {
        let keyword = if x.subtype { "subtype" } else { "type" };
        let mut out = format!("{keyword} {}{}", x.name, type_params(&x.type_params));
        if let Some(inner) = &x.inner_type_expr {
            out.push_str(&format!(" {}", spelled(inner)));
        }
        for parent in &x.more_parents {
            out.push_str(&format!(" and {}", spelled(parent)));
        }
        out.push_str(&wheres(&x.where_clauses));
        out.push_str(&match rule {
            Some(rule) => format!("\n    when {rule}\nend"),
            None => " end".to_string(),
        });
        return Some(out);
    }
    if let Some(x) = cast::<TypeAlias>(shape) {
        let of = match &x.target_type_expr {
            Some(target) if x.bounds.is_empty() => spelled(target),
            _ => joined(&x.bounds),
        };
        return Some(format!("typealias {} {of}", x.name));
    }
    let x = cast::<ExternType>(shape)?;
    Some(head("type", &x.name, &x.type_params, &x.where_clauses))
}

/// A variant as a line of its enum's declaration.
fn line(of: &EnumVariant) -> String {
    match of.kind {
        VariantKind::Embedded => {
            let ty = of.embedded_type_expr.as_ref();
            let ty = ty.map_or_else(|| of.name.to_string(), |x| spelled(x));
            format!("embeds {ty}")
        }
        VariantKind::Positional => {
            let data = of.data_type_expr.as_ref();
            let data = data.map_or(String::new(), |x| format!(" {}", spelled(x)));
            format!("{}{data}", of.name)
        }
        VariantKind::Struct => format!("{}{}", of.name, payload(of)),
        VariantKind::Bare => of.name.to_string(),
    }
}

/// What a variant holds, as it is written after its name: `(Int)`,
/// ` { depth: Int }` or nothing.
pub fn payload(of: &EnumVariant) -> String {
    match of.kind {
        VariantKind::Positional => {
            let Some(data) = &of.data_type_expr else {
                return String::new();
            };
            let data = spelled(data);
            match is_tuple(&data) {
                true => data,
                false => format!("({data})"),
            }
        }
        VariantKind::Struct => {
            let fields: Vec<String> = of.fields.iter().map(field).collect();
            format!(" {{ {} }}", fields.join(", "))
        }
        VariantKind::Embedded => {
            let ty = of.embedded_type_expr.as_ref();
            ty.map_or(String::new(), |x| format!("({})", spelled(x)))
        }
        VariantKind::Bare => String::new(),
    }
}

/// Whether the text of a type is all in one pair of parentheses.
pub fn is_tuple(text: &str) -> bool {
    let mut depth = 0;
    let mut closes = |(_, x): &(usize, char)| {
        match x {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth == 0
    };
    let end = text.char_indices().find(|x| closes(x));
    text.starts_with('(') && end.is_some_and(|x| x.0 + 1 == text.len())
}

/// How the declaration `decl` is spelled in one text: a function's line, or a
/// type's declaration. None for what no text declares.
pub fn spelling(program: &Program, sources: &Sources, decl: DeclId) -> Option<String> {
    if let Some(x) = function(program, sources, decl, For::Declared(owner(program, decl))) {
        return Some(x.text());
    }
    let path = declaration(program, sources, decl)?;
    type_of(path.last()?.shape, rule(program, decl))
}

/// The rule of the type `decl`, as it is written.
pub fn rule(program: &Program, decl: DeclId) -> Option<&str> {
    program.rules.get(&decl).map(|x| &**x)
}

/// The type whose declaration or impl has the function `decl`.
pub fn owner(program: &Program, decl: DeclId) -> Option<&str> {
    let of = &program.decls[decl];
    let block = of.holder.map(|x| &program.impls[x]);
    let owner = block.and_then(|x| x.receiver)?;
    Some(program.text(program.decls[owner].name))
}

/// A function as it is written, with nothing that the checker says of it.
pub(crate) fn plain(program: &Program, of: Function) -> String {
    let text = |written: &TypeExpr, _: Option<TypeId>| spelled(written);
    let of = Function {
        export: false,
        wheres: &[],
        ..of
    };
    declared(program, of, &|_| None, None, &text).text()
}
