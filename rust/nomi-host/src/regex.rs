//! `Regex`, and what `String.captures` makes of its groups
//! (internal/stdregex, internal/stdstrings/captures.go,
//! internal/vm/captureshape.go), over the crate `nomi-regex`.

use nomi_regex::Regex;
use nomi_rt::{tuple, Halt, List, Opaque, Record, Shared, Str, TypeDesc, Value};

use crate::value::Tried;

/// A `Regex`, which is the value its pattern is.
pub(crate) struct Pattern(pub(crate) Regex);

impl Opaque for Pattern {
    fn type_name(&self) -> &str {
        "regex.Regex"
    }

    fn key(&self) -> Option<Value> {
        Some(Value::string(self.0.pattern()))
    }
}

/// `Regex.compile`.
pub(crate) fn compile(pattern: &str) -> Tried<Shared<Pattern>, String> {
    Tried(Regex::compile(pattern).map(|regex| Shared::new(Pattern(regex))))
}

/// `strings.capture_shape`: the groups of a match as the type of its regex's
/// captures, which `shape` says. `L` is the groups as they are, `U` is Unit,
/// and `S` and `M` are the one group, its text or its Option. After a `T`
/// each letter is a slot of a tuple. After an `R` each `name:letter` is a
/// field of an anonymous struct, whose group is the one the regex names so.
pub(crate) fn shaped(groups: &Value, shape: &str, regex: Shared<Pattern>) -> Result<Value, Halt> {
    let wrong = || Halt::malformed(format!("capture shape {shape} of {groups:?}"));
    let list = groups.as_list().ok_or_else(wrong)?;
    let part = |i: usize, part: u8| {
        let group = list.skip(i).and_then(List::first).ok_or_else(wrong)?;
        if part == b'M' {
            return Ok(group.clone());
        }
        let text = group.as_variant().and_then(|r| r.payload());
        text.cloned().ok_or_else(wrong)
    };
    let field = |field: &str| {
        let (name, letter) = field.split_once(':').ok_or_else(wrong)?;
        let mut names = regex.0.group_names().iter();
        let at = names.position(|n| n == name).ok_or_else(wrong)?;
        match letter.as_bytes() {
            [letter] => Ok((name.to_owned(), part(at, *letter)?)),
            _ => Err(wrong()),
        }
    };
    match shape.as_bytes() {
        b"L" => Ok(groups.clone()),
        b"U" => Ok(Value::Unit),
        [one @ (b'S' | b'M')] => part(0, *one),
        [b'T', parts @ ..] => {
            let parts = parts.iter().enumerate().map(|(i, &letter)| part(i, letter));
            Ok(tuple(parts.collect::<Result<Vec<_>, _>>()?))
        }
        [b'R', ..] => {
            let fields = shape[1..].split(',').map(field);
            let mut fields: Vec<(String, Value)> = fields.collect::<Result<_, _>>()?;
            // An anonymous struct's fields are in the order of their names.
            fields.sort_by(|(a, _), (b, _)| a.cmp(b));
            let (names, values): (Vec<_>, Vec<_>) = fields.into_iter().unzip();
            let desc = TypeDesc::anonymous(names.into_iter().map(Str::from).collect());
            let made = Record::new(Shared::new(desc), values);
            made.map(Value::from).ok_or_else(wrong)
        }
        _ => Err(wrong()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Answer;

    #[test]
    fn a_matchs_groups_take_the_shape_of_the_captures() {
        let regex = compile("(?P<b>x)(?P<a>y)?")
            .0
            .unwrap_or_else(|e| panic!("{e}"));
        let groups = vec![Some("x"), None].answer();
        let shape = |shape| shaped(&groups, shape, regex.clone());
        let text = |v: Result<Value, Halt>| v.map(|v| format!("{v:?}"));
        assert_eq!(text(shape("U")), Ok(format!("{:?}", Value::Unit)));
        assert_eq!(text(shape("S")), Ok(format!("{:?}", Value::string("x"))));
        let fields = |v: Value| v.as_record().map(|r| r.fields().len());
        assert_eq!(shape("TSM").map(fields), Ok(Some(2)));
        let named = shape("Rb:S,a:M").unwrap_or_default();
        let named = named.as_record();
        let b = named
            .and_then(|r| r.field_named("b"))
            .and_then(Value::as_str);
        assert_eq!(b.map(|s| &**s), Some("x"));
        for wrong in ["TSS", "TSMM", "Rc:S", "Ra:S", "Rb:SS", "Rb", "X", ""] {
            assert!(matches!(shape(wrong), Err(Halt::Malformed(_))), "{wrong}");
        }
    }
}
