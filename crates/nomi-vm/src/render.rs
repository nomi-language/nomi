//! Rendering, and the program's own `Display` and `Debug` impls.

use std::collections::HashMap;

use nomi_image::{Field, FuncId, Render, RenderKind, SymbolId, ValKind, ValTypeId};
use nomi_report::function_row_text;
use nomi_rt::{
    short_type_name, Body, Function, Halt, Leaves, Part, RecordKind, RenderHooks, Rendering,
    Shared, Step, Str, Value, BYTES,
};

use crate::native::{Answer, Cx, Native, Next};
use crate::program::{impl_of, Program};
use crate::scope::Callee;

/// The impls a rendering names for the values nested in its operand.
pub(crate) struct Parts {
    leaves: Leaves,
    /// The operand is a `Display` interface value, whose own type selects
    /// its impl.
    erased: bool,
    /// The operand's static type.
    at: Option<ValTypeId>,
    /// By type, then by instance of it, or "".
    impls: HashMap<Str, HashMap<Str, SymbolId>>,
}

impl Parts {
    pub(crate) fn new(program: &Program, render: &Render, at: Option<ValTypeId>) -> Parts {
        let mut impls: HashMap<Str, HashMap<Str, SymbolId>> = HashMap::new();
        // An interface value's own type is not known here, and neither is any
        // of its parts'.
        let named = render.impls.iter().filter(|_| !render.erased);
        for part in named {
            let by_instance = impls.entry(program.str(part.ty).clone()).or_default();
            by_instance.insert(program.str(part.inst).clone(), part.func);
        }
        Parts {
            leaves: match render.kind {
                RenderKind::Debug => Leaves::Debug,
                RenderKind::Display | RenderKind::Row => Leaves::Display,
            },
            erased: render.erased,
            at: at.filter(|_| !render.erased),
            impls,
        }
    }

    /// What a row of a failed test's report renders by: the program's own
    /// `Debug` impls.
    pub(crate) fn rows() -> Parts {
        Parts {
            leaves: Leaves::Row,
            erased: false,
            at: None,
            impls: HashMap::new(),
        }
    }

    /// The impl for an instance of a type. A value that names no instance
    /// takes the type's one impl, when it has exactly one.
    fn find(&self, name: &str, instance: &str) -> Option<SymbolId> {
        let by_instance = self.impls.get(name)?;
        let only = || match by_instance.len() {
            1 => by_instance.values().next(),
            _ => None,
        };
        by_instance.get(instance).or_else(only).copied()
    }
}

/// Renders `value` in the function `caller`.
pub(crate) fn run(
    cx: &mut Cx<'_>,
    parts: &Shared<Parts>,
    value: &Value,
    caller: FuncId,
) -> Result<Answer, Halt> {
    if parts.erased {
        if let Some(body) = erased_body(cx.program, value)? {
            let value = value.unboxed().clone();
            return cx.start(ByImpl { body, value });
        }
    }
    cx.start(ByShape {
        walk: Rendering::new(parts.leaves, value.clone(), parts.at),
        parts: parts.clone(),
        caller,
    })
}

/// Renders `value` in the function `caller` as a row of a failed test's
/// report.
pub(crate) fn row(cx: &mut Cx<'_>, value: &Value, caller: FuncId) -> Result<Answer, Halt> {
    run(cx, &cx.program.rows, value, caller)
}

/// Values that render as rows, one after another.
pub(crate) struct Rows {
    caller: FuncId,
    left: std::vec::IntoIter<Value>,
    now: Option<ByShape>,
    texts: Vec<String>,
}

impl Rows {
    pub(crate) fn new(caller: FuncId, values: Vec<Value>) -> Rows {
        Rows {
            caller,
            texts: Vec::with_capacity(values.len()),
            left: values.into_iter(),
            now: None,
        }
    }

    /// Goes on until every value has its text or an impl must run. `answer`
    /// is what the impl the last step asked for answered.
    pub(crate) fn step(
        &mut self,
        cx: &mut Cx<'_>,
        mut answer: Option<Value>,
    ) -> Result<Step<Vec<String>, Callee>, Halt> {
        loop {
            if let Some(now) = &mut self.now {
                match now.resume(cx, answer.take())? {
                    Step::Call(callee, args) => return Ok(Step::Call(callee, args)),
                    Step::Done(done) => self.texts.push(text(done)?.to_string()),
                }
            }
            let Some(value) = self.left.next() else {
                return Ok(Step::Done(std::mem::take(&mut self.texts)));
            };
            self.now = Some(ByShape {
                walk: Rendering::new(Leaves::Row, value, None),
                parts: cx.program.rows.clone(),
                caller: self.caller,
            });
        }
    }
}

/// The Display of an interface value's own type, or `None` when it renders
/// by its shape. A box is asked about by the static type it was held at
/// first: an `embeds` enum's value renders through the enum's impl.
fn erased_body(program: &Program, value: &Value) -> Result<Option<FuncId>, Halt> {
    let missing = || Halt::malformed(format!("no Display of {value:?}"));
    let displays = &program.displays;
    let boxed = value.as_record().filter(|_| value.is_boxed());
    let sym = match boxed.and_then(|r| displays.get(&*r.desc().name)) {
        Some(&sym) => Some(sym),
        None => match value.unboxed() {
            Value::Bytes(_) => Some(*displays.get(BYTES).ok_or_else(missing)?),
            Value::Handle(handle) => {
                let display = displays.get(handle.type_name());
                Some(*display.ok_or_else(missing)?)
            }
            Value::Unit | Value::Function(_) => return Err(missing()),
            value => match value.as_record().map(|r| (r, r.desc().kind)) {
                Some((_, RecordKind::Boxed)) => return Err(missing()),
                None | Some((_, RecordKind::Tuple | RecordKind::Anon)) => None,
                Some((r, _)) => impl_of(displays, r),
            },
        },
    };
    sym.map(|sym| program.resolve(sym)).transpose()
}

fn text(answer: Value) -> Result<Str, Halt> {
    match answer {
        Value::String(text) => Ok(text),
        other => Err(Halt::malformed(format!("an impl rendered {other:?}"))),
    }
}

/// The value's own impl renders it.
struct ByImpl {
    body: FuncId,
    value: Value,
}

impl Native for ByImpl {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        Ok(match answer {
            Some(answer) => Step::Done(Value::String(text(answer)?)),
            None => Step::Call(self.body.into(), vec![self.value.clone()]),
        })
    }
}

/// The value renders by its shape, and each part that has an impl by that.
struct ByShape {
    walk: Rendering<Option<ValTypeId>>,
    parts: Shared<Parts>,
    caller: FuncId,
}

impl Native for ByShape {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let answer = answer.map(text).transpose()?;
        let hooks = Hooks {
            program: cx.program,
            parts: &self.parts,
            caller: self.caller,
        };
        Ok(match self.walk.step(&hooks, answer.as_deref())? {
            Step::Done(text) => Step::Done(Value::String(text)),
            Step::Call(func, args) => Step::Call(func, args),
        })
    }
}

struct Hooks<'a> {
    program: &'a Program,
    parts: &'a Parts,
    caller: FuncId,
}

impl RenderHooks for Hooks<'_> {
    /// The static type of the position, where it has one.
    type At = Option<ValTypeId>;
    type Body = Callee;

    fn part(&self, at: &Self::At, part: Part<'_>) -> Self::At {
        part_type(self.program, (*at)?, part)
    }

    fn held(&self, value: &Value, at: Self::At) -> Self::At {
        if at.is_some_and(|ty| !self.program.is_erased(ty)) {
            return at;
        }
        let desc = value.as_record()?.desc();
        let mut named = [&desc.inst, &desc.name]
            .into_iter()
            .filter(|x| !x.is_empty());
        named.find_map(|name| self.program.type_named(name))
    }

    fn body(&self, value: &Value, at: &Self::At) -> Result<Option<Callee>, Halt> {
        let record = value.as_record().filter(|r| {
            let kind = r.desc().kind;
            !matches!(kind, RecordKind::Tuple | RecordKind::Anon)
        });
        let (name, instance) = match (record, value) {
            (Some(r), _) => (&*r.desc().name, &*r.desc().inst),
            (None, Value::Bytes(_)) => (BYTES, ""),
            (None, Value::Handle(handle)) => (handle.type_name(), ""),
            _ => return Ok(None),
        };
        // The position's declared type comes first: a value of an `embeds`
        // enum is the embedded value, and only the position says so.
        let of_position = || {
            let id = (*at)?;
            let ty = &self.program.image[id];
            let declared = matches!(ty.kind, ValKind::Struct | ValKind::Enum | ValKind::Distinct);
            let name = self.program.type_name(ty).filter(|_| declared)?;
            self.parts.find(name, self.program.instance(id))
        };
        let held = || {
            let impls = match self.parts.leaves {
                // An input may give a type its first impl after the code that
                // renders it.
                Leaves::Debug if self.program.kept.is_none() => return None,
                Leaves::Display => &self.program.displays,
                Leaves::Debug | Leaves::Row => &self.program.row_debugs,
            };
            match record {
                Some(r) => impl_of(impls, r),
                None => impls.get(name).copied(),
            }
        };
        let of_value = || self.parts.find(name, instance);
        let Some(sym) = of_position().or_else(of_value).or_else(held) else {
            return Ok(None);
        };
        // An impl that renders its own value does so by its shape.
        let body = self.program.resolve(sym)?;
        Ok((body != self.caller).then(|| body.into()))
    }

    /// A row names the function.
    fn function(&self, f: &Function) -> String {
        if self.parts.leaves != Leaves::Row {
            return "<function>".to_owned();
        }
        function_text(self.program, f)
    }
}

/// How a row names a function.
fn function_text(program: &Program, f: &Function) -> String {
    let lambda = || function_row_text("<lambda>");
    let (Body::Func(func) | Body::Region { func, .. }) = f.body else {
        return lambda();
    };
    let func = FuncId(func);
    if let Some(sym) = program.image[func].sym {
        let name = match &program.image[sym].imp {
            Some(imp) => program.str(imp.func),
            None => program.symbol(sym),
        };
        return function_row_text(name.rsplit('.').next().unwrap_or(name));
    }
    match &**program.func_name(func) {
        "lambda" => lambda(),
        name => format!("<builtin: {name}>"),
    }
}

/// The text of a row of a failed test's report, with no impl of the program's
/// run for it.
pub(crate) fn row_text(program: &Program, value: Value) -> Result<Str, Halt> {
    match Rendering::new(Leaves::Row, value, ()).step(&Shapes(program), None)? {
        Step::Done(text) => Ok(text),
        Step::Call(never, _) => match never {},
    }
}

struct Shapes<'a>(&'a Program);

impl RenderHooks for Shapes<'_> {
    type At = ();
    type Body = std::convert::Infallible;

    fn part(&self, _: &(), _: Part<'_>) {}

    fn body(&self, _: &Value, _: &()) -> Result<Option<Self::Body>, Halt> {
        Ok(None)
    }

    fn function(&self, f: &Function) -> String {
        function_text(self.0, f)
    }
}

/// The static type of a part of a value of type `ty` (`staticPart`).
fn part_type(program: &Program, ty: ValTypeId, part: Part<'_>) -> Option<ValTypeId> {
    let ty = &program.image[ty];
    let field = |fields: &[Field], name: &str| {
        let named = fields.iter().find(|f| **program.str(f.name) == *name);
        named.map(|f| f.ty)
    };
    match (part, ty.kind) {
        (Part::Elem, ValKind::List | ValKind::Vector | ValKind::Set) => ty.elems.first().copied(),
        (Part::Key, ValKind::Map) => ty.elems.first().copied(),
        (Part::Value, ValKind::Map) => ty.elems.get(1).copied(),
        (Part::Slot(i), ValKind::Tuple) => ty.elems.get(i).copied(),
        (Part::Field(name), ValKind::Struct) => field(&ty.layout.as_ref()?.fields, name),
        (Part::Field(name), ValKind::Record) => {
            let at = ty.names.iter().position(|&n| **program.str(n) == *name)?;
            ty.elems.get(at).copied()
        }
        (
            Part::Payload {
                variant,
                field: name,
            },
            ValKind::Enum,
        ) => {
            let short = short_type_name(variant);
            let variants = &ty.layout.as_ref()?.variants;
            let mut named = variants
                .iter()
                .filter(|v| short_type_name(program.str(v.name)) == short);
            match name {
                Some(name) => field(&named.next()?.fields, name),
                None => named
                    .find(|v| v.fields.len() == 1)?
                    .fields
                    .first()
                    .map(|f| f.ty),
            }
        }
        (Part::Inner, ValKind::Distinct) => ty.elems.first().copied(),
        _ => None,
    }
}
