//! The std types the engine reads and builds itself.

use std::cmp::Ordering;

use crate::desc::{Layout, TypeDesc, VariantDesc};
use crate::{Map, Record, Shared, Str, Value};

/// The run-time names of std's types.
pub const OPTION: &str = "option.Option";
pub const RESULT: &str = "results.Result";
pub const ORDERING: &str = "comparable.Ordering";
/// A struct of one field, a Map of its members to True.
pub const SET: &str = "sets.Set";
/// A struct of a `start`, a `stop` that is an Option, and `inclusive`.
pub const RANGE: &str = "ranges.Range";
/// What a program's boot is given.
pub const STARTUP: &str = "startup.Startup";

/// Builds the values of std's types that a native operation answers. They
/// name no instance, as the Go engine's do not.
#[derive(Debug)]
pub struct Prelude {
    option: Shared<TypeDesc>,
    result: Shared<TypeDesc>,
    ordering: Shared<TypeDesc>,
    set: Shared<TypeDesc>,
    range: Shared<TypeDesc>,
    startup: Shared<TypeDesc>,
}

impl Default for Prelude {
    fn default() -> Prelude {
        let carries = |name: &str| VariantDesc::positional(name.into(), false);
        let bare = |name: &str| VariantDesc::bare(name.into());
        let build = |name: &str, variants| {
            Shared::new(TypeDesc::enumeration(name.into(), Str::default(), variants))
        };
        let structure = |name: &str, fields: &[&str]| {
            let fields = fields.iter().map(|&f| f.into()).collect();
            let layout = Layout { fields };
            Shared::new(TypeDesc::structure(name.into(), Str::default(), layout))
        };
        Prelude {
            option: build(OPTION, vec![carries("Some"), bare("None")]),
            result: build(RESULT, vec![carries("Ok"), carries("Err")]),
            ordering: build(ORDERING, vec![bare("Less"), bare("Equal"), bare("Greater")]),
            set: structure(SET, &["items"]),
            range: structure(RANGE, &["start", "stop", "inclusive"]),
            startup: structure(STARTUP, &["env", "args", "scope"]),
        }
    }
}

impl Prelude {
    pub fn option(&self, value: Option<Value>) -> Value {
        match value {
            Some(v) => variant(&self.option, 0, vec![v]),
            None => variant(&self.option, 1, vec![]),
        }
    }

    pub fn ok(&self, value: Value) -> Value {
        variant(&self.result, 0, vec![value])
    }

    pub fn err(&self, value: Value) -> Value {
        variant(&self.result, 1, vec![value])
    }

    pub fn ordering(&self, order: Ordering) -> Value {
        let tag = match order {
            Ordering::Less => 0,
            Ordering::Equal => 1,
            Ordering::Greater => 2,
        };
        variant(&self.ordering, tag, vec![])
    }

    /// The Set of a Map's keys.
    pub fn set(&self, members: Map) -> Value {
        structure(&self.set, vec![Value::Map(members)])
    }

    pub fn range(&self, start: Value, stop: Option<Value>, inclusive: bool) -> Value {
        let stop = self.option(stop);
        structure(&self.range, vec![start, stop, Value::Bool(inclusive)])
    }

    pub fn startup(&self, env: Map, args: Value, scope: Value) -> Value {
        structure(&self.startup, vec![Value::Map(env), args, scope])
    }
}

/// The members of a Set, as the keys of a Map, or `None` for a record that
/// is no Set.
pub fn members(record: &Record) -> Option<&Map> {
    let items = (*record.desc().name == *SET).then(|| record.fields().first());
    items.flatten()?.as_map()
}

/// A tuple of these values.
pub fn tuple(slots: Vec<Value>) -> Value {
    structure(&Shared::new(TypeDesc::tuple(slots.len())), slots)
}

/// The structs and variants above fit by the way `Prelude::default` declares
/// them.
fn structure(desc: &Shared<TypeDesc>, fields: Vec<Value>) -> Value {
    Record::new(desc.clone(), fields).map_or(Value::Unit, Value::from)
}

fn variant(desc: &Shared<TypeDesc>, tag: usize, fields: Vec<Value>) -> Value {
    Record::variant(desc.clone(), tag, fields).map_or(Value::Unit, Value::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_value_is_its_variant() {
        let prelude = Prelude::default();
        let of = |value: Value, name: &str| {
            let record = value.as_variant().cloned();
            record.and_then(|r| r.variant_of(name).map(str::to_owned))
        };
        assert_eq!(
            of(prelude.option(Some(Value::Unit)), OPTION).as_deref(),
            Some("Some")
        );
        assert_eq!(of(prelude.option(None), OPTION).as_deref(), Some("None"));
        assert_eq!(of(prelude.ok(Value::Unit), RESULT).as_deref(), Some("Ok"));
        assert_eq!(of(prelude.err(Value::Unit), RESULT).as_deref(), Some("Err"));
        for order in [Ordering::Less, Ordering::Equal, Ordering::Greater] {
            assert_eq!(crate::rank(&prelude.ordering(order)), Some(order));
        }
        let of_set = prelude.set(Map::default());
        assert!(of_set
            .as_record()
            .and_then(|r| members(r))
            .is_some_and(Map::is_empty));
        let range = prelude.range(Value::Byte(1), None, false);
        let range = range.as_struct(RANGE).expect("three fields fit");
        assert!(range
            .field_named("stop")
            .is_some_and(|v| v.as_variant().is_some()));
        let startup = prelude.startup(Map::default(), Value::Unit, Value::Unit);
        assert!(startup.as_struct(STARTUP).is_some());
    }
}
