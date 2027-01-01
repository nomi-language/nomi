//! App fields: the fields of the application struct the program's boot answers,
//! which code reads by name.
//!
//! Every call reads them as an argument it was not given in writing. A call
//! passes on its own, a function value can keep the ones in force where it
//! was made, and a test can replace one for the rest of a function.

use nomi_image::FuncId;
use nomi_rt::{Function, Halt, Record, Shared, Value};

use crate::frame::{Paused, WalkId};
use crate::task::Request;

/// What a call has of the app fields.
#[derive(Clone)]
pub(crate) struct Scope {
    /// The application struct, or `None` before the boot has answered it.
    app: Option<Shared<Value>>,
    /// Whether a function value made here keeps them. One made in the boot
    /// or by a module-level binding's initializer does not: it reads those of
    /// the call that calls it.
    keeps: bool,
    /// The call is part of a deferred one, so the cancel of its task does not
    /// stop it.
    pub(crate) shielded: bool,
}

impl Scope {
    pub(crate) fn new(app: Option<Shared<Value>>) -> Scope {
        Scope {
            app,
            keeps: true,
            shielded: false,
        }
    }

    /// This scope, in the boot or an initializer.
    pub(crate) fn unkept(self) -> Scope {
        Scope {
            keeps: false,
            ..self
        }
    }

    /// This scope, shielded from the cancel of its task or not.
    pub(crate) fn shielded_when(self, shielded: bool) -> Scope {
        Scope { shielded, ..self }
    }

    /// The app fields that are in force.
    pub(crate) fn app(&self) -> Option<Shared<Value>> {
        self.app.clone()
    }

    /// The app fields a function value made here keeps.
    pub(crate) fn kept(&self) -> Option<Shared<Value>> {
        self.app.clone().filter(|_| self.keeps)
    }

    pub(crate) fn field(&self, name: &str) -> Result<Value, Halt> {
        let app = self.app.as_ref().and_then(|app| app.as_record());
        let field = app.and_then(|app| app.field_named(name));
        let missing = || {
            let what = format!("{name} is not published; the program's boot has not run");
            Halt::malformed(what)
        };
        field.cloned().ok_or_else(missing)
    }

    /// Replaces a field for the rest of the call.
    pub(crate) fn replace(&mut self, name: &str, value: Value) -> Result<(), Halt> {
        let field = self.app.as_mut().and_then(|app| {
            let (layout, fields) = Record::to_change(Shared::make_mut(app))?;
            fields.get_mut(layout.index_of(name)?)
        });
        match field {
            Some(field) => *field = value,
            None => return Err(Halt::malformed(format!("no app field {name} to replace"))),
        }
        Ok(())
    }

    /// The app fields as a value, which [`Scope::restore`] takes.
    pub(crate) fn save(&self) -> Value {
        self.app.as_deref().cloned().unwrap_or_default()
    }

    /// Goes back to the app fields that were saved.
    pub(crate) fn restore(&mut self, saved: &Value) -> Result<(), Halt> {
        self.app = match saved {
            // The start of a `concurrent` block, which replaces none.
            Value::Handle(_) => return Ok(()),
            Value::Unit => None,
            app if app.as_record().is_some() => Some(Shared::new(app.clone())),
            other => {
                return Err(Halt::malformed(format!(
                    "{other:?} where app fields belong"
                )))
            }
        };
        Ok(())
    }

    /// Turns into the scope of a call that takes its place, of a boot or of a
    /// function that kept these app fields.
    #[inline(always)]
    pub(crate) fn become_call(&mut self, kept: Option<Shared<Value>>, boot: bool) {
        if kept.is_some() {
            self.app = kept;
        }
        self.keeps &= !boot;
    }

    /// The scope of a call made from this one, of a function that kept these
    /// app fields.
    #[inline(always)]
    pub(crate) fn of_call(self, within: Within, kept: Option<Shared<Value>>) -> Scope {
        let mut scope = match within {
            Within::Caller => self,
            Within::Shielded => self.shielded_when(true),
            Within::Scope(scope) => Scope {
                shielded: scope.shielded || self.shielded,
                ..scope
            },
        };
        if kept.is_some() {
            scope.app = kept;
        }
        scope
    }
}

/// Which app fields a call has, unless it is of a function value that kept
/// others.
pub(crate) enum Within {
    /// Its caller's.
    Caller,
    /// Its caller's, in a call that no cancel of the task stops.
    Shielded,
    Scope(Scope),
}

impl Within {
    /// Whether the cancel of the task does not stop the call.
    pub(crate) fn shielded(&self) -> bool {
        match self {
            Within::Caller => false,
            Within::Shielded => true,
            Within::Scope(scope) => scope.shielded,
        }
    }
}

/// Something to call.
pub(crate) struct Callee {
    pub(crate) runs: Runs,
    pub(crate) within: Within,
}

/// What a call runs.
pub(crate) enum Runs {
    Func(FuncId),
    /// A function value. The call gives it what it captured.
    Value(Shared<Function>),
    /// A test's body: a failed assertion in it goes to what started it, in
    /// `Cx::verdict`.
    Test(FuncId),
    /// The body of a row of a `subtests` statement, for which the same holds.
    Row(Shared<Function>),
    /// A function that walks a value and gives each element to its `yield`.
    Walk(Shared<Function>, WalkId),
    /// A walk that gave an element, which takes whether to give another.
    Paused(Paused),
    /// A walk that gave an element, which this ends.
    Failed(Box<(Paused, Halt)>),
    /// No function: the machine itself answers.
    Ask(Box<Request>),
}

impl From<Runs> for Callee {
    fn from(runs: Runs) -> Callee {
        Callee {
            runs,
            within: Within::Caller,
        }
    }
}

impl From<FuncId> for Callee {
    fn from(func: FuncId) -> Callee {
        Runs::Func(func).into()
    }
}
