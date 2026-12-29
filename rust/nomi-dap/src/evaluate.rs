//! What an expression comes to at a stop or at a breakpoint
//! (internal/dap/evaluate.go and onvm.go).
//!
//! A name, and a path of fields from one (`p.x`, `pair.first`), is read of the
//! program as it stands. Any other expression is compiled as a function whose
//! parameters are the names it says ([`nomi_compile::expression`]), and the
//! engine calls that where the program stands ([`Evaluator::call_at`]). It
//! reads the app fields that are in force there, which is no effect.
//!
//! One that can have an effect is refused before it runs, and so is one that
//! can make a call whose cost grows with its argument, which a limit on steps
//! does not stop. An expression that ends with `// allow effects` runs all the
//! same, but not for a hover, a condition or a log message.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nomi_check::arena::FileId;
use nomi_check::source::Sources;
use nomi_compile::expression::{compile, Expression, Place};
use nomi_compile::Setting;
use nomi_effects::Evaluation;
use nomi_project::Manifest;
use nomi_vm::{read_path, Debugger, Evaluator, Inspected, Standing, Stopped, Typed, Variable};
use serde_json::{json, Value};

use crate::client::{Answer, Request};
use crate::session::Session;

/// Ends an expression that may do what is refused otherwise.
const ALLOWS: &str = "// allow effects";

/// How many instructions an expression may take. Go counts calls and turns of
/// a loop, a million of them, and that is what the message says. A turn takes
/// up to some tens of instructions.
const STEPS: u64 = 50_000_000;
const TIME: Duration = Duration::from_secs(2);

/// What an expression came to.
pub struct Evaluated {
    /// As the program writes it for a name, as the compiler does for an
    /// expression, and what the value itself says for a field.
    pub ty: String,
    pub value: Inspected,
}

/// Where an expression is evaluated.
pub struct At<'a> {
    pub file: &'a str,
    pub names: &'a [Variable],
    pub standing: &'a Standing,
}

/// A launched program's sources, and the expressions that were compiled over
/// them. Each is compiled once for the same names, so a condition in a loop is.
pub struct Expressions {
    pub sources: Sources,
    /// The files that are not std's, by the names that positions have.
    pub files: BTreeMap<String, FileId>,
    pub names: BTreeMap<FileId, String>,
    /// The directory of the program's package, and its manifest.
    pub root: String,
    pub manifest: Option<Arc<Manifest>>,
    pub debugger: Debugger,
    pub compiled: Mutex<HashMap<Key, Arc<Result<Compiled, String>>>>,
}

/// What an expression is compiled for: a file, the names there and its text.
#[derive(PartialEq, Eq, Hash)]
pub struct Key(String, Vec<Typed>, String);

pub struct Compiled {
    evaluator: Evaluator,
    /// Why it does not run by itself.
    refusal: Option<String>,
    of: Expression,
}

impl Expressions {
    /// The type of an expression where the names of a file are these, or why
    /// it does not compile.
    pub fn check(&self, file: &str, names: &[Typed], text: &str) -> Result<String, String> {
        match &*self.compiled(file, names.to_vec(), text) {
            Ok(compiled) => Ok(compiled.of.ty.clone()),
            Err(why) => Err(why.clone()),
        }
    }

    pub fn evaluate(&self, at: &At<'_>, text: &str, allows: bool) -> Result<Evaluated, String> {
        if let Some((name, value)) = read_path(at.names, text) {
            let ty = match text.contains('.') || name.ty.is_empty() {
                true => value.type_name(),
                false => name.ty.clone(),
            };
            return Ok(Evaluated { ty, value });
        }
        let typed = at.names.iter().map(|x| Typed {
            name: x.name.clone(),
            ty: x.ty.clone(),
        });
        let compiled = self.compiled(at.file, typed.collect(), text);
        let compiled = compiled.as_ref().as_ref().map_err(String::clone)?;
        if let Some(why) = compiled.refusal.as_ref().filter(|_| !allows) {
            return Err(why.clone());
        }
        let mut args = Vec::new();
        for name in &compiled.of.params {
            // Of two of one name, the inner one is the last.
            let found = at.names.iter().rfind(|x| x.name == *name);
            let found = found.ok_or_else(|| format!("{name} is not visible here"))?;
            if let Some(text) = &found.text {
                return Err(format!("{name} is {text}"));
            }
            args.push(&found.value);
        }
        let answer = compiled
            .evaluator
            .call_at(at.standing, compiled.of.func, &args, TIME);
        let value = answer.map_err(|why| match why {
            Stopped::Failed(why) => {
                format!("the expression failed: {}", compiled.of.failure(&why))
            }
            Stopped::OverBudget => "stopped after 1000000 steps or 2s without finishing; does the expression loop forever?".to_string(),
            Stopped::Unable(why) => why.end().1.unwrap_or_default(),
        })?;
        Ok(Evaluated {
            ty: compiled.of.ty.clone(),
            value,
        })
    }

    fn compiled(&self, file: &str, names: Vec<Typed>, text: &str) -> Arc<Result<Compiled, String>> {
        let key = Key(file.to_string(), names, text.to_string());
        let known = || self.compiled.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(compiled) = known().get(&key) {
            return compiled.clone();
        }
        let compiled = Arc::new(self.compile(file, &key.1, text));
        known().insert(key, compiled.clone());
        compiled
    }

    fn compile(&self, file: &str, names: &[Typed], text: &str) -> Result<Compiled, String> {
        let setting = Setting {
            names: &self.names,
            paths: &self.names,
            root: &self.root,
            manifest: self.manifest.as_deref(),
        };
        let place = match self.files.get(file) {
            Some(&file) => Place::File(file),
            None => Place::Std(file.strip_suffix(".nomi").unwrap_or(file)),
        };
        let (of, image) = compile(&self.sources, setting, place, names, text)?;
        let refusal = refusal(&Evaluation::of(&image, &[of.func]));
        let evaluator = Evaluator::of_debugged(&self.debugger, image, STEPS);
        let evaluator = evaluator.map_err(|why| {
            let why = match why {
                Stopped::Unable(why) => why.end().1.unwrap_or_default(),
                Stopped::Failed(why) => why,
                Stopped::OverBudget => String::new(),
            };
            format!("the debugger cannot run this expression yet: {why}")
        })?;
        Ok(Compiled {
            evaluator,
            refusal,
            of,
        })
    }
}

/// Why an expression that does this is not run, when it is not.
fn refusal(found: &Evaluation) -> Option<String> {
    let joined = |all: &BTreeSet<String>| {
        let all: Vec<String> = all.iter().map(|x| Expression::named(x)).collect();
        all.join("; ")
    };
    let end = format!("End the expression with `{ALLOWS}` to run it anyway");
    match found {
        x if !x.effects.is_empty() => Some(format!(
            "not run, because {}, which is an effect. {end}; what it does is not undone.",
            joined(&x.effects)
        )),
        x if !x.unbounded.is_empty() => Some(format!(
            "not run, because {}, whose cost grows with its argument, so it may not finish. {end}.",
            joined(&x.unbounded)
        )),
        _ => None,
    }
}

/// An expression without the end that allows effects, and whether it had it.
fn allowed(text: &str) -> (&str, bool) {
    let trimmed = text.trim_end_matches([' ', '\t', '\r', '\n']);
    match trimmed.strip_suffix(ALLOWS) {
        Some(rest) => (rest.trim_end_matches([' ', '\t']), true),
        None => (text, false),
    }
}

impl Session {
    pub fn evaluate(&mut self, request: &Request) -> Answer {
        let id = request.int("frameId");
        if id == 0 {
            return Err("the program is running; pause it to evaluate an expression".to_string());
        }
        let gone = || format!("no frame {id} to evaluate in; the program resumed");
        let frame = self.handed.frame(id).and_then(|x| x.id());
        let frame = frame.ok_or_else(gone)?;
        let run = self.run.as_ref().ok_or_else(gone)?;
        let stack = run.stack(frame.thread());
        let pos = stack.into_iter().find(|x| x.id == frame).map(|x| x.pos);
        let standing = run
            .standing(frame)
            .ok_or("this frame is a host function's call, which has no variables to evaluate in")?;
        let at = At {
            file: &pos.ok_or_else(gone)?.file,
            names: &run.variables(frame),
            standing: &standing,
        };
        let context = request.text("context");
        let (text, allows) = allowed(request.text("expression"));
        let allows = allows && context != "hover";
        let Evaluated { ty, value } = self.expressions.evaluate(&at, text, allows)?;
        let mut out = self.handed.variable("", &ty, &value);
        out["name"] = Value::Null;
        out["result"] = match context {
            // What is copied is the whole value.
            "clipboard" => value.whole().into(),
            _ => out["value"].take(),
        };
        out["value"] = Value::Null;
        Ok(json!(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ends_an_expression_that_has_effects() {
        assert_eq!(allowed("a + 1 "), ("a + 1 ", false));
        assert_eq!(allowed("say(1) // allow effects\n"), ("say(1)", true));
        assert_eq!(allowed("say(1) // allow"), ("say(1) // allow", false));
    }
}
