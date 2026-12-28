//! Reading a value's parts and asking a pattern's questions of it
//! (`projValue` in internal/vm/records.go and `match` in vm.go).

use nomi_image::{Match, MatchKind, Proj, ProjKind, ValTypeId, VariantForm};
use nomi_rt::{
    equal_scalars, short_type_name, Equality, Halt, Record, RecordKind, Step, Value, VariantShape,
};

use crate::frame::Temps;
use crate::make::no_field;
use crate::program::{run_time_name, Program};

fn wrong(what: impl std::fmt::Debug, value: &Value) -> Halt {
    Halt::malformed(format!("{what:?} of {value:?}"))
}

/// A part of a value.
enum Part {
    /// The field of the record that the subject is.
    Field(usize),
    Made(Value),
}

/// Reads the part of the subject that `proj` names. `takes` says that nothing
/// reads that field of it again.
#[inline]
pub(crate) fn project(
    program: &Program,
    proj: &Proj,
    takes: bool,
    temps: &mut Temps<'_>,
) -> Result<Value, Halt> {
    match part(program, proj, temps)? {
        Part::Field(at) if takes => temps.take_field(proj.subj, at),
        Part::Field(at) => temps.field(proj.subj, at),
        Part::Made(value) => Ok(value),
    }
}

fn part(program: &Program, proj: &Proj, temps: &Temps<'_>) -> Result<Part, Halt> {
    let subject = temps.get(proj.subj)?;
    let refuse = || wrong(proj.kind, subject);
    let beyond = || Halt::malformed(format!("{:?} past the end of {subject:?}", proj.kind));
    let index = usize::try_from(proj.idx);
    let name = &**program.str(proj.text);
    let record_of = |kinds: &[RecordKind]| {
        let record = subject.as_record();
        record.filter(|r| kinds.contains(&r.desc().kind))
    };
    let made = match proj.kind {
        ProjKind::Field | ProjKind::RecordField => {
            let record = record_of(&[RecordKind::Struct, RecordKind::Anon]).ok_or_else(refuse)?;
            let at = record.layout().index_of(name).map(Part::Field);
            return at.ok_or_else(|| no_field(name, subject));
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
        ProjKind::Payload => return payload(program, proj, subject),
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
        Some(record) => record.payload()?.as_record().filter(|r| is_struct(r))?,
        None => subject.as_record().filter(|r| is_struct(r))?,
    };
    holder.field_named(name).cloned()
}

fn is_struct(record: &Record) -> bool {
    record.desc().kind == RecordKind::Struct
}

fn payload(program: &Program, proj: &Proj, subject: &Value) -> Result<Part, Halt> {
    let refuse = || wrong(proj.kind, subject);
    let Some(record) = subject.as_variant() else {
        // A value widened into an `embeds` variant is its own payload.
        let embedded = proj.embeds.map(|sym| program.symbol(sym));
        return match embedded {
            Some(name) if *run_time_name(subject) == **name => Ok(Part::Made(subject.clone())),
            _ => Err(refuse()),
        };
    };
    match &**program.str(proj.field) {
        "" if proj.idx != 0 => Err(refuse()),
        // The payload of a positional variant is its one field.
        "" if record.payload().is_some() => Ok(Part::Field(0)),
        "" => whole_payload(record).map(Part::Made).ok_or_else(refuse),
        field if record.variant_desc().map(|v| v.shape) == Some(VariantShape::Fields) => {
            let at = record.layout().index_of(field).map(Part::Field);
            at.ok_or_else(|| no_field(field, subject))
        }
        _ => Err(refuse()),
    }
}

/// A variant's payload as one value. That of a variant with named fields is
/// a struct named after the variant.
pub(crate) fn whole_payload(record: &Record) -> Option<Value> {
    match record.payload() {
        Some(payload) => Some(payload.clone()),
        None => record.payload_struct().map(Value::from),
    }
}

/// Answers a pattern's question about the subject. `at` is the subject's
/// static type.
pub(crate) fn matches(
    program: &Program,
    m: &Match,
    at: Option<ValTypeId>,
    temps: &Temps<'_>,
) -> Result<bool, Halt> {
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
            let name = program.symbol(m.sym.ok_or_else(refuse)?);
            let variant = &**program.str(m.text);
            if let (Value::Bool(b), "Bool") = (subject, short_type_name(name)) {
                return Ok(variant == if *b { "True" } else { "False" });
            }
            if let Some(record) = subject.as_variant() {
                return Ok(record.variant_of(name) == Some(variant));
            }
            let own = run_time_name(subject);
            if let Some(embedded) = m.embeds {
                return Ok(*own == **program.symbol(embedded));
            }
            // A value of another `embeds` variant is that variant's value.
            match subject.as_record().is_some() && embeds(program, at, own) {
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
