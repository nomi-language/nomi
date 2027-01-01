//! A value as a debugger's tree of variables shows it: one line of text, the
//! name of its type, and its parts, which are read when somebody asks for them.
//! It is made of the value alone and runs no code of the program.

use std::fmt;

use nomi_rt::{members, short_type_name, Record, RecordKind, Shared, Value, VariantShape};

use crate::program::Program;
use crate::render::row_text;

/// How many parts a value's text may name, those of its parts counted. A
/// larger value reads as its type and its size.
const NAMED: usize = 200;

/// What the items of a tuple are read by. One past them has only its place.
const ORDINALS: [&str; 20] = [
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
];

/// A value that a debugger shows.
#[derive(Clone)]
pub struct Inspected {
    /// It names the functions.
    program: Shared<Program>,
    what: What,
}

#[derive(Clone, Debug)]
enum What {
    Value(Value),
    /// An entry of a Map whose key does not read well as a name.
    Entry(Value, Value),
}

impl fmt::Debug for Inspected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

/// One part of a value.
#[derive(Clone, Debug)]
pub struct Child {
    /// A field's name, a tuple's ordinal, a Map's key, or `[0]`.
    pub name: String,
    pub value: Inspected,
}

impl Inspected {
    pub(crate) fn new(program: &Shared<Program>, value: &Value) -> Inspected {
        Inspected {
            program: program.clone(),
            what: What::Value(value.unboxed().clone()),
        }
    }

    /// The value, unless it is an entry of a Map, which is two.
    pub(crate) fn value(&self) -> Option<&Value> {
        match &self.what {
            What::Value(value) => Some(value),
            What::Entry(..) => None,
        }
    }

    fn of(&self, value: &Value) -> Inspected {
        Inspected::new(&self.program, value)
    }

    fn row_text(&self, value: &Value) -> String {
        match row_text(&self.program, value.clone()) {
            Ok(text) => text.to_string(),
            // A value that no program makes.
            Err(_) => format!("<{}>", value.kind()),
        }
    }

    /// The name of the value's type at run time, without its module: `Int`,
    /// `Point`, `Tuple`, `Record` for an anonymous one, and `Entry` for an
    /// entry of a Map.
    pub fn type_name(&self) -> String {
        let value = match &self.what {
            What::Entry(..) => return "Entry".to_owned(),
            What::Value(value) => value,
        };
        let name = match value {
            Value::Unit => "Unit",
            Value::Bool(_) => "Bool",
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Byte(_) => "Byte",
            Value::Decimal(_) => "Decimal",
            Value::String(_) => "String",
            Value::Bytes(_) => "Bytes",
            Value::List(_) => "List",
            Value::Vector(_) => "Vector",
            Value::Map(_) => "Map",
            Value::Function(_) => "Function",
            Value::Seq(seq) => match seq.source() {
                Some(source) => return self.of(source).type_name(),
                None => "Iter",
            },
            Value::Handle(handle) => short_type_name(handle.type_name()),
            Value::Skip | Value::Stop(_) => "Value",
            value => match value.as_record().map(Record::desc) {
                Some(desc) => match desc.kind {
                    RecordKind::Tuple => "Tuple",
                    RecordKind::Anon => "Record",
                    _ => &desc.short,
                },
                None => "Value",
            },
        };
        name.to_owned()
    }

    /// The value on one line, as a row of a failed test's report writes it,
    /// or the type and the size of one with many parts.
    pub fn text(&self) -> String {
        let value = match &self.what {
            What::Entry(key, value) => {
                return format!("{}: {}", self.row_text(key), self.of(value).text());
            }
            What::Value(value) => value,
        };
        let mut left = NAMED;
        if self.is_named_within(&mut left) {
            return self.row_text(value);
        }
        let size = self.len();
        let items = if size == 1 { "item" } else { "items" };
        format!("{} ({size} {items})", self.type_name())
    }

    /// The whole value on one line, however many parts it has.
    pub fn whole(&self) -> String {
        match &self.what {
            What::Entry(key, value) => format!("{}: {}", self.row_text(key), self.row_text(value)),
            What::Value(value) => self.row_text(value),
        }
    }

    /// What a String holds.
    pub fn characters(&self) -> Option<String> {
        match &self.what {
            What::Value(value) => value.as_str().map(|text| text.to_string()),
            What::Entry(..) => None,
        }
    }

    /// Whether the value and all its parts are no more than `left`, which
    /// this takes them off.
    fn is_named_within(&self, left: &mut usize) -> bool {
        let Some(after) = left.checked_sub(1) else {
            return false;
        };
        *left = after;
        // An entry counts as one part, whatever it holds.
        let size = match &self.what {
            What::Entry(..) => 0,
            What::Value(_) => self.len(),
        };
        let parts = || self.children(0, size).into_iter();
        size == 0 || size <= *left && parts().all(|part| part.value.is_named_within(left))
    }

    /// How many parts it has. A lazy sequence has none: a debugger never runs
    /// one.
    pub fn len(&self) -> usize {
        let value = match &self.what {
            What::Entry(..) => return 2,
            What::Value(value) => value,
        };
        match value {
            Value::List(items) => items.len(),
            Value::Vector(items) => items.len(),
            Value::Map(map) => map.len(),
            Value::Seq(seq) => seq.source().map_or(0, |s| self.of(s).len()),
            value => match value.as_record() {
                Some(record) => match (members(record), named_tuple(record)) {
                    (Some(members), _) => members.len(),
                    (_, Some(items)) => items.fields().len(),
                    _ => record.fields().len(),
                },
                None => 0,
            },
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `count` of its parts from `start` on, and fewer at the end.
    pub fn children(&self, start: usize, count: usize) -> Vec<Child> {
        let end = self.len().min(start.saturating_add(count));
        let range = start..end;
        let child = |name: String, value: &Value| Child {
            name,
            value: self.of(value),
        };
        let at = |i: usize| format!("[{i}]");
        let value = match &self.what {
            What::Entry(key, value) => {
                let parts = [("key", key), ("value", value)].into_iter();
                let parts = parts.map(|(name, value)| child(name.to_owned(), value));
                return parts.skip(start).take(count).collect();
            }
            What::Value(value) => value,
        };
        match value {
            Value::List(items) => {
                let items = items.iter().enumerate().skip(start).take(range.len());
                items.map(|(i, item)| child(at(i), item)).collect()
            }
            Value::Vector(items) => {
                let item = |i| Some(child(at(i), items.get(i)?));
                range.filter_map(item).collect()
            }
            Value::Map(map) => {
                let entry = |i| {
                    let (key, value) = map.entry(i)?;
                    Some(match reads_as_a_name(key) {
                        true => child(self.row_text(key), value),
                        false => Child {
                            name: at(i),
                            value: Inspected {
                                program: self.program.clone(),
                                what: What::Entry(key.clone(), value.clone()),
                            },
                        },
                    })
                };
                range.filter_map(entry).collect()
            }
            Value::Seq(seq) => match seq.source() {
                Some(source) => self.of(source).children(start, count),
                None => Vec::new(),
            },
            value => {
                let Some(record) = value.as_record() else {
                    return Vec::new();
                };
                if let Some(members) = members(record) {
                    let member = |i| Some(child(at(i), members.entry(i)?.0));
                    return range.filter_map(member).collect();
                }
                let tuple = named_tuple(record);
                let record = tuple.unwrap_or(record);
                let field = |i| Some(child(field_name(record, i), record.fields().get(i)?));
                range.filter_map(field).collect()
            }
        }
    }
}

/// What a program reads a record's field by.
fn field_name(record: Record<'_>, at: usize) -> String {
    let desc = record.desc();
    let fields = match (desc.kind, record.variant_desc()) {
        (RecordKind::Tuple, _) => {
            let ordinal = ORDINALS.get(at).map(|name| (*name).to_owned());
            return ordinal.unwrap_or_else(|| format!("[{at}]"));
        }
        (_, Some(variant)) if variant.shape == VariantShape::Fields => &variant.layout.fields,
        (RecordKind::Enum | RecordKind::Distinct, _) => return at.to_string(),
        _ => &desc.layout.fields,
    };
    let name = fields.get(at).map_or("", |name| name);
    match name {
        "" => at.to_string(),
        name => name.to_owned(),
    }
}

/// The tuple that a named tuple holds, whose items a program reads as the
/// named tuple's own.
fn named_tuple(record: Record<'_>) -> Option<Record<'_>> {
    match (record.desc().kind, record.fields()) {
        (RecordKind::Distinct, [inner]) => {
            let inner = inner.unboxed().as_record()?;
            Some(inner).filter(|inner| inner.desc().kind == RecordKind::Tuple)
        }
        _ => None,
    }
}

fn reads_as_a_name(key: &Value) -> bool {
    matches!(
        key,
        Value::Int(_)
            | Value::Float(_)
            | Value::Bool(_)
            | Value::String(_)
            | Value::Decimal(_)
            | Value::Byte(_)
    )
}

#[cfg(test)]
mod tests {
    use nomi_rt::{tuple, Layout, List, TypeDesc, VariantDesc, Vector};

    use super::*;
    use crate::testing::Build;

    fn inspected(value: &Value) -> Inspected {
        Inspected::new(&Build::new().program(), value)
    }

    fn list_of(items: Vec<Value>) -> Inspected {
        inspected(&Value::List(List::onto(items, List::EMPTY)))
    }

    fn int(n: i64) -> Value {
        Value::Int(n.into())
    }

    fn names(of: &Inspected) -> Vec<String> {
        let parts = of.children(0, usize::MAX).into_iter();
        parts
            .map(|part| format!("{} = {}", part.name, part.value.text()))
            .collect()
    }

    fn record(desc: TypeDesc, fields: Vec<Value>) -> Value {
        Value::from(Record::new(Shared::new(desc), fields).unwrap())
    }

    #[test]
    fn a_list_has_its_elements_a_page_at_a_time() {
        let list = list_of((0..5).map(int).collect());
        assert_eq!(list.text(), "[0, 1, 2, 3, 4]");
        assert_eq!((list.type_name().as_str(), list.len()), ("List", 5));
        let page: Vec<String> = list.children(3, 10).into_iter().map(|c| c.name).collect();
        assert_eq!(page, ["[3]", "[4]"]);
    }

    #[test]
    fn a_large_value_reads_as_its_size() {
        assert_eq!(
            list_of((0..300).map(int).collect()).text(),
            "List (300 items)"
        );
        let nested = list_of(vec![Value::Vector((0..300).map(int).collect::<Vector>())]);
        assert_eq!(nested.text(), "List (1 item)");
        // The list, and 199 elements.
        assert!(list_of((0..199).map(int).collect())
            .text()
            .starts_with("[0, "));
        assert_eq!(
            list_of((0..200).map(int).collect()).text(),
            "List (200 items)"
        );
    }

    #[test]
    fn a_records_fields_have_the_names_a_program_reads_them_by() {
        let layout = |names: &[&str]| Layout {
            fields: names.iter().map(|&n| n.into()).collect(),
        };
        let point = TypeDesc::structure("m.Point".into(), "".into(), layout(&["y", "x"]));
        let point = inspected(&record(point, vec![int(1), int(2)]));
        assert_eq!(point.type_name(), "Point");
        assert_eq!(names(&point), ["y = 1", "x = 2"]);

        let pair = tuple(vec![int(1), Value::string("a")]);
        assert_eq!(names(&inspected(&pair)), ["first = 1", "second = \"a\""]);
        let at = TypeDesc::distinct("m.At".into(), "".into(), true);
        let at = inspected(&record(at, vec![pair]));
        assert_eq!((at.type_name().as_str(), names(&at).len()), ("At", 2));
        let id = TypeDesc::distinct("m.Id".into(), "".into(), false);
        assert_eq!(names(&inspected(&record(id, vec![int(7)]))), ["0 = 7"]);
    }

    #[test]
    fn a_variant_has_its_payload() {
        let variants = vec![
            VariantDesc::bare("Dot".into()),
            VariantDesc::positional("Circle".into(), false),
            VariantDesc::fields(
                "Rect".into(),
                Layout {
                    fields: vec!["w".into()],
                },
            ),
        ];
        let desc = TypeDesc::enumeration("m.Shape".into(), "".into(), variants);
        let desc = Shared::new(desc);
        let shape = |tag, fields: Vec<Value>| {
            let record = Record::variant(desc.clone(), tag, fields).unwrap();
            inspected(&Value::from(record))
        };
        assert!(shape(0, vec![]).is_empty());
        assert_eq!(names(&shape(1, vec![int(5)])), ["0 = 5"]);
        let rect = shape(2, vec![int(5)]);
        assert_eq!(
            (names(&rect), rect.text()),
            (vec!["w = 5".to_owned()], "Rect{w: 5}".to_owned())
        );
        assert_eq!(rect.type_name(), "Shape");
    }
}
