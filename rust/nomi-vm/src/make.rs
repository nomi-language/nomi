//! Construction (`planMake` and `makeValue` in internal/vm/records.go).

use nomi_image::{Func, Make, MakeKind, SymbolId, Temp};
use nomi_rt::{
    short_type_name, Halt, Layout, List, Map, Record, RecordKind, Shared, Str, TypeDesc, Value,
    VariantDesc, VariantShape,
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
        desc: Shared<TypeDesc>,
        tag: usize,
        fields: Vec<Temp>,
    },
    /// The operand itself: a value widened into an `embeds` variant is the
    /// value.
    Itself(Temp),
    List,
    Vector,
    /// The operands are a key and its value, in turn.
    Map,
    Set,
    /// From the first operand up to the second. A range with no first starts
    /// at 0, and one with no second does not end.
    Range(Option<Temp>, Option<Temp>),
    /// A copy of the first operand with these fields replaced.
    Update(Vec<(Str, Temp)>),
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
        match make.kind {
            MakeKind::Struct => {
                let name = build.type_name()?;
                build.named()?;
                let declared = build.declared(RecordKind::Struct, &name);
                if let Some(desc) = declared {
                    if let Some(fields) = build.in_order_of(&desc.layout) {
                        return Ok(record(desc, 0, fields));
                    }
                }
                let inst = build.instance(&name);
                let desc = TypeDesc::structure(name, inst, build.layout());
                Ok(build.record(desc))
            }
            MakeKind::Record => {
                build.named()?;
                let desc = Shared::new(TypeDesc::anonymous(build.names.clone()));
                let fields = build.in_order_of(&desc.layout);
                let fields = fields.ok_or_else(|| build.malformed())?;
                Ok(record(desc, 0, fields))
            }
            MakeKind::Tuple => Ok(build.record(TypeDesc::tuple(make.ops.len()))),
            MakeKind::Distinct => {
                build.operand()?;
                let name = build.type_name()?;
                match build.declared(RecordKind::Distinct, &name) {
                    Some(desc) if desc.layout.fields.len() == 1 => {
                        Ok(record(desc, 0, make.ops.to_vec()))
                    }
                    _ => {
                        let inst = build.instance(&name);
                        Ok(build.record(TypeDesc::distinct(name, inst, false)))
                    }
                }
            }
            MakeKind::Existential => {
                build.operand()?;
                Ok(build.record(TypeDesc::boxed(build.type_name()?)))
            }
            MakeKind::Variant => match make.embeds {
                Some(embedded) => build.embedded(embedded),
                None => build.variant(),
            },
            MakeKind::List => Ok(Plan::List),
            MakeKind::Update => {
                if make.ops.len() != build.names.len() + 1 || repeats(&build.names) {
                    return Err(build.malformed());
                }
                let changes = make.ops.iter().skip(1).copied();
                Ok(Plan::Update(build.names.into_iter().zip(changes).collect()))
            }
            MakeKind::Vector => Ok(Plan::Vector),
            MakeKind::Set => Ok(Plan::Set),
            MakeKind::Map if make.ops.len().is_multiple_of(2) => Ok(Plan::Map),
            MakeKind::Map => Err(build.malformed()),
            MakeKind::Range => {
                let given = |temp: Temp| (temp != Temp::NONE).then_some(temp);
                match make.ops[..] {
                    [start, stop] => Ok(Plan::Range(given(start), given(stop))),
                    _ => Err(build.malformed()),
                }
            }
        }
    }

    /// Runs the construction.
    pub(crate) fn run(
        &self,
        cx: &mut Cx<'_>,
        make: &Make,
        temps: Temps<'_>,
    ) -> Result<Answer, Halt> {
        let value = match self {
            Plan::Value(value) => value.clone(),
            Plan::Itself(operand) => temps.get(*operand)?.clone(),
            Plan::Record { desc, tag, fields } => {
                let fields = temps.all(fields)?;
                let made = match desc.kind {
                    RecordKind::Enum => Record::variant(desc.clone(), *tag, fields),
                    _ => Record::new(desc.clone(), fields),
                };
                let wrong = || Halt::malformed("a record of too many or too few fields");
                made.map(Value::from).ok_or_else(wrong)?
            }
            Plan::List => {
                let tail = match make.tail {
                    Temp::NONE => List::EMPTY,
                    tail => temps.list(tail)?.clone(),
                };
                Value::List(List::onto(temps.all(&make.ops)?, tail))
            }
            Plan::Vector => Value::Vector(temps.all(&make.ops)?.into()),
            Plan::Map => {
                let entry = |pair: &[Temp]| match pair {
                    [key, value] => Ok((temps.get(*key)?.clone(), temps.get(*value)?.clone())),
                    _ => Err(Halt::malformed("a Map key with no value")),
                };
                let entries = make.ops.chunks(2).map(entry);
                let entries = entries.collect::<Result<_, Halt>>()?;
                return cx.start(Puts::new(Map::default(), entries, false));
            }
            Plan::Set => {
                let members = temps.all(&make.ops)?.into_iter();
                let members = members.map(|member| (member, Value::Bool(true)));
                return cx.start(Puts::new(Map::default(), members.collect(), true));
            }
            Plan::Range(start, stop) => {
                let read = |temp: Option<Temp>| temp.map(|t| temps.get(t).cloned()).transpose();
                let start = read(*start)?.unwrap_or(Value::Int(0i64.into()));
                cx.program.prelude.range(start, read(*stop)?, make.incl)
            }
            Plan::Update(changes) => {
                let base = make.ops.first().copied().unwrap_or_default();
                let base = temps.get(base)?;
                let record = match base.as_record() {
                    Some(r) if matches!(r.desc().kind, RecordKind::Struct | RecordKind::Anon) => r,
                    _ => return Err(Halt::malformed(format!("an update of {base:?}"))),
                };
                let change = |(name, temp): &(Str, Temp)| {
                    let index = record.layout().index_of(name);
                    let index = index.ok_or_else(|| no_field(name, base))?;
                    Ok((index, temps.get(*temp)?.clone()))
                };
                let changes = changes
                    .iter()
                    .map(change)
                    .collect::<Result<Vec<_>, Halt>>()?;
                record.with(changes).into()
            }
        };
        Ok(Answer::Value(value))
    }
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

    fn record(&self, desc: TypeDesc) -> Plan {
        record(Shared::new(desc), 0, self.make.ops.to_vec())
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

fn record(desc: Shared<TypeDesc>, tag: usize, fields: Vec<Temp>) -> Plan {
    Plan::Record { desc, tag, fields }
}

fn shared_when_bare(desc: Shared<TypeDesc>, tag: usize, fields: Vec<Temp>) -> Result<Plan, Halt> {
    if !fields.is_empty() {
        return Ok(record(desc, tag, fields));
    }
    let bare = Record::variant(desc, tag, Vec::new());
    bare.map(|r| Plan::Value(r.into()))
        .ok_or_else(|| Halt::malformed("a bare variant with a payload"))
}

fn repeats(names: &[Str]) -> bool {
    (1..names.len()).any(|i| names[..i].contains(&names[i]))
}
