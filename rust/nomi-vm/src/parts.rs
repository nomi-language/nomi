//! Projection a value's parts and asking a pattern's questions of it.

use nomi_image::{Func, Match, MatchKind, Proj, ProjKind, ValTypeId, VariantForm};
use nomi_rt::{
    equal_scalars, short_type_name, Equality, Halt, Record, RecordKind, Shape, Shared, Step, Str,
    TypeDesc, Value, VariantShape,
};

use crate::frame::Temps;
use crate::link::is_scalar;
use crate::make::no_field;
use crate::program::{run_time_name, Program};

fn wrong(what: impl std::fmt::Debug, value: &Value) -> Halt {
    Halt::malformed(format!("{what:?} of {value:?}"))
}

/// The reading of a part. Where the subject's static type keeps it is found
/// once, and a value of another layout is asked by name.
pub(crate) struct Projection {
    pub(crate) proj: Proj,
    /// The field it reads, or "".
    name: Str,
    place: Option<Place>,
    /// The part is a scalar. Another reference to it costs nothing, so no step
    /// has to take it out of its record.
    pub(crate) is_scalar: bool,
}

/// Where the records of one shape keep a part.
struct Place {
    of: Shape,
    at: usize,
}

impl Place {
    /// Where the static type of the subject keeps the part that `proj` reads,
    /// when each of its records has it as a field of its own.
    fn of(proj: &Proj, name: &str, desc: &Shared<TypeDesc>, variant: &str) -> Option<Place> {
        let index = usize::try_from(proj.idx);
        let (tag, at) = match (proj.kind, desc.kind) {
            (ProjKind::Field | ProjKind::RecordField, RecordKind::Struct | RecordKind::Anon) => {
                (0, desc.layout.index_of(name)?)
            }
            (ProjKind::Slot, RecordKind::Tuple) => {
                let slot = index.ok().filter(|&at| at < desc.layout.fields.len());
                (0, slot?)
            }
            (ProjKind::Payload, _) => {
                let tag = desc.variant_index(variant)?;
                let variant = desc.variants.get(tag)?;
                match (variant.shape, name) {
                    (VariantShape::Fields, name) if !name.is_empty() => {
                        (tag, variant.layout.index_of(name)?)
                    }
                    (VariantShape::Positional | VariantShape::Embedded, "") if proj.idx == 0 => {
                        (tag, 0)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        let of = Shape::new(desc.clone(), tag)?;
        Some(Place { of, at })
    }
}

impl Projection {
    pub(crate) fn new(program: &Program, func: &Func, proj: &Proj) -> Projection {
        let name = match proj.kind {
            ProjKind::Payload => program.str(proj.field),
            _ => program.str(proj.text),
        };
        let desc = program.temp_type(func, proj.subj);
        let desc = desc.and_then(|ty| program.desc(ty));
        let variant = program.str(proj.text);
        Projection {
            proj: proj.clone(),
            name: name.clone(),
            place: desc.and_then(|desc| Place::of(proj, name, desc, variant)),
            is_scalar: is_scalar(program, program.temp_type(func, proj.dst)),
        }
    }

    /// Which field of the subject the part is, when the subject is of the
    /// shape its static type says.
    #[inline(always)]
    fn known(&self, subject: &Value) -> Option<usize> {
        let Place { of, at } = self.place.as_ref()?;
        of.field(subject, *at).map(|_| *at)
    }

    /// Where the field it names is likely to stand in another layout.
    fn near(&self) -> usize {
        self.place.as_ref().map_or(0, |place| place.at)
    }
}

/// A pattern's question, with its names, and the tag that the subject's
/// static type gives the variant it asks for.
pub(crate) struct Pattern {
    pub(crate) question: Match,
    /// The subject's static type.
    at: Option<ValTypeId>,
    /// The enum of a `Variant` question.
    of: Option<Str>,
    variant: Str,
    near: usize,
}

impl Pattern {
    pub(crate) fn new(program: &Program, func: &Func, m: &Match) -> Pattern {
        let at = program.temp_type(func, m.subj);
        let variant = program.str(m.text);
        let desc = at.and_then(|ty| program.desc(ty));
        let near = desc.and_then(|desc| desc.variant_index(variant));
        Pattern {
            question: m.clone(),
            at,
            of: m.sym.map(|sym| program.symbol(sym).clone()),
            variant: variant.clone(),
            near: near.unwrap_or(0),
        }
    }
}

/// A part of a value.
enum Part {
    /// The field of the record that the subject is.
    Field(usize),
    Made(Value),
}

/// Reads the part of the subject that `reading` names. `takes` says that nothing
/// reads that field of it again.
pub(crate) fn project(
    program: &Program,
    reading: &Projection,
    takes: bool,
    temps: &mut Temps<'_>,
) -> Result<Value, Halt> {
    let subject = reading.proj.subj;
    let at = match temps.peek(subject).and_then(|value| reading.known(value)) {
        Some(at) => at,
        None => match part(program, reading, temps)? {
            Part::Field(at) => at,
            Part::Made(value) => {
                temps.end(subject);
                return Ok(value);
            }
        },
    };
    let field = temps.field(subject, at, takes);
    field.ok_or_else(|| Halt::malformed("a field that a record does not have"))
}

/// Finds the part of a subject that is not of the shape its static type says.
/// It is a function of its own so that the others are read without the room
/// that it needs.
#[inline(never)]
fn part(program: &Program, reading: &Projection, temps: &Temps<'_>) -> Result<Part, Halt> {
    let Projection { proj, name, .. } = reading;
    let subject = temps.get(proj.subj)?;
    let refuse = || wrong(proj.kind, subject);
    let beyond = || Halt::malformed(format!("{:?} past the end of {subject:?}", proj.kind));
    let index = usize::try_from(proj.idx);
    let record_of = |kinds: &[RecordKind]| {
        let record = subject.as_record();
        record.filter(|r| kinds.contains(&r.desc().kind))
    };
    let made = match proj.kind {
        ProjKind::Field | ProjKind::RecordField => {
            let record = record_of(&[RecordKind::Struct, RecordKind::Anon]).ok_or_else(refuse)?;
            let at = record.layout().find(name, reading.near());
            return at.map(Part::Field).ok_or_else(|| no_field(name, subject));
        }
        ProjKind::Slot => {
            let record = record_of(&[RecordKind::Tuple]).ok_or_else(refuse)?;
            let slot = index.ok().filter(|&i| i < record.fields().len());
            return slot.map(Part::Field).ok_or_else(beyond);
        }
        ProjKind::Inner => {
            record_of(&[RecordKind::Distinct]).ok_or_else(refuse)?;
            return Ok(Part::Field(0));
        }
        ProjKind::Elem => {
            let xs = subject.as_list().ok_or_else(refuse)?;
            let rest = index.ok().and_then(|i| xs.skip(i));
            rest.and_then(|xs| xs.first()).cloned().ok_or_else(beyond)
        }
        ProjKind::Suffix => {
            let xs = subject.as_list().ok_or_else(refuse)?;
            let rest = match index {
                Ok(from) => xs.skip(from),
                Err(_) => usize::try_from(proj.idx.unsigned_abs())
                    .ok()
                    .and_then(|n| xs.last(n)),
            };
            rest.cloned().map(Value::List).ok_or_else(beyond)
        }
        ProjKind::ListSlice => {
            let xs = subject.as_list().ok_or_else(refuse)?;
            let (Ok(from), Ok(drop)) = (index, usize::try_from(proj.drop)) else {
                return Err(beyond());
            };
            xs.slice(from, drop).map(Value::List).ok_or_else(beyond)
        }
        ProjKind::StrSuffix => {
            let text = subject.as_str().ok_or_else(refuse)?;
            let rest = index.ok().and_then(|i| text.get(i..));
            rest.map(Value::string).ok_or_else(beyond)
        }
        ProjKind::EnumField => enum_field(subject, name).ok_or_else(|| no_field(name, subject)),
        ProjKind::Payload => return payload(program, reading, subject),
        ProjKind::VectorElem => {
            let xs = temps.vector(proj.subj)?;
            let index = match index {
                Ok(from) => Some(from),
                Err(_) => usize::try_from(proj.idx.unsigned_abs())
                    .ok()
                    .and_then(|n| xs.len().checked_sub(n)),
            };
            let elem = index.and_then(|i| xs.get(i));
            elem.cloned().ok_or_else(beyond)
        }
        ProjKind::VectorSlice => {
            let xs = temps.vector(proj.subj)?;
            let drop = usize::try_from(proj.drop).ok();
            let end = drop.and_then(|drop| xs.len().checked_sub(drop));
            match (index, end) {
                (Ok(from), Some(to)) if from <= to => Ok(Value::Vector(xs.slice(from, to))),
                _ => Err(beyond()),
            }
        }
    };
    made.map(Part::Made)
}

/// A field every variant of an enum has, off a value whose variant is not
/// known: the variant's own, or its struct payload's. A value widened into an
/// `embeds` variant is its struct.
fn enum_field(subject: &Value, name: &str) -> Option<Value> {
    let holder = match subject.as_variant() {
        Some(record) if record.variant_desc()?.shape == VariantShape::Fields => record,
        Some(record) => record.payload()?.as_record().filter(is_struct)?,
        None => subject.as_record().filter(is_struct)?,
    };
    holder.field_named(name).cloned()
}

fn is_struct(record: &Record) -> bool {
    record.desc().kind == RecordKind::Struct
}

fn payload(program: &Program, reading: &Projection, subject: &Value) -> Result<Part, Halt> {
    let Projection { proj, name, .. } = reading;
    let refuse = || wrong(proj.kind, subject);
    let Some(record) = subject.as_variant() else {
        // A value widened into an `embeds` variant is its own payload.
        let embedded = proj.embeds.map(|sym| program.symbol(sym));
        return match embedded {
            Some(name) if *run_time_name(subject) == **name => Ok(Part::Made(subject.clone())),
            _ => Err(refuse()),
        };
    };
    match &**name {
        "" if proj.idx != 0 => Err(refuse()),
        // The payload of a positional variant is its one field.
        "" if record.payload().is_some() => Ok(Part::Field(0)),
        "" => whole_payload(record).map(Part::Made).ok_or_else(refuse),
        _ if record.variant_desc().map(|v| v.shape) == Some(VariantShape::Fields) => {
            let at = record.layout().find(name, reading.near());
            at.map(Part::Field).ok_or_else(|| no_field(name, subject))
        }
        _ => Err(refuse()),
    }
}

/// A variant's payload as one value. That of a variant with named fields is
/// a struct named after the variant.
pub(crate) fn whole_payload(record: Record) -> Option<Value> {
    match record.payload() {
        Some(payload) => Some(payload.clone()),
        None => record.payload_struct(),
    }
}

/// Answers a pattern's question about the subject.
#[inline]
pub(crate) fn matches(program: &Program, asked: &Pattern, temps: &Temps<'_>) -> Result<bool, Halt> {
    let m = &asked.question;
    let subject = temps.get(m.subj)?;
    let refuse = || wrong(m.kind, subject);
    match m.kind {
        MatchKind::Lit => {
            // A literal is a scalar, so no impl takes part.
            let literal = temps.get(m.arg)?;
            if let Some(equal) = equal_scalars(subject, literal) {
                return Ok(equal);
            }
            let mut walk = Equality::new(subject.clone(), literal.clone());
            match walk.step(&(), None)? {
                Step::Done(equal) => Ok(equal),
                Step::Call(never, _) => match never {},
            }
        }
        MatchKind::Variant => {
            let name = asked.of.as_ref().ok_or_else(refuse)?;
            let variant = &asked.variant;
            if let Some(record) = subject.as_variant() {
                return Ok(record.is_variant(name, variant, asked.near));
            }
            if let (Value::Bool(b), "Bool") = (subject, short_type_name(name)) {
                return Ok(**variant == *if *b { "True" } else { "False" });
            }
            let own = run_time_name(subject);
            if let Some(embedded) = m.embeds {
                return Ok(*own == **program.symbol(embedded));
            }
            // A value of another `embeds` variant is that variant's value.
            match subject.as_record().is_some() && embeds(program, asked.at, own) {
                true => Ok(false),
                false => Err(refuse()),
            }
        }
        MatchKind::ListLen => Ok(temps.list(m.subj)?.len() as i64 == m.idx),
        MatchKind::ListMin => Ok(temps.list(m.subj)?.len() as i64 >= m.idx),
        MatchKind::VectorLen => Ok(temps.vector(m.subj)?.len() as i64 == m.idx),
        MatchKind::VectorMin => Ok(temps.vector(m.subj)?.len() as i64 >= m.idx),
        MatchKind::StrPrefix => match (subject.as_str(), temps.get(m.arg)?.as_str()) {
            (Some(text), Some(prefix)) => Ok(text.starts_with(&**prefix)),
            _ => Err(refuse()),
        },
    }
}

/// Whether the enum type `ty` embeds the type named `name`.
fn embeds(program: &Program, ty: Option<ValTypeId>, name: &str) -> bool {
    let layout = ty.and_then(|ty| program.image[ty].layout.as_ref());
    layout.is_some_and(|layout| {
        layout.variants.iter().any(|v| {
            let [field] = &v.fields[..] else {
                return false;
            };
            let of = program.type_name(&program.image[field.ty]);
            v.form == VariantForm::Embedded && of.is_some_and(|of| **of == *name)
        })
    })
}
