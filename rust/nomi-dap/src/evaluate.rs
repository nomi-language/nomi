//! What an expression reads at a stop or at a breakpoint
//! (internal/dap/evaluate.go).
//!
//! A name, and a path of fields from one (`p.x`, `pair.first`), is read of the
//! program as it stands. Any other expression needs the compiler and code that
//! the program does not have, which the engine cannot take in yet, so it is
//! refused.

use nomi_vm::{read_path, Inspected, Variable};
use serde_json::{json, Value};

use crate::client::{Answer, Request};
use crate::session::Session;

/// What an expression came to.
pub struct Evaluated {
    /// As the program writes it for a name, and what the value itself says for
    /// a field.
    pub ty: String,
    pub value: Inspected,
}

/// Why `expression` is not evaluated, when it is not a name or a path of
/// them.
pub fn check(expression: &str) -> Result<(), String> {
    let is_part = |c: char| c == '_' || c.is_ascii_alphanumeric();
    let is_name = |part: &str| {
        let name = part.strip_suffix('?').unwrap_or(part);
        name.starts_with(|c: char| c == '_' || c.is_ascii_lowercase()) && name.chars().all(is_part)
    };
    match expression.trim().split('.').all(is_name) {
        true => Ok(()),
        false => Err(refused(expression)),
    }
}

fn refused(expression: &str) -> String {
    format!("`{expression}` is not a variable here or a field of one, and the debugger cannot evaluate anything else yet")
}

pub fn evaluate(names: &[Variable], expression: &str) -> Result<Evaluated, String> {
    let read = read_path(names, expression);
    let (name, value) = read.ok_or_else(|| refused(expression))?;
    let ty = match expression.contains('.') || name.ty.is_empty() {
        true => value.type_name(),
        false => name.ty.clone(),
    };
    Ok(Evaluated { ty, value })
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
        let names = run.variables(frame);
        let Evaluated { ty, value } = evaluate(&names, request.text("expression"))?;
        let mut out = self.handed.variable("", &ty, &value);
        out["name"] = Value::Null;
        out["result"] = match request.text("context") {
            // What is copied is the whole value.
            "clipboard" => value.whole().into(),
            _ => out["value"].take(),
        };
        out["value"] = Value::Null;
        Ok(json!(out))
    }
}
