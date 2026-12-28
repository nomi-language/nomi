//! Work that a panic does not end the server in.
//!
//! A panic is a defect of Nomi and never of the text. An editor whose server
//! dies has no help until it starts again, so each request and each check
//! runs in [`caught`]. The panic and its place are on stderr, which an editor
//! keeps as the server's log.

use std::any::Any;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// What a panic said.
#[derive(Clone, Debug)]
pub struct Panic(String);

impl fmt::Display for Panic {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "internal language server error: {}\nThis is a bug in Nomi, not in your program; please report it at https://github.com/nomi-language/nomi/issues", self.0)
    }
}

/// What `work` answers. `work` leaves nothing half done that others read.
pub fn caught<T>(work: impl FnOnce() -> T) -> Result<T, Panic> {
    let said = |x: Box<dyn Any + Send>| match (x.downcast_ref::<String>(), x.downcast_ref::<&str>())
    {
        (Some(x), _) => x.clone(),
        (_, Some(x)) => x.to_string(),
        _ => "a panic that says nothing".to_string(),
    };
    catch_unwind(AssertUnwindSafe(work)).map_err(|x| Panic(said(x)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_an_answer() {
        assert_eq!(caught(|| 1).ok(), Some(1));
        let why = caught(|| -> i32 { panic!("no {}", "answer") });
        let why = why.map_err(|x| x.to_string());
        assert!(
            matches!(why, Err(x) if x.starts_with("internal language server error: no answer\n"))
        );
    }
}
