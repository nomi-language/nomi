//! The std enums the engine reads and builds itself.

use crate::desc::{TypeDesc, VariantDesc};
use crate::{Record, Shared, Str, Value};

/// The run-time names of std's enums.
pub const OPTION: &str = "option.Option";
pub const RESULT: &str = "results.Result";
pub const ORDERING: &str = "comparable.Ordering";

/// Builds the Options and Results a native operation answers. They name no
/// instance, as the Go engine's do not.
#[derive(Debug)]
pub struct Prelude {
    option: Shared<TypeDesc>,
    result: Shared<TypeDesc>,
}

impl Default for Prelude {
    fn default() -> Prelude {
        let carries = |name: &str| VariantDesc::positional(name.into(), false);
        let build = |name: &str, variants| {
            Shared::new(TypeDesc::enumeration(name.into(), Str::default(), variants))
        };
        Prelude {
            option: build(
                OPTION,
                vec![carries("Some"), VariantDesc::bare("None".into())],
            ),
            result: build(RESULT, vec![carries("Ok"), carries("Err")]),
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
}

/// The variants above fit by the way `Prelude::default` declares them.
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
    }
}
