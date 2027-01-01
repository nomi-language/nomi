//! The one kind of value for a thing of the host's that a program holds and
//! cannot look into: a task, the scope tasks run on, a compiled pattern.

use std::any::Any;
use std::fmt;

use crate::{short_type_name, Shared, Value};

/// What stands behind a [`Handle`]. Its own crate says what it is and reads
/// it back with [`Handle::get`].
pub trait Opaque: Any + Send + Sync {
    /// The run-time name of its type, `tasks.Task`.
    fn type_name(&self) -> &str;

    /// How it renders.
    fn text(&self) -> &str {
        short_type_name(self.type_name())
    }

    /// What it is compared and hashed by, when it is a value. Without one it
    /// is equal to itself alone.
    fn key(&self) -> Option<Value> {
        None
    }

    /// Gives up the values it holds, when nothing else holds it.
    fn take_values(&mut self) -> Vec<Value> {
        Vec::new()
    }
}

/// A shared reference to such a thing. Two are equal when they are of the
/// same one, or of two of one type with equal keys.
#[derive(Clone)]
pub struct Handle(Shared<Shared<dyn Opaque>>);

impl Handle {
    pub fn new(object: Shared<impl Opaque>) -> Handle {
        Handle(Shared::new(object))
    }

    pub fn type_name(&self) -> &str {
        self.0.type_name()
    }

    pub fn text(&self) -> &str {
        self.0.text()
    }

    /// [`Opaque::key`].
    pub fn key(&self) -> Option<Value> {
        self.0.key()
    }

    /// What it is of, when that is a `T`.
    pub fn get<T: Opaque>(&self) -> Option<Shared<T>> {
        let object: Shared<dyn Any + Send + Sync> = self.0.as_ref().clone();
        object.downcast().ok()
    }

    pub(crate) fn same(&self, other: &Handle) -> bool {
        Shared::ptr_eq(&*self.0, &*other.0)
    }

    pub(crate) fn is_last_holder(&self) -> bool {
        Shared::strong_count(&self.0) == 1 && Shared::strong_count(&*self.0) == 1
    }

    /// The values it holds, when this is the last reference to it.
    pub(crate) fn into_last_values(mut self) -> Vec<Value> {
        let object = Shared::get_mut(&mut self.0).and_then(Shared::get_mut);
        object.map_or_else(Vec::new, |object| object.take_values())
    }
}

impl fmt::Debug for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<handle {}>", self.type_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hash_key, Equality, Hashing, Leaves, Rendering, Step};

    struct Door(&'static str);

    impl Opaque for Door {
        fn type_name(&self) -> &str {
            self.0
        }
    }

    struct Nest(Value);

    impl Opaque for Nest {
        fn type_name(&self) -> &str {
            "m.Nest"
        }

        fn text(&self) -> &str {
            "<nest>"
        }

        fn take_values(&mut self) -> Vec<Value> {
            vec![std::mem::take(&mut self.0)]
        }
    }

    fn done<T, F>(step: Result<Step<T, F>, crate::Halt>) -> T {
        match step {
            Ok(Step::Done(answer)) => answer,
            _ => panic!("no impl takes part"),
        }
    }

    #[test]
    fn a_handle_is_its_object() {
        let door = || Handle::new(Shared::new(Door("m.Door")));
        let (a, b) = (door(), door());
        assert_eq!(a.get::<Door>().map(|d| d.0), Some("m.Door"));
        assert!(a.get::<Nest>().is_none());
        let [a, same, b] = [a.clone(), a, b].map(Value::Handle);
        let equal =
            |x: &Value, y: &Value| done(Equality::new(x.clone(), y.clone()).step(&(), None));
        assert!(equal(&a, &same));
        assert!(!equal(&a, &b));
        let hash = |x: &Value| done(Hashing::new(*hash_key(), x.clone()).step(&(), None));
        assert_eq!(hash(&a), hash(&same));
    }

    struct Keyed(&'static str, i64);

    impl Opaque for Keyed {
        fn type_name(&self) -> &str {
            self.0
        }

        fn key(&self) -> Option<Value> {
            Some(Value::Int(self.1.into()))
        }
    }

    #[test]
    fn handles_with_equal_keys_are_equal_and_hash_alike() {
        let keyed = |name, n| Value::Handle(Handle::new(Shared::new(Keyed(name, n))));
        let equal = |x: Value, y: Value| done(Equality::new(x, y).step(&(), None));
        assert!(equal(keyed("m.Door", 1), keyed("m.Door", 1)));
        assert!(!equal(keyed("m.Door", 1), keyed("m.Door", 2)));
        assert!(!equal(keyed("m.Door", 1), keyed("m.Gate", 1)));
        let hash = |x: Value| done(Hashing::new(*hash_key(), x).step(&(), None));
        assert_eq!(hash(keyed("m.Door", 1)), hash(keyed("m.Door", 1)));
        assert_ne!(hash(keyed("m.Door", 1)), hash(keyed("m.Door", 2)));
    }

    #[test]
    fn a_handle_renders_as_its_object_says() {
        let text = |handle| {
            let value = Value::Handle(handle);
            done(Rendering::new(Leaves::Display, value, ()).step(&(), None)).to_string()
        };
        assert_eq!(text(Handle::new(Shared::new(Door("m.Door")))), "Door");
        let nest = Handle::new(Shared::new(Nest(Value::Unit)));
        assert_eq!(text(nest), "<nest>");
    }

    #[test]
    fn handles_that_hold_each_other_are_freed_without_deep_calls() {
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            value = Value::Handle(Handle::new(Shared::new(Nest(value))));
        }
        let holder = crate::tuple(vec![value]);
        drop(holder);
    }
}
