//! Runs a call again from its first statement.
//!
//! The arguments are still in the frame's cells, or kept beside them, so the
//! call starts again with the same ones. What it did outside the program
//! stays done. The calls above it are dropped, so none of them may have
//! anything left to do.

use nomi_image::{Func, Temp};
use nomi_rt::Value;

use super::frames::{read, Shown};
use super::marks::shown_name;
use crate::frame::{clear_at, Activation};
use crate::link::destination;
use crate::program::Program;
use crate::task::{Due, Run};

/// How many calls stand above the frame at `at` of a stopped thread, which
/// restarts, or why it cannot.
pub(super) fn above(program: &Program, shown: &[Shown<'_>], at: usize) -> Result<usize, String> {
    let Some(Shown::Call {
        at: target, cells, ..
    }) = shown.get(at)
    else {
        let what = "this frame is a host function's call, which cannot restart; \
                    restart the Nomi frame below it";
        return Err(what.to_owned());
    };
    if target.replaced {
        let what = "a tail call replaced this frame's function, so its own first statement \
                    and arguments are gone";
        return Err(what.to_owned());
    }
    let mut calls = 0;
    for (i, frame) in shown[..at].iter().enumerate() {
        let Shown::Call { at: call, .. } = frame else {
            continue;
        };
        calls += 1;
        if let Some(Shown::Native { name, .. }) = shown.get(i + 1) {
            return Err(format!(
                "a host function's call ({name}) is between this frame and the top of the \
                 stack, and it cannot be unwound"
            ));
        }
        if call.defers() {
            let name = shown_name(program, call.called(program));
            return Err(format!(
                "{name} above this frame has deferred calls pending, which would run as it is left"
            ));
        }
    }
    if target.defers() {
        let what = "this frame has deferred calls pending, which a restart would drop unrun";
        return Err(what.to_owned());
    }
    let params = params(program, target);
    if writes_one(&program.image[target.func], &params) {
        let what = "this function writes a parameter's register, so its arguments are not kept";
        return Err(what.to_owned());
    }
    let kept = |param: &Temp| {
        let value = read(program, target.func, cells, *param);
        !matches!(value, Some(Value::Skip))
    };
    if !params.iter().all(kept) {
        let what = "this function changed or passed on an argument that holds a large Map, \
                    so its arguments are not kept";
        return Err(what.to_owned());
    }
    Ok(calls)
}

/// The temporaries that what calls a frame's function writes.
fn params(program: &Program, at: &Activation) -> Vec<Temp> {
    let func = &program.image[at.func];
    match at.region.and_then(|region| func.regions.get(region)) {
        Some(region) => region.params.to_vec(),
        None => func.params.iter().map(|param| param.temp).collect(),
    }
}

fn writes_one(func: &Func, params: &[Temp]) -> bool {
    let written = func.blocks.iter().flat_map(|block| block.instrs.iter());
    written
        .map(destination)
        .any(|temp| temp != Temp::NONE && params.contains(&temp))
}

/// Drops the `above` innermost calls of a run, and has the next one start
/// again in its next turn. False when something else stands between them.
pub(super) fn again(program: &Program, run: &mut Run, above: usize) -> bool {
    if !run.stack.ends_in_calls(above + 1) {
        return false;
    }
    (0..above).for_each(|_| run.stack.pop(program));
    let Some((at, cells, scopes)) = run.stack.running() else {
        return false;
    };
    let params = params(program, at).into_iter();
    let given: Vec<Option<Value>> = params
        .map(|param| read(program, at.func, cells, param).cloned())
        .collect();
    let Ok(code) = program.code(at.func) else {
        return false;
    };
    let region = at.region.and_then(|region| code.regions.get(region));
    let app = region.map_or(code.app, |region| region.app);
    let app = app.and_then(|cell| cells.get(cell)?.clone());
    match region {
        Some(region) => {
            clear_at(cells, &region.cells);
            for (param, value) in region.params.iter().zip(given) {
                if let Some(cell) = cells.get_mut(param.0 as usize) {
                    *cell = value;
                }
            }
        }
        None => {
            cells.iter_mut().for_each(|cell| *cell = None);
            for (cell, value) in cells.iter_mut().skip(1).zip(given) {
                *cell = value;
            }
        }
    }
    at.start_again(region.map_or(0, |region| region.first.0));
    if let Some(app) = app {
        // What the function saved itself.
        let own = scopes.own(&mut at.scoped);
        let _ = own.and_then(|scope| scope.restore(&app));
    }
    run.due = Due::GoOn;
    run.own.verdict = None;
    if let Some(thread) = &mut run.own.thread {
        thread.fault = None;
        thread.told = false;
    }
    true
}
