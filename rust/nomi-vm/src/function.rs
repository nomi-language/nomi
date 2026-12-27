//! Function values (`functionValue` in internal/vm/vm.go).

use nomi_image::FuncId;
use nomi_rt::{Function, Halt, Shared, Step, Value};

use crate::native::Next;
use crate::program::Program;
use crate::scope::{Callee, Scope, Within};

/// The function `body` as a value. `recursive` says it captures itself
/// before `captures`, and `keeps` that it keeps the app fields of `scope`.
pub(crate) fn value(
    program: &Program,
    body: FuncId,
    recursive: bool,
    captures: Vec<Value>,
    keeps: Option<&Scope>,
) -> Result<Value, Halt> {
    let taken = captures.len() + usize::from(recursive);
    let params = program.image[body].params.len();
    let Some(arity) = params.checked_sub(taken) else {
        let what = format!("{taken} captures for a function of {params} parameters");
        return Err(Halt::malformed(what));
    };
    Ok(Value::Function(Shared::new(Function {
        body: body.0,
        arity,
        recursive,
        captures,
        app: keeps.and_then(Scope::kept),
    })))
}

/// The call of a function value.
pub(crate) fn call(function: &Value, mut args: Vec<Value>) -> Result<(Callee, Vec<Value>), Halt> {
    let Value::Function(f) = function else {
        return Err(Halt::malformed(format!("a call of {function:?}")));
    };
    if args.len() != f.arity {
        let (takes, given) = (f.arity, args.len());
        let what = format!("{given} arguments for a function value of {takes}");
        return Err(Halt::malformed(what));
    }
    if f.recursive {
        args.push(function.clone());
    }
    args.extend(f.captures.iter().cloned());
    let within = f.app.clone().map_or(Within::Caller, Within::Kept);
    let func = FuncId(f.body);
    Ok((Callee { func, within }, args))
}

/// [`call`], for a native operation that waits for the answer.
pub(crate) fn ask(function: &Value, args: Vec<Value>) -> Result<Next, Halt> {
    let (callee, args) = call(function, args)?;
    Ok(Step::Call(callee, args))
}
