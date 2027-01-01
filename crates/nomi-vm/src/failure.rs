//! A failed assertion as the `AssertionFailure` a program holds, and back. A
//! program's value has no diff.

use nomi_report::{AssertionFailure, Binding, Detail, Observed, Stage, SubtestFailure};
use nomi_rt::{Halt, List, Prelude, Reported, Value, OPTION};

fn list<T>(items: &[T], value: impl Fn(&T) -> Value) -> Value {
    let items: Vec<Value> = items.iter().map(value).collect();
    Value::List(List::onto(items, List::EMPTY))
}

/// The value a program is given for a failure.
pub(crate) fn value(prelude: &Prelude, failure: &AssertionFailure) -> Value {
    let text = |text: &String| Value::string(text.as_str());
    let pipeline = |stages: &[Stage]| {
        list(stages, |stage| {
            let fields = vec![text(&stage.expr), text(&stage.value)];
            prelude.reported(Reported::Stage, fields)
        })
    };
    let actual = (!failure.actual.is_empty()).then(|| text(&failure.actual));
    let binding = failure.binding.as_ref().map(|b| {
        let fields = vec![
            text(&b.name),
            text(&b.expr),
            text(&b.value),
            pipeline(&b.pipeline),
        ];
        prelude.reported(Reported::Binding, fields)
    });
    let values = list(&failure.values, |row| {
        let fields = vec![text(&row.expr), text(&row.value), pipeline(&row.pipeline)];
        prelude.reported(Reported::Value, fields)
    });
    let details = list(&failure.details, |detail| {
        let fields = vec![text(&detail.label), text(&detail.value)];
        prelude.reported(Reported::Detail, fields)
    });
    let subtests = list(&failure.subtests, |sub| {
        let fields = vec![text(&sub.row), value(prelude, &sub.failure)];
        prelude.reported(Reported::Subtest, fields)
    });
    let fields = vec![
        Value::Int(failure.line.into()),
        text(&failure.keyword),
        text(&failure.expr),
        text(&failure.reason),
        prelude.option(actual),
        prelude.option(binding),
        values,
        details,
        subtests,
    ];
    prelude.reported(Reported::Failure, fields)
}

/// Whether a value is a failed assertion's.
pub(crate) fn is_failure(value: &Value) -> bool {
    value.as_struct(Reported::Failure.name()).is_some()
}

/// The failure a program's value says.
pub(crate) fn read(value: &Value) -> Result<AssertionFailure, Halt> {
    let failure = Fields::of(value, Reported::Failure.name())?;
    let pipeline = |fields: &Fields| {
        fields.list("pipeline", Reported::Stage.name(), |stage| {
            Ok(Stage {
                expr: stage.text("expression")?,
                value: stage.text("value")?,
            })
        })
    };
    let line = match failure.field("line")? {
        Value::Int(line) => line.saturated(),
        other => return Err(Halt::malformed(format!("the line {other:?}"))),
    };
    let binding = match failure.option("binding")? {
        Some(binding) => {
            let binding = Fields::of(&binding, Reported::Binding.name())?;
            Some(Binding {
                name: binding.text("name")?,
                expr: binding.text("expression")?,
                value: binding.text("value")?,
                pipeline: pipeline(&binding)?,
            })
        }
        None => None,
    };
    Ok(AssertionFailure {
        line,
        keyword: failure.text("keyword")?,
        expr: failure.text("expression")?,
        actual: failure.optional_text("actual")?.unwrap_or_default(),
        reason: failure.text("reason")?,
        binding,
        values: failure.list("values", Reported::Value.name(), |row| {
            Ok(Observed {
                expr: row.text("expression")?,
                value: row.text("value")?,
                pipeline: pipeline(row)?,
            })
        })?,
        details: failure.details()?,
        diff: None,
        subtests: failure.list("subtests", Reported::Subtest.name(), |sub| {
            Ok(SubtestFailure {
                row: sub.text("row")?,
                failure: read(sub.field("failure")?)?,
            })
        })?,
    })
}

/// A struct of std's `assertions`, to read.
pub(crate) struct Fields(Value);

impl Fields {
    pub(crate) fn of(value: &Value, name: &str) -> Result<Fields, Halt> {
        let fields = value.as_struct(name).map(|_| Fields(value.clone()));
        fields.ok_or_else(|| Halt::malformed(format!("{value:?} where {name} belongs")))
    }

    fn field(&self, name: &str) -> Result<&Value, Halt> {
        let record = self.0.as_record();
        let missing = || {
            let of = record.map(|record| &record.desc().name);
            Halt::malformed(format!("{:?} has no {name}", of.map_or("", |of| of)))
        };
        record
            .and_then(|record| record.field_named(name))
            .ok_or_else(missing)
    }

    pub(crate) fn text(&self, name: &str) -> Result<String, Halt> {
        text(self.field(name)?)
    }

    fn option(&self, name: &str) -> Result<Option<Value>, Halt> {
        let value = self.field(name)?;
        let variant = value
            .as_variant()
            .filter(|r| r.variant_of(OPTION).is_some());
        let variant = variant.ok_or_else(|| Halt::malformed(format!("{name} is {value:?}")))?;
        Ok(variant.payload().cloned())
    }

    pub(crate) fn optional_text(&self, name: &str) -> Result<Option<String>, Halt> {
        self.option(name)?.as_ref().map(text).transpose()
    }

    /// The rows an `Assertable` answered, or a failure kept of them.
    pub(crate) fn details(&self) -> Result<Vec<Detail>, Halt> {
        self.list("details", Reported::Detail.name(), |detail| {
            Ok(Detail {
                label: detail.text("label")?,
                value: detail.text("value")?,
            })
        })
    }

    fn list<T>(
        &self,
        name: &str,
        of: &str,
        read: impl Fn(&Fields) -> Result<T, Halt>,
    ) -> Result<Vec<T>, Halt> {
        let value = self.field(name)?;
        let wrong = || Halt::malformed(format!("{name} is {value:?}"));
        let items = value.as_list().ok_or_else(wrong)?;
        items
            .iter()
            .map(|item| read(&Fields::of(item, of)?))
            .collect()
    }
}

fn text(value: &Value) -> Result<String, Halt> {
    let wrong = || Halt::malformed(format!("{value:?} where a String belongs"));
    value.as_str().map(|s| s.to_string()).ok_or_else(wrong)
}
