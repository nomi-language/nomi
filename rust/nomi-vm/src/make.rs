//! Construction.

use nomi_image::{Func, Make, MakeKind, SymbolId, Temp};
use nomi_rt::{
    short_type_name, Halt, Layout, List, Map, Record, RecordKind, Shape, Shared, Str, TypeDesc,
    Value, Values, VariantDesc, VariantShape,
};

use crate::collections::Puts;
use crate::frame::Temps;
use crate::link::marker;
use crate::native::{Answer, Cx};
use crate::program::Program;

/// How one construction builds its value. It is decided once, from the
/// construction and the static type of its destination.
pub(crate) enum Plan {
    /// Every run of it makes this value.
    Value(Value),
    /// A record from the operands, one for each field in order.
    Record {
        shape: Shape,
        fields: Vec<Temp>,
    },
    /// The operand itself: a value widened into an `embeds` variant is the
    /// value.
    Itself(Temp),
    /// These elements, and before the end the List that follows them.
    List(Vec<Temp>, Option<Temp>),
    Vector(Vec<Temp>),
    /// Each key and its value, in turn.
    Map(Vec<Temp>),
    Set(Vec<Temp>),
    /// From the first up to the second, that one included when the third is
    /// set. A range with no first starts at 0, and one with no second does
    /// not end.
    Range(Option<Temp>, Option<Temp>, bool),
    /// A copy of a record with these fields replaced, and the shape of its
    /// static type.
    Update(Temp, Vec<Change>, Option<Shape>),
}

/// A field that an update replaces.
pub(crate) struct Change {
    pub(crate) name: Str,
    /// Where a record of the static type keeps the field.
    at: usize,
    pub(crate) value: Temp,
}

impl Plan {
    pub(crate) fn new(program: &Program, func: &Func, make: &Make) -> Result<Plan, Halt> {
        let names: Vec<Str> = make.names.iter().map(|&n| program.str(n).clone()).collect();
        let build = Build {
            program,
            make,
            dst: program.temp_type(func, make.dst),
            names,
        };
        let given = |temp: Temp| (temp != Temp::NONE).then_some(temp);
        match make.kind {
            MakeKind::Struct => {
                let name = build.type_name()?;
                build.named()?;
                let declared = build.declared(RecordKind::Struct, &name);
                if let Some(desc) = declared {
                    if let Some(fields) = build.in_order_of(&desc.layout) {
                        return record(desc, 0, fields);
                    }
                }
                let inst = build.instance(&name);
                let desc = TypeDesc::structure(name, inst, build.layout());
                build.record(desc)
            }
            MakeKind::Record => {
                build.named()?;
                let desc = Shared::new(TypeDesc::anonymous(build.names.clone()));
                let fields = build.in_order_of(&desc.layout);
                let fields = fields.ok_or_else(|| build.malformed())?;
                record(desc, 0, fields)
            }
            MakeKind::Tuple => build.record(TypeDesc::tuple(make.ops.len())),
            MakeKind::Distinct => {
                build.operand()?;
                let name = build.type_name()?;
                match build.declared(RecordKind::Distinct, &name) {
                    Some(desc) if desc.layout.fields.len() == 1 => {
                        record(desc, 0, make.ops.to_vec())
                    }
                    _ => {
                        let inst = build.instance(&name);
                        build.record(TypeDesc::distinct(name, inst, false))
                    }
                }
            }
            MakeKind::Existential => {
                build.operand()?;
                build.record(TypeDesc::boxed(build.type_name()?))
            }
            MakeKind::Variant => match make.embeds {
                Some(embedded) => build.embedded(embedded),
                None => build.variant(),
            },
            MakeKind::List => Ok(Plan::List(make.ops.to_vec(), given(make.tail))),
            MakeKind::Update => {
                if make.ops.len() != build.names.len() + 1 || repeats(&build.names) {
                    return Err(build.malformed());
                }
                let desc = build.dst.and_then(|ty| program.desc(ty));
                let place = |name: &Str| desc.and_then(|d| d.layout.index_of(name));
                let has_all = build.names.iter().all(|name| place(name).is_some());
                let shape = desc.filter(|_| has_all);
                let shape = shape.and_then(|desc| Shape::new(desc.clone(), 0));
                let change = |(name, &value): (&Str, &Temp)| Change {
                    at: place(name).unwrap_or(0),
                    name: name.clone(),
                    value,
                };
                let changes = build.names.iter().zip(&make.ops[1..]);
                Ok(Plan::Update(
                    make.ops[0],
                    changes.map(change).collect(),
                    shape,
                ))
            }
            MakeKind::Vector => Ok(Plan::Vector(make.ops.to_vec())),
            MakeKind::Set => Ok(Plan::Set(make.ops.to_vec())),
            MakeKind::Map if make.ops.len().is_multiple_of(2) => Ok(Plan::Map(make.ops.to_vec())),
            MakeKind::Map => Err(build.malformed()),
            MakeKind::Range => match make.ops[..] {
                [start, stop] => Ok(Plan::Range(given(start), given(stop), make.incl)),
                _ => Err(build.malformed()),
            },
        }
    }

    /// Gives `see` each operand, in the order that [`Plan::run`] reads them.
    pub(crate) fn operands(&mut self, see: &mut impl FnMut(&mut Temp)) {
        match self {
            Plan::Value(_) => {}
            Plan::Itself(operand) => see(operand),
            Plan::Record { shape: _, fields } => fields.iter_mut().for_each(see),
            Plan::List(items, tail) => items.iter_mut().chain(tail).for_each(see),
            Plan::Vector(items) | Plan::Map(items) | Plan::Set(items) => {
                items.iter_mut().for_each(see);
            }
            Plan::Range(start, stop, _) => start.iter_mut().chain(stop).for_each(see),
            Plan::Update(base, changes, _) => {
                changes.iter_mut().for_each(|change| see(&mut change.value));
                see(base);
            }
        }
    }

    /// Runs the construction.
    pub(crate) fn run(&self, cx: &mut Cx<'_>, temps: &mut Temps<'_>) -> Result<Answer, Halt> {
        let value = match self {
            Plan::Value(value) => value.clone(),
            Plan::Itself(operand) => temps.take(*operand)?,
            Plan::Record { shape, fields } => shape.make(|at| temps.take(fields[at]))?,
            Plan::List(items, tail) => {
                let items = temps.all(items)?;
                let tail = match tail {
                    None => List::EMPTY,
                    Some(tail) => match temps.take(*tail)? {
                        Value::List(tail) => tail,
                        other => return Err(wrong_kind(&other, "List")),
                    },
                };
                Value::List(List::onto(items, tail))
            }
            Plan::Vector(items) => Value::Vector(temps.all(items)?.into_vec().into()),
            Plan::Map(items) => {
                let mut items = temps.all(items)?.into_iter();
                let pairs = std::iter::from_fn(|| Some((items.next()?, items.next()?)));
                return cx.start(Puts::new(Map::default(), pairs.collect(), false));
            }
            Plan::Set(items) => {
                let members = temps.all(items)?.into_iter();
                let members = members.map(|member| (member, Value::Bool(true)));
                return cx.start(Puts::new(Map::default(), members.collect(), true));
            }
            Plan::Range(start, stop, inclusive) => {
                let mut read = |temp: Option<Temp>| temp.map(|t| temps.take(t)).transpose();
                let start = read(*start)?.unwrap_or(Value::Int(0i64.into()));
                cx.program.prelude.range(start, read(*stop)?, *inclusive)
            }
            Plan::Update(base, changes, shape) => {
                let values = Values::build(changes.len(), |at| temps.take(changes[at].value))?;
                let mut base = temps.take(*base)?;
                let record = base.as_record().filter(|r| {
                    let kind = r.desc().kind;
                    matches!(kind, RecordKind::Struct | RecordKind::Anon)
                });
                let refuse = || Halt::malformed(format!("an update of {base:?}"));
                let record = record.ok_or_else(refuse)?;
                let is_known = shape.as_ref().is_some_and(|shape| record.is_of(shape));
                let Some((layout, fields)) = Record::to_change(&mut base) else {
                    return Err(Halt::malformed("an update of no record"));
                };
                let mut changes = changes.iter();
                let mut missing = None;
                values.each(|value| {
                    let Some(change) = changes.next() else { return };
                    let at = match is_known {
                        true => Some(change.at),
                        false => layout.index_of(&change.name),
                    };
                    match at.and_then(|at| fields.get_mut(at)) {
                        Some(field) => std::mem::replace(field, value).free(),
                        None => missing = Some(change),
                    }
                });
                if let Some(change) = missing {
                    return Err(no_field(&change.name, &base));
                }
                base
            }
        };
        Ok(Answer::Value(value))
    }
}

/// `value` where one of another kind belongs.
pub(crate) fn wrong_kind(value: &Value, wanted: &str) -> Halt {
    Halt::malformed(format!("{value:?} where a {wanted} belongs"))
}

pub(crate) fn no_field(name: &str, value: &Value) -> Halt {
    Halt::malformed(format!("{value:?} has no field {name}"))
}

struct Build<'a> {
    program: &'a Program,
    make: &'a Make,
    dst: Option<nomi_image::ValTypeId>,
    names: Vec<Str>,
}

impl Build<'_> {
    fn malformed(&self) -> Halt {
        let (ops, names) = (self.make.ops.len(), self.names.len());
        let kind = self.make.kind;
        Halt::malformed(format!("make {kind:?} of {ops} operands and {names} names"))
    }

    fn type_name(&self) -> Result<Str, Halt> {
        let sym = self.make.typ.ok_or_else(|| self.malformed())?;
        Ok(self.program.symbol(sym).clone())
    }

    /// Checks that the names are one for each operand, and each once.
    fn named(&self) -> Result<(), Halt> {
        match self.names.len() == self.make.ops.len() && !repeats(&self.names) {
            true => Ok(()),
            false => Err(self.malformed()),
        }
    }

    /// Checks that there is one operand.
    fn operand(&self) -> Result<Temp, Halt> {
        match self.make.ops[..] {
            [operand] => Ok(operand),
            _ => Err(self.malformed()),
        }
    }

    /// The destination's own descriptor, when it is of the type made here.
    fn declared(&self, kind: RecordKind, name: &str) -> Option<Shared<TypeDesc>> {
        let desc = self.program.desc(self.dst?)?;
        (desc.kind == kind && *desc.name == *name).then(|| desc.clone())
    }

    /// The instance of its type the value says it is: the destination's.
    fn instance(&self, name: &str) -> Str {
        self.dst
            .filter(|&dst| {
                let of = self.program.type_name(&self.program.image[dst]);
                of.is_some_and(|of| **of == *name)
            })
            .map(|dst| self.program.instance(dst).clone())
            .unwrap_or_default()
    }

    fn layout(&self) -> Layout {
        Layout {
            fields: self.names.clone(),
        }
    }

    /// The operands in the order `layout` keeps their fields, when they are
    /// exactly its fields.
    fn in_order_of(&self, layout: &Layout) -> Option<Vec<Temp>> {
        if layout.fields.len() != self.names.len() {
            return None;
        }
        let operand = |field: &Str| {
            let at = self.names.iter().position(|n| n == field)?;
            self.make.ops.get(at).copied()
        };
        layout.fields.iter().map(operand).collect()
    }

    fn record(&self, desc: impl Into<Shared<TypeDesc>>) -> Result<Plan, Halt> {
        record(desc.into(), 0, self.make.ops.to_vec())
    }

    fn embedded(&self, embedded: SymbolId) -> Result<Plan, Halt> {
        match self.make.ops[..] {
            [] => marker(self.program, embedded).map(Plan::Value),
            [operand, ..] => Ok(Plan::Itself(operand)),
        }
    }

    fn variant(&self) -> Result<Plan, Halt> {
        let name = self.type_name()?;
        let variant = self.program.str(self.make.text).clone();
        let ops = &self.make.ops;
        if ops.is_empty() && short_type_name(&name) == "Bool" {
            if let "True" | "False" = &*variant {
                return Ok(Plan::Value(Value::Bool(*variant == *"True")));
            }
        }
        if self.names.is_empty() {
            if ops.len() > 1 {
                return Err(self.malformed());
            }
        } else {
            self.named()?;
        }
        if let Some(desc) = self.declared(RecordKind::Enum, &name) {
            if let Some(tag) = desc.variant_index(&variant) {
                let declared = &desc.variants[tag];
                let fields = match declared.shape {
                    VariantShape::Bare => ops.is_empty().then(Vec::new),
                    VariantShape::Positional => {
                        (self.names.is_empty() && ops.len() == 1).then(|| ops.to_vec())
                    }
                    VariantShape::Fields if self.names.is_empty() => None,
                    VariantShape::Fields => self.in_order_of(&declared.layout),
                    VariantShape::Embedded => None,
                };
                if let Some(fields) = fields {
                    return shared_when_bare(desc, tag, fields);
                }
            }
        }
        let made = match (ops.is_empty(), self.names.is_empty()) {
            (true, _) => VariantDesc::bare(variant),
            (_, true) => VariantDesc::positional(variant, false),
            _ => VariantDesc::fields(variant, self.layout()),
        };
        let inst = self.instance(&name);
        let desc = TypeDesc::enumeration(name, inst, vec![made]);
        shared_when_bare(Shared::new(desc), 0, ops.to_vec())
    }
}

/// A record from these operands, one for each field of the variant `tag`, or
/// of a record of `desc`.
fn record(desc: Shared<TypeDesc>, tag: usize, fields: Vec<Temp>) -> Result<Plan, Halt> {
    let shape = Shape::new(desc, tag).filter(|shape| shape.len() == fields.len());
    let wrong = || Halt::malformed("a record of too many or too few fields");
    let shape = shape.ok_or_else(wrong)?;
    Ok(Plan::Record { shape, fields })
}

fn shared_when_bare(desc: Shared<TypeDesc>, tag: usize, fields: Vec<Temp>) -> Result<Plan, Halt> {
    if !fields.is_empty() {
        return record(desc, tag, fields);
    }
    let bare = Record::variant(desc, tag, Vec::new());
    bare.map(Plan::Value)
        .ok_or_else(|| Halt::malformed("a bare variant with a payload"))
}

fn repeats(names: &[Str]) -> bool {
    (1..names.len()).any(|i| names[..i].contains(&names[i]))
}
