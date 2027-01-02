//! Memory that serves again.
//!
//! A program makes records and list cells all the time and frees as many. So
//! a thread keeps those that it frees, empty, and makes the next ones in them.
//! What one of them was made for does not matter, only its size. The system's
//! allocator has the rest: the first of each, and those past [`KEPT`].

use std::cell::RefCell;
use std::thread::LocalKey;

use crate::Shared;

/// How many bytes a thread keeps of one size.
const KEPT: usize = 1 << 20;

/// What one thread keeps of a size.
pub type Spares<T> = RefCell<Vec<Shared<T>>>;

/// Something whose memory serves again.
pub trait Spare: Sized + 'static {
    /// Those that this thread keeps, or `None` for what is not kept.
    fn spares() -> Option<&'static LocalKey<Spares<Self>>>;

    /// What `fill` makes of one that holds nothing: a spare one, or `new` in
    /// memory of its own.
    #[inline(always)]
    fn filled<E>(
        new: impl Fn() -> Self,
        mut fill: impl FnMut(&mut Self) -> Result<(), E>,
    ) -> Result<Shared<Self>, E> {
        loop {
            let spare = Self::spares().and_then(|spares| {
                // A thread that ends has none any more.
                let spare = spares.try_with(|spares| spares.try_borrow_mut().ok()?.pop());
                spare.ok().flatten()
            });
            let mut empty = spare.unwrap_or_else(|| Shared::new(new()));
            // Nothing else holds it, so this is always the first one.
            if let Some(own) = Shared::get_mut(&mut empty) {
                fill(own)?;
                return Ok(empty);
            }
        }
    }

    /// Keeps one that holds nothing, and that nothing else holds.
    #[inline(always)]
    fn keep(this: Shared<Self>) {
        if let Some(spares) = Self::spares() {
            // What is not taken is freed here.
            let _ = spares.try_with(|spares| {
                if let Ok(mut spares) = spares.try_borrow_mut() {
                    if spares.len() < KEPT / size_of::<Self>() {
                        spares.push(this);
                    }
                }
            });
        }
    }
}

/// Where a thread keeps those of a size.
macro_rules! spares {
    ($of:ty) => {{
        thread_local! {
            static SPARES: $crate::spare::Spares<$of> = const { std::cell::RefCell::new(Vec::new()) };
        }
        Some(&SPARES)
    }};
}

pub(crate) use spares;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::Cell;
    use crate::{Layout, List, Record, Str, TypeDesc, Value};

    fn record(names: &[&str], fields: Vec<Value>) -> Value {
        let fields_of = names.iter().map(|&name| name.into()).collect();
        let layout = Layout { fields: fields_of };
        let desc = TypeDesc::structure("m.R".into(), Str::default(), layout);
        Record::new(Shared::new(desc), fields).unwrap()
    }

    /// The first field of a record, or element of a List.
    fn first(value: &Value) -> &Value {
        match value.as_list() {
            Some(xs) => xs.first().unwrap(),
            None => &value.as_record().unwrap().fields()[0],
        }
    }

    fn place(value: &Value) -> *const Value {
        first(value)
    }

    fn text(n: i64) -> Value {
        Value::string(format!("text {n}"))
    }

    #[test]
    fn a_record_is_made_where_one_of_its_size_was_freed() {
        let old = record(&["a", "b", "c"], vec![text(1), text(2), text(3)]);
        let at = place(&old);
        old.free();
        let new = record(
            &["d", "e", "f", "g"],
            vec![text(4), text(5), text(6), text(7)],
        );
        assert_eq!(place(&new), at);
        let fields = new.as_record().unwrap();
        assert_eq!(
            format!("{:?}", fields.fields()),
            r#"["text 4", "text 5", "text 6", "text 7"]"#
        );
        assert!(fields.field_named("a").is_none());
        let other = record(&["a", "b", "c"], vec![text(1), text(2), text(3)]);
        assert_ne!(place(&other), at);
    }

    #[test]
    fn what_something_else_holds_is_no_spare() {
        for value in [
            record(&["a"], vec![text(1)]),
            Value::List(List::cons(text(1), List::EMPTY)),
        ] {
            let other = value.clone();
            let at = place(&value);
            value.free();
            let new = match other.as_list() {
                Some(_) => Value::List(List::cons(text(2), List::EMPTY)),
                None => record(&["a"], vec![text(2)]),
            };
            assert_ne!(place(&new), at);
            assert_eq!(format!("{:?}", first(&other)), r#""text 1""#);
        }
    }

    #[test]
    fn a_thread_keeps_no_more_than_its_share() {
        let count = |n: i64| {
            let items = (0..n).map(|n| Value::Int(n.into()));
            Value::List(items.fold(List::EMPTY, |rest, item| List::cons(item, rest)))
        };
        // More cells than it may keep, each freed alone.
        let most = KEPT / size_of::<Cell>();
        count(2 * most as i64).free();
        let kept = Cell::spares().unwrap();
        let kept = kept.with_borrow(Vec::len);
        assert!(kept > 1000 && kept <= most, "{kept}");
    }
}
