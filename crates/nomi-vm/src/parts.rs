//! Projection a value's parts and asking a pattern's questions of it.

use nomi_image::{Func, Match, MatchKind, Proj, ProjKind, ValTypeId, VariantForm};
use nomi_rt::{
    equal_scalars, short_type_name, Equality, Halt, Record, RecordKind, Shape, Shared, Step, Str,
    TypeDesc, Value, VariantDesc, VariantShape,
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

impl Projection {
    pub(crate) fn new(program: &Program, func: &Func, proj: &Proj) -> Projection {
        let name = match proj.kind {
            ProjKind::Payload => program.str(proj.field),
            _ => program.str(proj.text),
        };
        let mut reading = Projection {
            proj: proj.clone(),
            name: name.clone(),
            place: None,
            is_scalar: is_scalar(program, program.temp_type(func, proj.dst)),
        };
        let desc = program.temp_type(func, proj.subj);
        let desc = desc.and_then(|ty| program.desc(ty));
        reading.place = desc.and_then(|desc| reading.settle(desc, program.str(proj.text)));
        reading
    }

    /// Where the static type of the subject keeps the part, when each of its
    /// records has it as a field of its own. `variant` is the one that a
    /// payload is of.
    fn settle(&self, desc: &Shared<TypeDesc>, variant: &str) -> Option<Place> {
        let tag = match self.proj.kind {
            ProjKind::Payload => desc.variant_index(variant)?,
            _ => 0,
        };
        let variant = desc.variants.get(tag);
        // A value widened into an `embeds` variant is no record of the enum.
        if variant.is_some_and(|variant| variant.shape == VariantShape::Embedded) {
            return None;
        }
        let at = self.field_in(desc, variant)?;
        let of = Shape::new(desc.clone(), tag)?;
        Some(Place { of, at })
    }

    /// Which field of a record of `desc` the part is, or of its `variant`.
    fn field_in(&self, desc: &TypeDesc, variant: Option<&VariantDesc>) -> Option<usize> {
        // Where the field it names is likely to stand in another layout.
        let near = self.place.as_ref().map_or(0, |place| place.at);
        let index = usize::try_from(self.proj.idx).ok();
        let len = desc.layout.fields.len();
        match (self.proj.kind, desc.kind) {
            (ProjKind::Field | ProjKind::RecordField, RecordKind::Struct | RecordKind::Anon) => {
                desc.layout.find(&self.name, near)
            }
            (ProjKind::Slot, RecordKind::Tuple) => index.filter(|&at| at < len),
            (ProjKind::Inner, RecordKind::Distinct) => (len > 0).then_some(0),
            (ProjKind::Payload, RecordKind::Enum) => {
                let variant = variant?;
                match variant.shape {
                    VariantShape::Fields if !self.name.is_empty() => {
                        variant.layout.find(&self.name, near)
                    }
                    // The payload of a positional variant is its one field.
                    VariantShape::Positional | VariantShape::Embedded if self.name.is_empty() => {
                        index.filter(|&at| at == 0)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Which field of this record the part is.
    fn field_of(&self, record: Record<'_>) -> Option<usize> {
        self.field_in(record.desc(), record.variant_desc())
    }

    /// Which field of the subject the part is, when the subject is of the
    /// shape its static type says.
    #[inline(always)]
    fn known(&self, subject: &Value) -> Option<usize> {
        let Place { of, at } = self.place.as_ref()?;
        of.field(subject, *at).map(|_| *at)
    }

    /// Whether the static type of the subject settles which field it is, so
    /// that the part is always one that [`Projection::of`] finds.
    pub(crate) fn is_settled(&self) -> bool {
        self.place.is_some()
    }

    /// The part where it stands in the subject.
    #[inline(always)]
    pub(crate) fn of<'a>(&self, subject: &'a Value) -> Option<&'a Value> {
        let Place { of, at } = self.place.as_ref()?;
        match of.field(subject, *at) {
            None => self.elsewhere(subject),
            part => part,
        }
    }

    /// The part in a subject of another layout than its static type's.
    #[cold]
    fn elsewhere<'a>(&self, subject: &'a Value) -> Option<&'a Value> {
        let record = subject.as_record()?;
        record.fields().get(self.field_of(record)?)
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
    let record = subject.as_record();
    if let Some(at) = record.and_then(|record| reading.field_of(record)) {
        return Ok(Part::Field(at));
    }
    let refuse = || wrong(proj.kind, subject);
    let beyond = || Halt::malformed(format!("{:?} past the end of {subject:?}", proj.kind));
    let index = usize::try_from(proj.idx);
    let made = match proj.kind {
        ProjKind::Field | ProjKind::RecordField => Err(no_field(name, subject)),
        ProjKind::Slot => Err(beyond()),
        ProjKind::Inner => Err(refuse()),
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
        ProjKind::Payload => payload(program, proj, name, subject),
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

/// The payload of a subject that does not have it as a field.
fn payload(program: &Program, proj: &Proj, name: &str, subject: &Value) -> Result<Value, Halt> {
    let made = match subject.as_variant() {
        Some(record) if name.is_empty() && proj.idx == 0 => whole_payload(record),
        Some(_) => None,
        // A value widened into an `embeds` variant is its own payload.
        None => {
            let embedded = proj.embeds.map(|sym| program.symbol(sym));
            let is_own = embedded.is_some_and(|name| *run_time_name(subject) == **name);
            is_own.then(|| subject.clone())
        }
    };
    made.ok_or_else(|| wrong(proj.kind, subject))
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
