//! Function values.

use nomi_image::FuncId;
use nomi_rt::{Body, Function, Halt, Shared, Step, Value, Values};

use crate::frame::WalkId;
use crate::native::Next;
use crate::program::Program;
use crate::scope::{Runs, Scope};

/// The function `body` as a value. `recursive` says it captures itself
/// before `captures`, and `keeps` that it keeps the app fields of `scope`.
pub(crate) fn value(
    program: &Program,
    body: FuncId,
    recursive: bool,
    captures: Values,
    keeps: Option<&Scope>,
) -> Result<Value, Halt> {
    let taken = captures.len() + usize::from(recursive);
    let params = program.image[body].params.len();
    let Some(arity) = params.checked_sub(taken) else {
        let what = format!("{taken} captures for a function of {params} parameters");
        return Err(Halt::malformed(what));
    };
    Ok(Value::Function(Shared::new(Function {
        body: Body::Func(body.0),
        arity,
        recursive,
        captures,
        app: keeps.and_then(Scope::kept),
    })))
}

/// The lambda `body` as a value, which the function that makes it has as its
/// region `at`. Its captures are where the region reads them. Of a pair that it
/// takes apart `arity` counts each part.
pub(crate) fn region(body: FuncId, at: usize, arity: usize) -> Value {
    Value::Function(Shared::new(Function {
        body: Body::Region {
            func: body.0,
            at: at as u32,
        },
        arity,
        recursive: false,
        captures: Values::None,
        app: None,
    }))
}

/// The `yield` of a walk, which hands its argument to whatever drives the
/// walk and answers whether to go on.
pub(crate) fn yields(walk: WalkId) -> Value {
    Value::Function(Shared::new(Function {
        body: Body::Yield(walk),
        arity: 1,
        recursive: false,
        captures: Values::None,
        app: None,
    }))
}

/// What a call of a function value runs.
pub(crate) fn runs(function: &Value) -> Result<Runs, Halt> {
    match function {
        Value::Function(f) => Ok(match f.body {
            Body::Region { func, at } => Runs::Region(FuncId(func), at),
            Body::Func(_) | Body::Yield(_) => Runs::Value(f.clone()),
        }),
        other => Err(Halt::malformed(format!("a call of {other:?}"))),
    }
}

/// Asks for a call of a function value, for a native operation that waits for
/// the answer.
pub(crate) fn ask(function: &Value, args: Vec<Value>) -> Result<Next, Halt> {
    Ok(Step::Call(runs(function)?.into(), args))
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, Temp, ValShape};

    use super::*;
    use crate::schedule::Stop;
    use crate::testing::{Build, Calls};

    #[test]
    fn a_closure_is_given_its_captures_after_its_arguments() {
        let mut b = Build::new();
        let body = b.symbol("body");
        b.func(body, 3, false, |f| {
            let text = f.concat(&[Temp(1), Temp(2), Temp(3)]);
            f.ret(text);
        });
        let out = b.printed(|f| {
            let [x, y, z] = ["x", "y", "z"].map(|t| f.text(t));
            let closure = f.function(body, false, &[y, z]);
            for arg in [x, z] {
                let text = f.indirect(closure, &[arg]);
                f.show(text);
            }
        });
        assert_eq!(out, "xyz\nzyz\n");
    }

    #[test]
    fn a_recursive_closure_is_given_itself() {
        let mut b = Build::new();
        let sum = b.symbol("sum");
        // sum(n), which captures itself and what to add to the answer.
        b.func(sum, 3, false, |f| {
            let (n, itself, base) = (Temp(1), Temp(2), Temp(3));
            let zero = f.int(0);
            let done = f.equal(ValShape::Int, n, zero);
            let more = f.branch(done);
            f.ret(base);
            f.otherwise(more);
            let one = f.int(1);
            let less = f.arith(ArithOp::Sub, n, one);
            let rest = f.indirect(itself, &[less]);
            let total = f.arith(ArithOp::Add, rest, n);
            f.ret(total);
        });
        let out = b.printed(|f| {
            let (base, n) = (f.int(100), f.int(4));
            let sum = f.function(sum, true, &[base]);
            let total = f.indirect(sum, &[n]);
            f.show(total);
        });
        assert_eq!(out, "110\n");
    }

    #[test]
    fn a_call_gives_a_function_value_the_arguments_it_takes() {
        let mut b = Build::new();
        let [body, start] = ["body", "start"].map(|n| b.symbol(n));
        b.func(body, 2, false, |f| f.ret(Temp(1)));
        let start = b.func(start, 0, false, |f| {
            let one = f.int(1);
            let closure = f.function(body, false, &[one]);
            let answer = f.indirect(closure, &[one, one]);
            f.ret(answer);
        });
        let program = b.program();
        match Calls::new(&program, 100).call(start, Vec::new()) {
            Err(Stop::Halt(Halt::Malformed(what))) => {
                assert!(what.contains("2 arguments for a function value of 1"));
            }
            other => panic!("{other:?}"),
        }
        assert!(value(&program, start, true, Values::None, None).is_err());
        assert!(runs(&Value::Unit).is_err());
    }
}
