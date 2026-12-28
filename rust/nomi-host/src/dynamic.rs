//! `dynamic.Dynamic` (rt/dynamicops.go, rt/dynamicequal.go): a value of
//! unknown shape, which is a `Json` behind a handle.

use std::sync::OnceLock;

use nomi_num::{float, Int};
use nomi_rt::{hash_key, Halt, Handle, Hashing, List, Map, Opaque, Shared, Step, Value};
use nomi_text::quote::quote;

use crate::json::{self, put};
use crate::value::{structure, Answer, Enum, Tried, CARRIES};

pub(crate) struct Dynamic {
    json: Value,
    /// How it renders, once something has asked.
    text: OnceLock<String>,
}

/// Two are equal when their contents are. An Int never equals a Float.
impl Opaque for Dynamic {
    fn type_name(&self) -> &str {
        "dynamic.Dynamic"
    }

    fn text(&self) -> &str {
        self.text.get_or_init(|| {
            let text = json::write(&self.json, &json::INSPECT);
            text.unwrap_or_else(|halt| format!("<{halt:?}>"))
        })
    }

    fn key(&self) -> Option<Value> {
        Some(self.json.clone())
    }

    fn take_values(&mut self) -> Vec<Value> {
        vec![std::mem::take(&mut self.json)]
    }
}

/// A `dynamic.Error`: where the value is not what was wanted.
pub(crate) struct Error {
    /// The step that did not go through, when a step was taken.
    path: Option<Segment>,
    expected: String,
    got: String,
}

enum Segment {
    Field(String),
    Index(i64),
}

impl Answer for Segment {
    fn answer(self) -> Value {
        const SEGMENT: Enum = Enum {
            name: "dynamic.PathSegment",
            variants: &[("Field", CARRIES), ("Index", CARRIES)],
        };
        match self {
            Segment::Field(name) => SEGMENT.make("Field", vec![name.answer()]),
            Segment::Index(at) => SEGMENT.make("Index", vec![at.answer()]),
        }
    }
}

impl Answer for Error {
    fn answer(self) -> Value {
        let path: Vec<Segment> = self.path.into_iter().collect();
        let fields = [
            ("path", path.answer()),
            ("expected", self.expected.answer()),
            ("got", self.got.answer()),
        ];
        structure("dynamic.Error", fields)
    }
}

type Read<T> = Tried<T, Error>;

/// `Json.to_dynamic`.
pub(crate) fn of(json: &Value) -> Shared<Dynamic> {
    Shared::new(Dynamic {
        json: json.clone(),
        text: OnceLock::new(),
    })
}

fn error<T>(path: Option<Segment>, expected: impl Into<String>, got: String) -> Read<T> {
    let expected = expected.into();
    Tried(Err(Error {
        path,
        expected,
        got,
    }))
}

impl Dynamic {
    /// What the `Json` carries, and nothing for `Null`.
    fn payload(&self) -> Option<&Value> {
        self.json.as_variant()?.payload()
    }

    fn list(&self) -> Option<&List> {
        self.payload()?.as_list()
    }

    fn dict(&self) -> Option<&Map> {
        self.payload()?.as_map()
    }

    /// The value of a dict's key. A Dynamic is built from a tree, so finding a
    /// key needs no index of its own.
    fn entry(&self, name: &str) -> Option<&Value> {
        let found = |key: &Value| key.as_str().is_some_and(|key| **key == *name);
        let mut entries = self.dict()?.iter();
        entries.find(|(key, _)| found(key)).map(|(_, value)| value)
    }

    /// The name of its kind.
    fn kind(&self) -> String {
        let name = match self.payload() {
            None => "Null",
            Some(Value::Bool(_)) => "Bool",
            Some(Value::Float(_)) => "Float",
            Some(Value::Int(n)) if n.as_i64().is_none() => json::BIG_INT,
            Some(Value::Int(_)) => "Int",
            Some(Value::String(_)) => "String",
            Some(Value::List(_)) => "List",
            Some(_) => "Dict",
        };
        name.to_owned()
    }

    /// An extractor, which reads the payload with `read`.
    fn read<T>(&self, wanted: &str, read: impl FnOnce(&Value) -> Option<T>) -> Read<T> {
        match self.payload().and_then(read) {
            Some(value) => Tried(Ok(value)),
            None => error(None, wanted, self.kind()),
        }
    }

    pub(crate) fn field(&self, name: &str) -> Read<Shared<Dynamic>> {
        let path = || Some(Segment::Field(name.to_owned()));
        let quoted = quote(name.as_bytes());
        match self.entry(name) {
            Some(value) => Tried(Ok(of(value))),
            None if self.dict().is_none() => error(path(), "object", self.kind()),
            None => error(
                path(),
                format!("object with field {quoted}"),
                format!("object without field {quoted}"),
            ),
        }
    }

    pub(crate) fn index(&self, at: &Int) -> Read<Shared<Dynamic>> {
        let at = at.saturated();
        let path = Some(Segment::Index(at));
        let Some(list) = self.list() else {
            return error(path, "list", self.kind());
        };
        let found = usize::try_from(at).ok().and_then(|at| list.skip(at));
        match found.and_then(List::first) {
            Some(value) => Tried(Ok(of(value))),
            // Go's sum of 64 bits wraps.
            None => error(
                path,
                format!("list with at least {} elements", at.wrapping_add(1)),
                format!("list with {} elements", list.len()),
            ),
        }
    }

    pub(crate) fn path(&self, dotted: &str) -> Read<Shared<Dynamic>> {
        if dotted.is_empty() {
            return error(None, "non-empty dotted path", "empty string".into());
        }
        let mut at = of(&self.json);
        for name in dotted.split('.') {
            if name.is_empty() {
                let got = format!("empty segment in {}", quote(dotted.as_bytes()));
                return error(None, "non-empty path segments", got);
            }
            at = match at.field(name) {
                Tried(Ok(next)) => next,
                wrong => return wrong,
            };
        }
        Tried(Ok(at))
    }

    pub(crate) fn as_string(&self) -> Read<Value> {
        self.read("String", |v| v.as_str().map(|_| v.clone()))
    }

    /// An Int, or a Float without a fraction.
    pub(crate) fn as_int(&self) -> Read<Int> {
        match self.payload() {
            Some(Value::Float(x)) if !x.is_finite() => error(None, "Int", "Float (NaN/Inf)".into()),
            Some(Value::Float(x)) if x.fract() != 0.0 => {
                error(None, "Int", "Float with fractional part".into())
            }
            _ => self.read("Int", |v| match v {
                Value::Int(n) => Some(n.clone()),
                Value::Float(x) => float::to_int(*x),
                _ => None,
            }),
        }
    }

    /// A Float, or an Int of 64 bits.
    pub(crate) fn as_float(&self) -> Read<f64> {
        self.read("Float", |v| match v {
            Value::Float(x) => Some(*x),
            Value::Int(n) => n.as_i64().map(|n| n as f64),
            _ => None,
        })
    }

    pub(crate) fn as_bool(&self) -> Read<bool> {
        self.read("Bool", Value::as_bool)
    }

    pub(crate) fn as_list(&self) -> Read<Vec<Shared<Dynamic>>> {
        self.read("List", |v| Some(v.as_list()?.iter().map(of).collect()))
    }

    /// A Map in the order of its keys.
    pub(crate) fn as_dict(&self) -> Result<Read<Value>, Halt> {
        let Some(dict) = self.dict() else {
            return Ok(error(None, "Dict", self.kind()));
        };
        let mut map = Map::default();
        for (key, value) in json::sorted(dict) {
            map = put(map, key.clone(), of(value).answer())?;
        }
        Ok(Tried(Ok(Value::Map(map))))
    }

    pub(crate) fn is_null(&self) -> bool {
        self.payload().is_none()
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }
}

/// `Dynamic.hash`: what a Map hashes one to.
pub(crate) fn hash(dynamic: Shared<Dynamic>) -> Result<i64, Halt> {
    let handle = Value::Handle(Handle::new(dynamic));
    match Hashing::new(*hash_key(), handle).step(&(), None)? {
        Step::Done(hash) => Ok(hash as i64),
        Step::Call(never, _) => match never {},
    }
}
