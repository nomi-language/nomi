//! What a client passes to a tool.

use serde_json::{json, Map, Value};

/// The arguments of one call, by their names. A `null` is one that is not
/// there.
pub struct Arguments(Map<String, Value>);

impl Arguments {
    pub fn of(given: &Value) -> Result<Arguments, String> {
        match given {
            Value::Null => Ok(Arguments(Map::new())),
            Value::Object(given) => Ok(Arguments(given.clone())),
            _ => Err("the arguments are not an object".to_string()),
        }
    }

    fn get<T>(
        &self,
        name: &str,
        what: &str,
        read: impl Fn(&Value) -> Option<T>,
    ) -> Result<Option<T>, String> {
        let given = self.0.get(name).filter(|x| !x.is_null());
        let read = |x| read(x).ok_or_else(|| format!("`{name}` is not {what}: {x}"));
        given.map(read).transpose()
    }

    pub fn text(&self, name: &str) -> Result<Option<String>, String> {
        self.get(name, "a string", |x| x.as_str().map(String::from))
    }

    /// The whole number `name`, or 0.
    pub fn number(&self, name: &str) -> Result<i64, String> {
        let given = self.get(name, "a whole number", Value::as_i64)?;
        Ok(given.unwrap_or_default())
    }

    pub fn flag(&self, name: &str) -> Result<bool, String> {
        let given = self.get(name, "true or false", Value::as_bool)?;
        Ok(given.unwrap_or_default())
    }
}

/// The schema of a tool's arguments: which it needs, and what each is.
pub fn schema(required: &[&str], properties: &[(&str, &str, &str)]) -> Value {
    let mut all = Map::new();
    for (name, kind, description) in properties {
        let property = json!({"type": kind, "description": description});
        all.insert(name.to_string(), property);
    }
    let required = match required {
        [] => Value::Null,
        names => json!(names),
    };
    json!({"type": "object", "properties": all, "required": required})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_call_passes() {
        let given = json!({"text": "a", "line": 3, "half": 1.5, "all": true, "none": null});
        let given = Arguments::of(&given).unwrap();
        assert_eq!(given.text("text"), Ok(Some("a".to_string())));
        assert_eq!(given.text("none"), Ok(None));
        assert_eq!(given.number("line"), Ok(3));
        assert_eq!(given.number("missing"), Ok(0));
        assert_eq!(given.flag("all"), Ok(true));
        assert_eq!(
            given.number("half"),
            Err("`half` is not a whole number: 1.5".to_string())
        );
        assert!(given.text("line").is_err() && given.flag("text").is_err());
        assert!(Arguments::of(&json!([])).is_err());
        assert!(Arguments::of(&Value::Null).is_ok());
    }
}
