//! The std types the engine reads and builds itself.

use std::cmp::Ordering;

use crate::desc::{Layout, TypeDesc, VariantDesc};
use crate::{Map, Record, Shared, Str, Value, Values};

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

/// The structs of std's `assertions` that say how an assertion failed, by
/// what the report calls them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reported {
    Failure,
    /// A failed row of a `subtests` statement.
    Subtest,
    /// Where the name an assertion is about was defined.
    Binding,
    /// An operand.
    Value,
    /// What an `Assertable` says beside its reason.
    Detail,
    /// One observed value of a pipeline.
    Stage,
}

impl Reported {
    const ALL: [Reported; 6] = [
        Reported::Failure,
        Reported::Subtest,
        Reported::Binding,
        Reported::Value,
        Reported::Detail,
        Reported::Stage,
    ];

    /// The struct's run-time name.
    pub fn name(self) -> &'static str {
        match self {
            Reported::Failure => "assertions.AssertionFailure",
            Reported::Subtest => "assertions.SubtestFailure",
            Reported::Binding => "assertions.AssertionBinding",
            Reported::Value => "assertions.AssertionValue",
            Reported::Detail => "assertions.AssertionDetail",
            Reported::Stage => "assertions.AssertionPipelineStage",
        }
    }

    fn fields(self) -> &'static [&'static str] {
        match self {
            Reported::Failure => &[
                "line",
                "keyword",
                "expression",
                "reason",
                "actual",
                "binding",
                "values",
                "details",
                "subtests",
            ],
            Reported::Subtest => &["row", "failure"],
            Reported::Binding => &["name", "expression", "value", "pipeline"],
            Reported::Value => &["expression", "value", "pipeline"],
            Reported::Detail => &["label", "value"],
            Reported::Stage => &["expression", "value"],
        }
    }
}

/// Builds the values of std's types that a native operation answers. They
/// name no instance, as the Go engine's do not.
#[derive(Debug)]
pub struct Prelude {
    option: Shared<TypeDesc>,
    /// The values that carry nothing: each is one value, however often it is
    /// answered.
    none: Value,
    orderings: [Value; 3],
    result: Shared<TypeDesc>,
    ordering: Shared<TypeDesc>,
    set: Shared<TypeDesc>,
    range: Shared<TypeDesc>,
    startup: Shared<TypeDesc>,
    /// Indexed by [`Reported`].
    reported: [Shared<TypeDesc>; 6],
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
        let option = build(OPTION, vec![carries("Some"), bare("None")]);
        let ordering = build(ORDERING, vec![bare("Less"), bare("Equal"), bare("Greater")]);
        Prelude {
            none: variant(&option, 1, []),
            orderings: [0, 1, 2].map(|tag| variant(&ordering, tag, [])),
            option,
            ordering,
            result: build(RESULT, vec![carries("Ok"), carries("Err")]),
            set: structure(SET, &["items"]),
            range: structure(RANGE, &["start", "stop", "inclusive"]),
            startup: structure(STARTUP, &["env", "args", "scope"]),
            reported: Reported::ALL.map(|of| structure(of.name(), of.fields())),
        }
    }
}

impl Prelude {
    /// The names its types and their variants and fields have. A program
    /// that uses these strings for its own names finds a field or a variant
    /// of these types at the first look.
    pub fn names(&self) -> impl Iterator<Item = &Str> {
        let own = [
            &self.option,
            &self.result,
            &self.ordering,
            &self.set,
            &self.range,
        ];
        own.into_iter().flat_map(|desc| {
            let variants = desc.variants.iter().map(|v| &v.name);
            variants.chain(&desc.layout.fields).chain([&desc.name])
        })
    }

    pub fn option(&self, value: Option<Value>) -> Value {
        match value {
            Some(v) => variant(&self.option, 0, [v]),
            None => self.none.clone(),
        }
    }

    pub fn ok(&self, value: Value) -> Value {
        variant(&self.result, 0, [value])
    }

    pub fn err(&self, value: Value) -> Value {
        variant(&self.result, 1, [value])
    }

    pub fn ordering(&self, order: Ordering) -> Value {
        let [less, equal, greater] = &self.orderings;
        let order = match order {
            Ordering::Less => less,
            Ordering::Equal => equal,
            Ordering::Greater => greater,
        };
        order.clone()
    }

    /// The Set of a Map's keys.
    pub fn set(&self, members: Map) -> Value {
        structure(&self.set, [Value::Map(members)])
    }

    pub fn range(&self, start: Value, stop: Option<Value>, inclusive: bool) -> Value {
        let stop = self.option(stop);
        structure(&self.range, [start, stop, Value::Bool(inclusive)])
    }

    pub fn startup(&self, env: Map, args: Value, scope: Value) -> Value {
        structure(&self.startup, [Value::Map(env), args, scope])
    }

    /// A struct of std's `assertions`, from its fields in the order it
    /// declares them.
    pub fn reported(&self, of: Reported, fields: impl Into<Values>) -> Value {
        structure(&self.reported[of as usize], fields)
    }
}

/// The members of a Set, as the keys of a Map, or `None` for a record that
/// is no Set.
pub fn members(record: &Record) -> Option<&Map> {
    let items = (*record.desc().name == *SET).then(|| record.fields().first());
    items.flatten()?.as_map()
}

/// A tuple of these values.
pub fn tuple(slots: impl Into<Values>) -> Value {
    let slots = slots.into();
    Record::new(TypeDesc::tuple(slots.len()), slots).map_or(Value::Unit, Value::from)
}

/// The structs and variants above fit by the way `Prelude::default` declares
/// them.
fn structure(desc: &Shared<TypeDesc>, fields: impl Into<Values>) -> Value {
    Record::new(desc.clone(), fields).map_or(Value::Unit, Value::from)
}

fn variant(desc: &Shared<TypeDesc>, tag: usize, fields: impl Into<Values>) -> Value {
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
        for of in Reported::ALL {
            let fields = vec![Value::Unit; of.fields().len()];
            assert!(prelude.reported(of, fields).as_struct(of.name()).is_some());
        }
    }
}
