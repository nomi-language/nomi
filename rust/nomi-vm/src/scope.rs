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
}

impl Scope {
    pub(crate) fn new(app: Option<Shared<Value>>) -> Scope {
        Scope { app, keeps: true }
    }

    /// This scope, in the boot or an initializer.
    pub(crate) fn unkept(self) -> Scope {
        Scope {
            keeps: false,
            ..self
        }
    }

    /// The app fields that are in force.
    pub(crate) fn app(&self) -> Option<Shared<Value>> {
        self.app.clone()
    }

    /// Whether these app fields are in force, and not others like them.
    #[inline(always)]
    pub(crate) fn has(&self, app: &Shared<Value>) -> bool {
        let own = self.app.as_ref();
        own.is_some_and(|own| Shared::ptr_eq(own, app))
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
}

/// The scopes of the calls that stand on each other, the innermost's last. A
/// call that has its caller's app fields adds none: `scoped` of its frame
/// says whether it did.
#[derive(Default)]
pub(crate) struct Scopes(Vec<Scope>);

impl Scopes {
    /// The scope of the innermost call.
    #[inline(always)]
    pub(crate) fn innermost(&self) -> Option<&Scope> {
        self.0.last()
    }

    /// The scope of the innermost call, for that call alone to change.
    pub(crate) fn own(&mut self, scoped: &mut bool) -> Result<&mut Scope, Halt> {
        if !*scoped {
            self.0.extend(self.0.last().cloned());
            *scoped = true;
        }
        let none = || Halt::malformed("a call that has no app fields to change");
        self.0.last_mut().ok_or_else(none)
    }

    /// Adds the scope of a call that starts. Answers whether it has its own.
    #[inline(always)]
    pub(crate) fn add(&mut self, scope: Option<Scope>) -> bool {
        match scope {
            Some(scope) => {
                self.0.push(scope);
                true
            }
            None => false,
        }
    }

    /// Takes away the scope of a call that ends.
    #[inline(always)]
    pub(crate) fn end(&mut self, scoped: bool) {
        if scoped {
            self.0.pop();
        }
    }

    /// The scope of each call, the innermost first. It is asked of each in
    /// turn whether it has its own.
    pub(crate) fn by_call<'a>(&'a self) -> impl FnMut(bool) -> Option<&'a Scope> {
        let mut left = self.0.iter().rev().peekable();
        move |scoped| match scoped {
            true => left.next(),
            false => left.peek().copied(),
        }
    }
}

/// Something to call.
pub(crate) struct Callee {
    pub(crate) runs: Runs,
    /// The app fields it has unless it is a function value that kept others,
    /// or `None` for its caller's.
    pub(crate) scope: Option<Scope>,
    /// The cancel of the task does not stop it.
    pub(crate) shielded: bool,
}

/// What a call runs.
pub(crate) enum Runs {
    Func(FuncId),
    /// A function value. The call gives it what it captured.
    Value(Shared<Function>),
    /// This function, as the region of the function that the operation that
    /// calls it serves.
    Region(FuncId, u32),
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

impl Callee {
    /// The region that it is, when it is nothing but that.
    #[inline(always)]
    pub(crate) fn region(&self) -> Option<usize> {
        match self {
            Callee {
                runs: Runs::Region(_, at),
                scope: None,
                shielded: false,
            } => Some(*at as usize),
            _ => None,
        }
    }
}

impl From<Runs> for Callee {
    fn from(runs: Runs) -> Callee {
        Callee {
            runs,
            scope: None,
            shielded: false,
        }
    }
}

impl From<FuncId> for Callee {
    fn from(func: FuncId) -> Callee {
        Runs::Func(func).into()
    }
}
