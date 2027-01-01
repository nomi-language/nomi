//! What a program shows, as text: each value as Nomi writes it.
//!
//! The recorded frames of the site are this text, and the page's script reads
//! it back to draw it.

use nomi_num::float::format_float;
use nomi_rt::{List, RecordKind, Value, VariantShape};
use nomi_text::quote::quote;

/// A frame: its stage on the first line, and then each step on its own.
pub fn frame(width: &Value, height: &Value, steps: &List) -> String {
    let (width, height) = (value(width), value(height));
    format!(
        "Stage{{width: {width}, height: {height}}}\n{}",
        lines(steps)
    )
}

/// Each value of a list on a line of its own.
pub fn lines(list: &List) -> String {
    list.iter().map(|x| value(x) + "\n").collect()
}

pub fn value(of: &Value) -> String {
    let joined = |all: Vec<String>| all.join(", ");
    match of.unboxed() {
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Float(x) => format_float(*x),
        Value::String(s) => quote(s.as_bytes()),
        Value::List(list) => format!("[{}]", joined(list.iter().map(value).collect())),
        other => {
            let Some(record) = other.as_record() else {
                // No step and no voice holds another kind.
                return other.kind().to_string();
            };
            let fields = record.fields().iter().map(value);
            let desc = record.desc();
            let (name, shape) = match record.variant_desc() {
                Some(x) => (&*x.name, x.shape),
                None => (&*desc.short, VariantShape::Fields),
            };
            if desc.kind == RecordKind::Tuple {
                return format!("({})", joined(fields.collect()));
            }
            match shape {
                VariantShape::Bare => name.to_string(),
                VariantShape::Embedded => joined(fields.collect()),
                VariantShape::Positional => format!("{name}({})", joined(fields.collect())),
                VariantShape::Fields => {
                    let names = record.layout().fields.iter();
                    let fields = names
                        .zip(fields)
                        .map(|(name, x)| format!("{}: {x}", &**name));
                    format!("{name}{{{}}}", joined(fields.collect()))
                }
            }
        }
    }
}
