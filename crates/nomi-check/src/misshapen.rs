//! What an expression or a pattern may not be written as.

use crate::advice::{after_name, how_built, literal_of};
use crate::arena::TypeId;
use crate::diagnostic::joined;
use crate::misfit::with_article;
use crate::names::Name;
use crate::program::Program;

/// What the name before a bracket or brace literal is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Headed {
    /// A variant that holds this, where something says what.
    Variant(Option<TypeId>),
    /// A `type` over this.
    Over(TypeId),
    /// A subtype of these.
    Subtype(Vec<TypeId>),
    /// Any other type.
    Other,
}

/// Why a name that is of a type stands before no bracket and no brace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Nameless {
    /// An alias of this, a type that has no name of its own.
    Alias(TypeId),
    /// An alias of `target` that takes type arguments.
    Generic {
        params: Vec<Name>,
        target: TypeId,
    },
    Param,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misshapen {
    /// `x |> fn v -> …`, with the names before the arrow.
    LambdaStage {
        params: Vec<Box<str>>,
    },
    /// A lambda after `then` or `tap` that takes `takes` values.
    StageTakesOne {
        keyword: &'static str,
        takes: usize,
    },
    /// `tap count`, where that is no function.
    TapsNoFunction {
        name: Box<str>,
        ty: TypeId,
    },
    TapTakes {
        name: Box<str>,
        want: TypeId,
        have: TypeId,
    },
    TapsFunctionOf {
        name: Box<str>,
        takes: usize,
    },
    /// A lambda, or a function called `name`, that `tap` runs for a value.
    TapReturns {
        name: Option<Box<str>>,
        ty: TypeId,
    },
    /// `Id[1]` or `Id{"a" => 1}`, for a name whose type is no `what`.
    HeadOfOther {
        name: Box<str>,
        map: bool,
        of: Headed,
        /// The type that the name is, and what a subtype is one of in the end.
        ty: TypeId,
        base: TypeId,
    },
    /// `Row[1]` or `Row{x: 1}`, for a name that no literal has.
    NoLiteralName {
        name: Box<str>,
        why: Nameless,
    },
    /// `Set{"a"}`, with the set as it is written when it is on one line, and
    /// with the map when it holds a map's entries.
    InBraces {
        kind: &'static str,
        written: Box<str>,
        map: Option<Box<str>>,
    },
    /// `self(...)` in no default body, but one of the type `owner`.
    SelfOutsideDefault {
        owner: Option<Box<str>>,
    },
    SelfNeedsBound {
        function: Box<str>,
    },
    SelfTakesOne {
        inner: TypeId,
        got: usize,
    },
    SelfTakes {
        inner: TypeId,
        have: TypeId,
    },
    /// `self(p)` for a value of another type.
    SelfTakesApart {
        ty: TypeId,
    },
    /// `self.get(x)`, outside an interface's signatures.
    SelfAsQualifier,
    /// A field of an opaque type of another file, or an item of its tuple.
    OpaqueField {
        name: crate::names::Name,
        item: bool,
        whole: crate::names::Name,
        home: Box<str>,
    },
    /// `P.get`, for an alias `P`, with what it is another name of.
    ThroughAlias {
        written: Box<str>,
        target: TypeId,
        owner: Box<str>,
        name: crate::names::Name,
    },
    /// `speak(dog)`, for a function of `interface`.
    BareDispatch {
        interface: crate::names::Name,
        name: crate::names::Name,
    },
    /// `dbg` alone, where nothing is piped to it.
    DbgOfNothing,
    /// `assert` or `refute`, as `keyword` says, with nothing after it.
    AssertsNothing {
        keyword: &'static str,
    },
    /// An assertion that is an operand of `op`.
    AssertionOperand {
        keyword: &'static str,
        op: &'static str,
    },
    /// An assertion whose value something else takes: the assertion that
    /// begins with `within`, where it is the subject of one.
    AssertionValue {
        keyword: &'static str,
        within: Option<&'static str>,
    },
    /// `continue 1`
    ContinueValue,
    /// `x |> assert`
    AssertionStage {
        keyword: &'static str,
    },
    ScopeNotNamed,
    /// `{..}`
    ChangesNothing,
    /// `{..base}` or `[..base]`, with the name of the base when it has one.
    SpreadAlone {
        what: &'static str,
        base: Option<Box<str>>,
    },
    /// `Shape.Items[..xs, 3]`: a spread under the name of a variant.
    SpreadInVariant {
        name: Box<str>,
        map: bool,
    },
    /// `..path` in the new value of `field`, which holds that already.
    HeldAlready {
        path: Box<str>,
        field: Name,
    },
    /// An update of what a key may not hold, whose `fields` it does not give.
    NothingToStartFrom {
        owner: Box<str>,
        fields: Vec<Box<str>>,
    },
    /// `old` for a key the map may not have.
    NoOld {
        ty: TypeId,
    },
    /// `old` in a new value, where a binding has that name too.
    TwoOlds,
    /// A new value that is `old` alone.
    KeepsOld,
    /// `..old` in a new value.
    SpreadsOld,
    /// `List[1]`, with the literal without its name when it is on one line.
    NamedLiteral {
        kind: &'static str,
        name: Box<str>,
        bare: Option<Box<str>>,
    },
    /// `Point{1, 2}`, of a struct with `fields`.
    Positional {
        name: Box<str>,
        fields: Option<Positional>,
    },
    /// A struct literal of a variant that has a payload.
    BracesOnPayload {
        label: Box<str>,
    },
    RestPattern {
        kind: &'static str,
    },
    SetRestFirst,
    SetElement(SetElement),
    /// `n as whole`
    TwoNames {
        first: Box<str>,
        name: Box<str>,
        both_as: bool,
    },
    WildcardAs {
        name: Box<str>,
    },
    /// `pair.third`, of a tuple `of` two.
    PastTheLast {
        name: Name,
        of: TypeId,
        count: usize,
        last: &'static str,
    },
    /// `x |> (dbg 1)`
    GroupedDbg,
    /// `fn f(None)`, whose `None` is a variant that may stand alone, or of
    /// `owner` one that may not. `is_type` is whether a type has the name too.
    ParamIsVariant {
        name: Box<str>,
        owner: Option<Box<str>>,
        is_type: bool,
    },
}

/// The values of a struct literal that are written without names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Positional {
    /// The struct's fields, and whether each has a default.
    pub fields: Vec<(Box<str>, bool)>,
    /// The values as written, where there is one for each field that needs it
    /// and none is named.
    pub fit: Option<Vec<Box<str>>>,
    pub given: usize,
    pub unnamed: usize,
}

/// What stands for an element of a set's pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetElement {
    Wildcard,
    Name(Box<str>),
    Other,
}

fn plural(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

impl Positional {
    /// The literal with a name before each value.
    fn named(&self, name: &str) -> Option<String> {
        let parts = self.fit.as_ref()?.iter().zip(&self.fields);
        let parts: Vec<String> = parts
            .map(|(value, x)| format!("{}: {value}", x.0))
            .collect();
        Some(format!("{name}{{{}}}", parts.join(", ")))
    }
}

impl Misshapen {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Misshapen::LambdaStage { .. } => "lambda-pipe-stage",
            Misshapen::ScopeNotNamed => "concurrent-needs-scope",
            Misshapen::HeldAlready { .. } => "redundant-nested-spread",
            Misshapen::NamedLiteral { .. } => "named-collection-literal",
            Misshapen::TwoOlds => "old-binding",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let shown = |ty: &TypeId| program.display(*ty);
        match self {
            Misshapen::LambdaStage { params } => {
                let params = match params.is_empty() {
                    true => String::new(),
                    false => format!("{} ", params.join(", ")),
                };
                format!("a lambda is not a pipe stage: write `then fn {params}-> ...`")
            }
            Misshapen::StageTakesOne { keyword, takes } => format!(
                "a `{keyword}` lambda takes one parameter, the piped value; this one takes {takes}"
            ),
            Misshapen::TapsNoFunction { name, ty } => format!(
                "`tap` takes a function, but `{name}` is {}",
                with_article(&shown(ty))
            ),
            Misshapen::TapTakes { name, want, have } => {
                let (want, have) = program.display_both(*want, *have);
                let (want, have) = (with_article(&want), with_article(&have));
                format!("`{name}` takes {want}, but the pipe passes {have}")
            }
            Misshapen::TapsFunctionOf { name, takes } => format!(
                "a `tap` function takes one parameter, the piped value; `{name}` takes {takes}"
            ),
            Misshapen::TapReturns { name: None, ty } => format!(
                "`tap` passes its input on unchanged, so its lambda must return Unit; got {}",
                shown(ty)
            ),
            Misshapen::TapReturns {
                name: Some(name),
                ty,
            } => format!(
                "`tap` passes its input on unchanged, so its function must return Unit; \
                 `{name}` returns {}",
                shown(ty)
            ),
            Misshapen::HeadOfOther { name, map, of, .. } => {
                let (kinds, form) = match map {
                    true => ("map", "{key => value}"),
                    false => ("list, vector or set", "[...]"),
                };
                match (of, map) {
                    (Headed::Variant(None), _) => format!(
                        "nothing here says that the variant {name} holds a {kinds}, which \
                         `{name}{form}` requires"
                    ),
                    (Headed::Variant(Some(payload)), _) => format!(
                        "variant {name} holds {}, which is no {kinds}; `{name}{form}` requires a \
                         variant that holds one",
                        shown(payload)
                    ),
                    (Headed::Over(inner), _) => format!(
                        "{name} wraps {}, which is no {kinds}; `{name}{form}` requires a type \
                         over one",
                        shown(inner)
                    ),
                    (Headed::Subtype(parents), _) => {
                        let parents: Vec<String> = parents.iter().map(shown).collect();
                        format!(
                            "{name} is a subtype of {}, which is no {kinds}; `{name}{form}` \
                             requires a subtype of one",
                            parents.join(" and ")
                        )
                    }
                    (Headed::Other, true) => format!(
                        "{name} is not a type over a map; `{name}{form}` requires `type {name} \
                         Map<K, V>`"
                    ),
                    (Headed::Other, false) => format!(
                        "{name} is not a type over a list, vector or set; `{name}[...]` requires \
                         `type {name} List<T>`, `Vector<T>` or `Set<T>`"
                    ),
                }
            }
            Misshapen::NoLiteralName { name, why } => match why {
                Nameless::Alias(target) => format!(
                    "`{name}` is a typealias for {}, which is written with no name in front",
                    shown(target)
                ),
                Nameless::Generic { params, .. } => format!(
                    "`{name}` takes {} type argument{}, and a name before a bracket or a brace \
                     takes none",
                    params.len(),
                    plural(params.len())
                ),
                Nameless::Param => format!(
                    "`{name}` is a type parameter, which stands for a type that the caller \
                     picks, so nothing is written as one"
                ),
            },
            Misshapen::InBraces { kind, .. } => {
                format!("a {kind} is written in brackets, not in braces")
            }
            Misshapen::SelfOutsideDefault { .. } => {
                "`self(...)` only appears in an interface's default function".into()
            }
            Misshapen::SelfNeedsBound { .. } => {
                "`self(...)` needs `where self: Distinct<T>` on this function".into()
            }
            Misshapen::SelfTakesOne { inner, got } => {
                let inner = shown(inner);
                format!(
                    "`self` wraps {inner}, so self(...) takes one argument, {}; got {got}",
                    with_article(&inner)
                )
            }
            Misshapen::SelfTakes { inner, have } => {
                let (inner, have) = program.display_both(*inner, *have);
                format!(
                    "`self` wraps {inner}, so self(...) takes {}; got {have}",
                    with_article(&inner)
                )
            }
            Misshapen::SelfTakesApart { ty } => format!(
                "`self(...)` takes apart a value of type `self`, got {}",
                shown(ty)
            ),
            Misshapen::SelfAsQualifier => {
                "`self` is an interface type placeholder, not an expression qualifier; use a bare \
                 same-owner call or qualify with the concrete type"
                    .into()
            }
            Misshapen::OpaqueField {
                name,
                item,
                whole,
                home,
            } => {
                let what = match item {
                    true => "read item",
                    false => "access field",
                };
                format!(
                    "cannot {what} '{}' of opaque type '{}' outside {home} — use an exported \
                     accessor",
                    program.text(*name),
                    program.text(*whole)
                )
            }
            Misshapen::ThroughAlias {
                written,
                target,
                owner,
                name,
            } => format!(
                "`{written}` is a typealias for `{}`; call `{owner}.{}`",
                shown(target),
                program.text(*name)
            ),
            Misshapen::BareDispatch { interface, name } => {
                let (interface, name) = (program.text(*interface), program.text(*name));
                format!(
                    "bare-name dispatch is not supported: \"{name}\" is an interface function (of \
                     {interface}); qualify the call as {interface}.{name}(...) or Type.{name}(...)"
                )
            }
            Misshapen::DbgOfNothing => {
                "`dbg` requires an expression unless it is used as a pipe stage".into()
            }
            Misshapen::AssertsNothing { keyword } => {
                format!("`{keyword}` requires an expression")
            }
            Misshapen::AssertionOperand { keyword, op } => {
                format!("`{keyword}` cannot be an operand of `{op}`")
            }
            Misshapen::AssertionValue { keyword, .. } => format!(
                "`{keyword}` cannot be used as a value here: an assertion stands as its own \
                 statement or as a binding's value"
            ),
            Misshapen::ContinueValue => "continue takes no value; it goes to the next iteration \
                                         with the loop state or accumulator unchanged. To carry a \
                                         new value forward, make it the callback's result: write \
                                         it as the last expression, without continue (in \
                                         Iter.loop that result is the next state)"
                .into(),
            Misshapen::AssertionStage { keyword } => {
                format!("`{keyword}` must be placed at the head of the pipeline")
            }
            Misshapen::ScopeNotNamed => {
                "a concurrent block names its scope: `concurrent scope`".into()
            }
            Misshapen::ChangesNothing => "an update with nothing after `..` changes nothing; \
                                          leave this field or key out"
                .into(),
            Misshapen::SpreadAlone { what, base } => {
                let base = match base {
                    Some(name) => format!("`{name}`"),
                    None => "the value itself".into(),
                };
                format!("{what} is its base value; write {base}")
            }
            Misshapen::SpreadInVariant { name, map } => {
                let shown = if *map { "{...}" } else { "[...]" };
                format!(
                    "`{name}{shown}` takes no spread `..`: a named literal takes one only for a \
                     type over a list, vector, set or map"
                )
            }
            Misshapen::NothingToStartFrom { owner, fields } => {
                let quoted: Vec<String> = fields.iter().map(|x| format!("'{x}'")).collect();
                let what = match &quoted[..] {
                    [_, _, ..] => format!("fields {} have no default", joined(&quoted)),
                    _ => format!("field {} has no default", quoted.join("")),
                };
                format!("a missing key leaves `..` no {owner} to update, and {what}")
            }
            Misshapen::HeldAlready { path, field } => {
                let field = program.text(*field);
                format!("`..{path}` is the value `{field}` already holds here: write `..`")
            }
            Misshapen::NoOld { ty } => {
                format!("a missing key leaves `old` no {} to read", shown(ty))
            }
            Misshapen::TwoOlds => "`old` here could be the binding `old` or the value this field \
                                   holds; rename the binding"
                .into(),
            Misshapen::KeepsOld => "a field or key whose value is `old` keeps the value it holds; \
                                    leave it out"
                .into(),
            Misshapen::SpreadsOld => "`..old` is the value this field holds: write `..`".into(),
            Misshapen::NamedLiteral { kind, .. } => {
                format!("a {kind} literal has no name in front")
            }
            Misshapen::Positional { name, fields: None } => format!(
                "a struct literal names its fields; write each value as `field: value` in \
                 `{name}{{...}}`"
            ),
            Misshapen::Positional {
                name,
                fields: Some(of),
            } => {
                if let Some(named) = of.named(name) {
                    return format!("a struct literal names its fields; write `{named}`");
                }
                let (given, unnamed) = (of.given, of.unnamed);
                let gives = match given == unnamed {
                    true => format!("{given} value{} without names", plural(given)),
                    false => format!("{given} value{}, {unnamed} without a name", plural(given)),
                };
                let count = of.fields.len();
                format!(
                    "a struct literal names its fields; `{name}` has {count} field{}, and this \
                     literal gives {gives}",
                    plural(count)
                )
            }
            Misshapen::BracesOnPayload { label } => format!(
                "`{label}` is a variant with a payload, not a struct, so a struct literal \
                 cannot build it"
            ),
            Misshapen::RestPattern { kind } => {
                format!("the rest of a {kind} pattern is a name or nothing: `..rest` or `..`")
            }
            Misshapen::SetRestFirst => "set pattern `..` must be the last element".into(),
            Misshapen::SetElement(x) => {
                let what = match x {
                    SetElement::Wildcard => {
                        "`_` names no value; `..` matches the other elements".to_string()
                    }
                    SetElement::Name(x) => format!(
                        "`{x}` would bind a name; `..{x}` binds the other elements, and a guard \
                         tests a value in scope (`when Set.contains?(s, {x})`)"
                    ),
                    SetElement::Other => "write a number, string or codepoint".to_string(),
                };
                format!(
                    "an element of a set pattern is a constant the set contains, not a place to \
                     bind: {what}"
                )
            }
            Misshapen::TwoNames {
                first,
                name,
                both_as,
            } => {
                let first = match both_as {
                    true => format!("as {first}"),
                    false => first.to_string(),
                };
                format!("`{first} as {name}` binds the same value twice; use one name")
            }
            Misshapen::WildcardAs { name } => {
                format!("`_ as {name}` matches every value, as `{name}` does; write `{name}`")
            }
            Misshapen::PastTheLast {
                name,
                of,
                count,
                last,
            } => format!(
                "{} has {count} items, so it has no `{}`; its last is `{last}`",
                program.display(*of),
                program.text(*name)
            ),
            Misshapen::GroupedDbg => "a parenthesized `dbg expr` is not a pipe stage: it is the \
                                      value of `expr`, and the pipe has nothing to call"
                .into(),
            Misshapen::ParamIsVariant { name, .. } => format!("parameter '{name}' needs a name"),
        }
    }

    pub(crate) fn hints(&self, program: &Program) -> Vec<String> {
        let hint = match self {
            Misshapen::HeadOfOther {
                name,
                of: Headed::Variant(payload),
                ..
            } => {
                let form = payload.map_or("(...)", |x| after_name(program, x));
                format!("write `{name}{form}`")
            }
            Misshapen::HeadOfOther { ty, base, .. } => {
                return how_built(program, *ty, *base).into_iter().collect()
            }
            Misshapen::NoLiteralName { name, why } => {
                let (of, target) = match why {
                    Nameless::Alias(target) => (None, target),
                    Nameless::Generic { params, target } => (Some(params), target),
                    Nameless::Param => return Vec::new(),
                };
                let Some(written) = literal_of(program, *target) else {
                    return Vec::new();
                };
                match of {
                    None => format!("write `{written}`"),
                    Some(params) => {
                        let params: Vec<&str> = params.iter().map(|x| program.text(*x)).collect();
                        format!(
                            "`{name}<{}>` is a typealias for {}: write `{written}`",
                            params.join(", "),
                            program.display(*target)
                        )
                    }
                }
            }
            Misshapen::InBraces { written, map, .. } => match map {
                Some(map) => format!("write `{written}`, or `{map}` for a map"),
                None => format!("write `{written}`"),
            },
            Misshapen::SelfOutsideDefault { owner: Some(owner) } => {
                format!("write the type's name: `{owner}(...)`")
            }
            Misshapen::SelfNeedsBound { function } => format!(
                "with T the type every implementor wraps: `fn {function}(...) where self: \
                 Distinct<T>`"
            ),
            Misshapen::AssertionOperand { op: "not", .. } => "to check that a condition is false, \
                                                              write `refute condition` or \
                                                              `assert not condition`"
                .to_string(),
            Misshapen::AssertionOperand { keyword, .. } => format!(
                "write the assertion as its own statement, or bind its value first: `ok = \
                 {keyword} condition`"
            ),
            Misshapen::AssertionValue {
                keyword,
                within: Some(outer),
            } => format!(
                "remove the outer `{outer}`: it would check the value this `{keyword}` passes on, \
                 not a condition"
            ),
            Misshapen::AssertionValue { keyword, .. } => format!(
                "write the assertion on its own line, or bind its value first: `ok = {keyword} \
                 condition`"
            ),
            Misshapen::LambdaStage { .. } => "`then` applies a lambda to the piped value; a \
                                              named function, called as `|> f()`, is the other \
                                              way to write the step"
                .to_string(),
            Misshapen::TapsNoFunction { .. } => {
                "write `tap fn v -> ...` to run an expression on the piped value".to_string()
            }
            Misshapen::TapReturns { name: None, .. } => {
                "use `then` to replace the value with the lambda's result".to_string()
            }
            Misshapen::TapReturns {
                name: Some(name), ..
            } => {
                format!("use `|> {name}()` to replace the value with the function's result")
            }
            Misshapen::NothingToStartFrom { .. } => "when the key is missing the update builds a \
                                                     whole value from the fields written and the \
                                                     field defaults; write the other fields, or \
                                                     give them defaults"
                .to_string(),
            Misshapen::HeldAlready { .. } => "a bare `..` at a field of an update stands for the \
                                              value the field already holds"
                .to_string(),
            Misshapen::NoOld { .. } => "the map may lack the key, and only a collection has a \
                                        value to start from there, the empty one; to give a \
                                        missing key a value, use `Map.update(m, key, default, \
                                        f)`"
            .to_string(),
            Misshapen::TwoOlds => {
                "in the value of a field or key of an update, `old` is the value \
                                   already there, so a binding named `old` cannot be read there"
                    .to_string()
            }
            Misshapen::NamedLiteral { name, bare, .. } => match bare {
                Some(bare) => format!("write `{bare}`"),
                None => format!("write the literal without `{name}`"),
            },
            Misshapen::Positional {
                name,
                fields: Some(of),
            } if of.named(name).is_none() => {
                let fields = of
                    .fields
                    .iter()
                    .map(|(name, has_default)| match has_default {
                        true => format!("`{name}` (with a default)"),
                        false => format!("`{name}`"),
                    });
                let fields = crate::diagnostic::joined(&fields.collect::<Vec<_>>());
                format!("its fields are {fields}; write each value as `field: value`")
            }
            Misshapen::BracesOnPayload { label } => format!("write `{label}(...)`"),
            Misshapen::GroupedDbg => "write `|> dbg` to print the piped value and pass it on, or \
                                      `dbg expr` as its own statement"
                .to_string(),
            Misshapen::ParamIsVariant {
                name,
                owner,
                is_type: true,
            } => {
                let of = owner.as_ref().map(|x| format!(" of `{x}`"));
                let mut hints = vec![format!(
                    "`{name}` names both a type and a variant{}; to take a `{name}`, write `_: \
                     {name}`, or `name: {name}` to use it",
                    of.unwrap_or_default()
                )];
                hints.extend(owner.as_ref().map(|owner| {
                    format!("write `.{name}` (or `{owner}.{name}`) to match the variant")
                }));
                return hints;
            }
            Misshapen::ParamIsVariant { name, .. } => format!(
                "`{name}` is a variant, not a type; take the value as `name: T`, with the type \
                 it belongs to, and match it in the body"
            ),
            _ => return Vec::new(),
        };
        vec![hint]
    }
}
