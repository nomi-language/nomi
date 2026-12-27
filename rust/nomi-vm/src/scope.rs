//! App fields: the fields of the application struct the program's boot
//! answers, which code reads by name (rt/scoped.go).
//!
//! Every call reads them as an argument it was not given in writing. A call
//! passes on its own, a function value can keep the ones in force where it
//! was made, and a test can replace one for the rest of a function.

use nomi_image::FuncId;
use nomi_rt::{Halt, Record, Shared, Value};

/// What a call has of the app fields.
#[derive(Clone)]
pub(crate) struct Scope {
    /// The application struct, or `None` before the boot has answered it.
    app: Option<Shared<Record>>,
    /// Whether a function value made here keeps them. One made in the boot
    /// or by a module-level binding's initializer does not: it reads those of
    /// the call that calls it.
    keeps: bool,
}

impl Scope {
    pub(crate) fn new(app: Option<Shared<Record>>) -> Scope {
        Scope { app, keeps: true }
    }

    /// This scope, in the boot or an initializer.
    pub(crate) fn unkept(self) -> Scope {
        Scope {
            keeps: false,
            ..self
        }
    }

    /// The app fields a function value made here keeps.
    pub(crate) fn kept(&self) -> Option<Shared<Record>> {
        self.app.clone().filter(|_| self.keeps)
    }

    pub(crate) fn field(&self, name: &str) -> Result<Value, Halt> {
        let field = self.app.as_ref().and_then(|app| app.field_named(name));
        let missing = || {
            let what = format!("{name} is not published; the program's boot has not run");
            Halt::malformed(what)
        };
        field.cloned().ok_or_else(missing)
    }

    /// Replaces a field for the rest of the call.
    pub(crate) fn replace(&mut self, name: &str, value: Value) -> Result<(), Halt> {
        let at = |app: &Shared<Record>| Some((app.clone(), app.layout().index_of(name)?));
        let Some((app, index)) = self.app.as_ref().and_then(at) else {
            return Err(Halt::malformed(format!("no app field {name} to replace")));
        };
        self.app = Some(Shared::new(app.with([(index, value)])));
        Ok(())
    }

    /// The scope of a call made from this one.
    pub(crate) fn of_call(&self, within: Within) -> Scope {
        match within {
            Within::Caller => self.clone(),
            Within::Kept(app) => Scope {
                app: Some(app),
                keeps: self.keeps,
            },
            Within::Scope(scope) => scope,
        }
    }
}

/// Which app fields a call has.
#[derive(Clone)]
pub(crate) enum Within {
    /// Its caller's.
    Caller,
    /// The ones a function value kept.
    Kept(Shared<Record>),
    Scope(Scope),
}

/// A function to call.
#[derive(Clone)]
pub(crate) struct Callee {
    pub(crate) func: FuncId,
    pub(crate) within: Within,
}

impl From<FuncId> for Callee {
    fn from(func: FuncId) -> Callee {
        Callee {
            func,
            within: Within::Caller,
        }
    }
}
