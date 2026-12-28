//! The calls the engine answers itself, by the callee's printed name (`hosts`
//! in internal/vm/vm.go).

use std::sync::Arc;

use nomi_image::Pos;
use nomi_num::Int;
use nomi_report::format_assertion_failure;
use nomi_rt::{
    hash_key, members, tuple, Body, Elements, Fault, Halt, Hashing, List, Map, Prelude, Record,
    SeqKind, Step, Value, Vector, OPTION, RESULT,
};

use crate::capture::{run_captured, run_replayed};
use crate::collections::{
    entries, seek, Contains, HashValue, Lexical, MapValues, Puts, Question, Sift,
};
use crate::concurrency;
use crate::failure;
use crate::function::ask;
use crate::iter::sequence;
use crate::native::{Answer, Cx, Native, Next};
use crate::parts::whole_payload;
use crate::queue;
use crate::range::{Count, Holds, Range};
use crate::slot;
use crate::task::Request;

/// Answers a call at `Pos` with these operands.
pub(crate) type Intrinsic =
    Arc<dyn Fn(&mut Cx<'_>, Pos, Vec<Value>) -> Result<Answer, Halt> + Send + Sync>;

/// The end of a `concurrent` block, which the compiler defers at its start.
pub(crate) const BLOCK_END: &str = "concurrent.end";

pub(crate) fn find(name: &str) -> Result<Intrinsic, Halt> {
    let own: fn(&mut Cx<'_>, Pos, Vec<Value>) -> Result<Answer, Halt> = match name {
        "io.print" | "io.inspect" => |cx, _, args| {
            cx.print(one_text(&args)?);
            cx.print("\n");
            unit()
        },
        "io.write" => |cx, _, args| {
            cx.print(one_text(&args)?);
            unit()
        },
        "io.eprint" => |cx, _, args| {
            cx.eprint(one_text(&args)?);
            cx.eprint("\n");
            unit()
        },
        "io.ewrite" => |cx, _, args| {
            cx.eprint(one_text(&args)?);
            unit()
        },
        "dbg" => |cx, pos, args| match &args[..] {
            [Value::String(source), Value::String(rendered)] => {
                cx.note(&dbg_text(pos.line, source, rendered));
                unit()
            }
            _ => Err(refused(&args)),
        },
        "io.read_line" => |cx, _, _| {
            let line = cx.read_line()?.map(Value::string);
            let prelude = &cx.program.prelude;
            Ok(Answer::Value(prelude.ok(prelude.option(line))))
        },
        "io.run_captured" => |cx, _, args| match <[Value; 3]>::try_from(args) {
            Ok([Value::String(input), run, finish]) => run_captured(cx, &input, run, finish),
            Ok(args) => Err(refused(&args)),
            Err(args) => Err(refused(&args)),
        },
        "io.run_replayed" => |cx, _, args| match <[Value; 3]>::try_from(args) {
            Ok([Value::String(script), run, finish]) => run_replayed(cx, &script, run, finish),
            Ok(args) => Err(refused(&args)),
            Err(args) => Err(refused(&args)),
        },
        "assertions.AssertionFailure.format" => |_, _, args| match &args[..] {
            [value] => {
                let text = format_assertion_failure(&failure::read(value)?);
                Ok(Answer::Value(Value::string(text)))
            }
            _ => Err(refused(&args)),
        },
        // The `Startup` a test gives its boot.
        "startup.read" => |_, _, args| match <[Value; 1]>::try_from(args) {
            Ok([startup]) => Ok(Answer::Value(startup)),
            Err(args) => Err(refused(&args)),
        },
        "startup.program_scope" => |cx, _, _| Ok(Answer::Value(cx.world.scope_value())),
        "concurrent" => |_, _, _| Ok(Answer::Ask(Request::Open)),
        // A block's handle is its scope.
        "concurrent.scope" => |_, _, args| match <[Value; 1]>::try_from(args) {
            Ok([block]) => Ok(Answer::Value(block)),
            Err(args) => Err(refused(&args)),
        },
        BLOCK_END => |cx, pos, args| match &args[..] {
            [block] => concurrency::end_block(cx, pos, block),
            _ => Err(refused(&args)),
        },
        "Task.spawn" => |_, pos, args| match &args[..] {
            [scope, body] => concurrency::spawn(pos, scope, body, false),
            _ => Err(refused(&args)),
        },
        "vm.task_start" => |_, pos, args| match &args[..] {
            [scope, body] => concurrency::spawn(pos, scope, body, true),
            _ => Err(refused(&args)),
        },
        // The time says when a host's own work is to stop, and none here does
        // any.
        "Task.spawn_with_timeout" => |_, pos, args| match &args[..] {
            [scope, _, body] => concurrency::spawn(pos, scope, body, false),
            _ => Err(refused(&args)),
        },
        "Task.await" => |cx, pos, args| match &args[..] {
            [task] => concurrency::read(cx, pos, task, false),
            _ => Err(refused(&args)),
        },
        "Task.outcome" => |cx, pos, args| match &args[..] {
            [task] => concurrency::read(cx, pos, task, true),
            _ => Err(refused(&args)),
        },
        "Task.cancel" => |cx, _, args| match &args[..] {
            [task] => concurrency::cancel(cx, task),
            _ => Err(refused(&args)),
        },
        "Task.ended_within?" => |cx, pos, args| match &args[..] {
            [task, time] => concurrency::ended_within(cx, pos, task, time),
            _ => Err(refused(&args)),
        },
        "timer.sleep" => |cx, pos, args| match &args[..] {
            [time] => concurrency::sleep(cx, pos, time),
            _ => Err(refused(&args)),
        },
        "timer.slept?" => |cx, pos, args| match &args[..] {
            [time] => concurrency::slept(cx, pos, time),
            _ => Err(refused(&args)),
        },
        "concurrency.ConcurrentScope.flush" => |cx, pos, args| match &args[..] {
            [scope] => concurrency::flush(cx, pos, scope),
            _ => Err(refused(&args)),
        },
        "ConcurrentScope.start_serving?" => concurrency::start_serving,
        "concurrency.ConcurrentScope.of_actor" => concurrency::of_actor,
        "instant.Monotonic.now" => concurrency::now,
        "streams/host.Queue.new" => queue::new_queue,
        "actors/host.Inbox.new" => queue::new_inbox,
        "streams/host.Queue.put?" | "actors/host.Inbox.put?" => queue::put,
        "streams/host.Queue.take" | "actors/host.Inbox.take" => queue::take,
        "streams/host.Queue.close" | "actors/host.Inbox.close" => queue::close,
        "streams/host.Queue.closer" | "actors/host.Inbox.closer" => queue::closer,
        "streams/host.Queue.closed?" => queue::closed,
        "actors/host.Inbox.put_now" => queue::put_now,
        "actors/host.Inbox.put_after" => queue::put_after,
        "actors/host.Inbox.hand_back" => queue::hand_back,
        "actors/host.Slot.new" => slot::new,
        "actors/host.Slot.answer?" => slot::answer,
        "actors/host.Slot.refuse" => slot::refuse,
        "actors/host.Slot.wait?" => slot::wait,
        "actors/host.Slot.value" => slot::value,
        "actors/host.Slot.withdraw?" => slot::withdraw,
        "Slot.run" => slot::run,
        "tasks.report_failure" => |cx, _, args| match &args[..] {
            [Value::String(what), Value::Bool(panicked), Value::String(message)] => {
                cx.world.report(what, *panicked, message);
                unit()
            }
            _ => Err(refused(&args)),
        },
        "tasks.cpu_count" => {
            |_, _, _| size(std::thread::available_parallelism().map_or(1, usize::from))
        }
        "vm.bang_failed" => |_, _, args| match &args[..] {
            [Value::String(source), Value::String(text)] => {
                let source = shown(source);
                Err(fault(format!("`{source}` failed: {}", &**text)))
            }
            _ => Err(refused(&args)),
        },
        "vm.bang_none" => |_, _, args| {
            let source = shown(one_text(&args)?);
            Err(fault(format!("`{source}` found nothing")))
        },
        "Option.with_default" => |_, _, args| with_default("Some", args),
        "Result.with_default" => |_, _, args| with_default("Ok", args),
        "Option.to_result" => |cx, _, args| {
            let [option, error] = two(args)?;
            let record = option.as_variant();
            match record.and_then(|r| Some((r.variant_of(OPTION)?, r))) {
                Some(("Some", r)) => {
                    let payload = whole_payload(r).ok_or_else(|| refused(&[]))?;
                    Ok(Answer::Value(cx.program.prelude.ok(payload)))
                }
                Some(_) => Ok(Answer::Value(cx.program.prelude.err(error))),
                None => Err(refused(&[option])),
            }
        },
        "List.first" => |cx, _, args| match &args[..] {
            [Value::List(xs)] => {
                let first = xs.first().cloned();
                Ok(Answer::Value(cx.program.prelude.option(first)))
            }
            _ => Err(refused(&args)),
        },
        "List.tail" => |cx, _, args| match &args[..] {
            [Value::List(xs)] => {
                let rest = xs.rest().cloned().map(Value::List);
                Ok(Answer::Value(cx.program.prelude.option(rest)))
            }
            _ => Err(refused(&args)),
        },
        "List.concat" => |_, _, args| match &args[..] {
            [Value::List(a), Value::List(b)] => Ok(Answer::Value(Value::List(a.concat(b)))),
            _ => Err(refused(&args)),
        },
        "List.remove_at" => |cx, _, args| match &args[..] {
            [Value::List(xs), Value::Int(at)] => {
                let at = position(at).filter(|&at| at < xs.len());
                let rest = at.and_then(|at| Some((at, xs.skip(at + 1)?)));
                let without = rest.map(|(at, rest)| {
                    let kept: Vec<Value> = xs.iter().take(at).cloned().collect();
                    Value::List(List::onto(kept, rest.clone()))
                });
                Ok(Answer::Value(cx.program.prelude.option(without)))
            }
            _ => Err(refused(&args)),
        },
        "List.contains?" | "Vector.contains?" => |cx, _, args| {
            let [items, sought] = two(args)?;
            let items = Elements::of(&items).ok_or_else(|| refused(&[items]))?;
            cx.start(Contains::new(items, sought))
        },
        "List.compare" | "Vector.compare" => |cx, _, args| match &args[..] {
            [a, b, comparator] => match (Elements::of(a), Elements::of(b)) {
                (Some(a), Some(b)) => cx.start(Lexical::new(a, b, comparator.clone())),
                _ => Err(refused(&args)),
            },
            _ => Err(refused(&args)),
        },
        "Vector.length" => |_, _, args| match &args[..] {
            [Value::Vector(xs)] => size(xs.len()),
            _ => Err(refused(&args)),
        },
        "Vector.get" => |cx, _, args| match &args[..] {
            [Value::Vector(xs), Value::Int(at)] => {
                let item = position(at).and_then(|at| xs.get(at)).cloned();
                Ok(Answer::Value(cx.program.prelude.option(item)))
            }
            _ => Err(refused(&args)),
        },
        "Vector.set" => |cx, _, args| match <[Value; 3]>::try_from(args) {
            Ok([Value::Vector(xs), Value::Int(at), item]) => {
                let changed = position(&at).and_then(|at| xs.with(at, item));
                let changed = changed.map(Value::Vector);
                Ok(Answer::Value(cx.program.prelude.option(changed)))
            }
            Ok(args) => Err(refused(&args)),
            Err(args) => Err(refused(&args)),
        },
        "Vector.push" => |_, _, args| match two(args)? {
            [Value::Vector(xs), item] => Ok(Answer::Value(Value::Vector(xs.push(item)))),
            args => Err(refused(&args)),
        },
        "Vector.concat" => |_, _, args| match two(args)? {
            [Value::Vector(a), Value::Vector(b)] => Ok(Answer::Value(Value::Vector(a.concat(&b)))),
            args => Err(refused(&args)),
        },
        "Vector.slice" => |_, _, args| match &args[..] {
            [Value::Vector(xs), Value::Int(start), Value::Int(stop)] => {
                let [start, stop] = [start, stop].map(|n| n.saturated().max(0) as usize);
                let part: Vector = match start < stop {
                    true => xs.slice(start, stop),
                    false => Vector::default(),
                };
                Ok(Answer::Value(Value::Vector(part)))
            }
            _ => Err(refused(&args)),
        },
        "Vector.next_item" => |cx, _, args| match &args[..] {
            [Value::Vector(xs)] => {
                let next = xs.get(0).map(|first| {
                    let rest = xs.slice(1, xs.len());
                    tuple(vec![first.clone(), Value::Vector(rest)])
                });
                Ok(Answer::Value(cx.program.prelude.option(next)))
            }
            _ => Err(refused(&args)),
        },
        "Map.size" => |_, _, args| size(one_map(&args)?.len()),
        "Map.keys" => |_, _, args| {
            let keys = one_map(&args)?.iter().map(|(key, _)| key.clone());
            Ok(Answer::Value(Value::List(List::onto(keys, List::EMPTY))))
        },
        "Map.values" => |_, _, args| {
            let values = one_map(&args)?.iter().map(|(_, value)| value.clone());
            Ok(Answer::Value(Value::List(List::onto(values, List::EMPTY))))
        },
        "Map.map_next" => |cx, _, args| {
            let map = one_map(&args)?;
            let next = map.entry(0).map(|(key, value)| {
                let entry = tuple(vec![key.clone(), value.clone()]);
                tuple(vec![entry, Value::Map(map.rest())])
            });
            Ok(Answer::Value(cx.program.prelude.option(next)))
        },
        "Map.get" => |cx, _, args| {
            let (map, key) = map_and(args)?;
            seek(cx, map, key, |prelude, find, found| {
                prelude.option(find.value(found).cloned())
            })
        },
        "Map.contains?" => |cx, _, args| {
            let (map, key) = map_and(args)?;
            seek(cx, map, key, |_, _, found| {
                Value::Bool(found.position().is_some())
            })
        },
        "Map.put" => |cx, _, args| match <[Value; 3]>::try_from(args) {
            Ok([Value::Map(map), key, value]) => seek(cx, map, key, |_, find, found| {
                Value::Map(find.put(found, value))
            }),
            Ok(args) => Err(refused(&args)),
            Err(args) => Err(refused(&args)),
        },
        "Map.remove" => |cx, _, args| {
            let (map, key) = map_and(args)?;
            seek(cx, map, key, |_, find, found| {
                Value::Map(find.remove(found))
            })
        },
        "Map.merge" => |cx, _, args| match two(args)? {
            [Value::Map(a), Value::Map(b)] => cx.start(Puts::new(a, entries(&b), false)),
            args => Err(refused(&args)),
        },
        "Map.map_values" => |cx, _, args| {
            let (map, function) = map_and(args)?;
            cx.start(MapValues::new(map, function))
        },
        "Map.map_keys" => |cx, _, args| {
            let (map, function) = map_and(args)?;
            cx.start(Puts::renamed(&map, function))
        },
        "Set.size" => |_, _, args| match &args[..] {
            [set] => size(items(set)?.len()),
            _ => Err(refused(&args)),
        },
        "Set.contains?" => |cx, _, args| {
            let [set, member] = two(args)?;
            seek(cx, items(&set)?, member, |_, _, found| {
                Value::Bool(found.position().is_some())
            })
        },
        "Set.insert" => |cx, _, args| {
            let [set, member] = two(args)?;
            seek(cx, items(&set)?, member, |prelude, find, found| {
                prelude.set(find.put(found, Value::Bool(true)))
            })
        },
        "Set.remove" => |cx, _, args| {
            let [set, member] = two(args)?;
            seek(cx, items(&set)?, member, |prelude, find, found| {
                prelude.set(find.remove(found))
            })
        },
        "Set.union" => |cx, _, args| {
            let [a, b] = two(args)?;
            cx.start(Puts::new(items(&a)?, entries(&items(&b)?), true))
        },
        "Set.intersection" => |cx, _, args| sift(cx, args, Question::Intersection),
        "Set.difference" => |cx, _, args| sift(cx, args, Question::Difference),
        "Set.subset_of?" => |cx, _, args| sift(cx, args, Question::Subset),
        "Range.start" => |_, _, args| Ok(Answer::Value(one_range(&args)?.start)),
        "Range.stop" => |cx, _, args| {
            let stop = one_range(&args)?.stop;
            Ok(Answer::Value(cx.program.prelude.option(stop)))
        },
        "Range.bounded?" => {
            |_, _, args| Ok(Answer::Value(Value::Bool(one_range(&args)?.stop.is_some())))
        }
        "Range.inclusive?" => {
            |_, _, args| Ok(Answer::Value(Value::Bool(one_range(&args)?.holds_stop())))
        }
        "Range.containsFloat" => |_, _, args| match &args[..] {
            [range, Value::Float(n)] => {
                let holds = Range::of(range)?.holds_float(*n);
                let holds = holds.ok_or_else(|| refused(&args))?;
                Ok(Answer::Value(Value::Bool(holds)))
            }
            _ => Err(refused(&args)),
        },
        "Range.contains?" => |cx, _, args| match &args[..] {
            [range, sought, comparator] => cx.start(Holds {
                range: Range::of(range)?,
                sought: sought.clone(),
                comparator: comparator.clone(),
                started: false,
            }),
            _ => Err(refused(&args)),
        },
        "Range.known_count" => |cx, _, args| match &args[..] {
            [range, comparator, distance] => cx.start(Count {
                range: Range::of(range)?,
                comparator: comparator.clone(),
                distance: distance.clone(),
                compared: false,
            }),
            _ => Err(refused(&args)),
        },
        "Range.step_by" => |_, _, args| match args.len() {
            4 => Ok(Answer::Value(sequence(SeqKind::StepBy, false, args))),
            _ => Err(refused(&args)),
        },
        // Whether a function is the `yield` of a walk that is under way.
        "vm.yield_guarded?" => |_, _, args| match &args[..] {
            [Value::Function(f)] => {
                let guarded = matches!(f.body, Body::Yield(_));
                Ok(Answer::Value(Value::Bool(guarded)))
            }
            _ => Err(refused(&args)),
        },
        "Result.map_err" => |cx, _, args| {
            let [result, function] = two(args)?;
            let record = result.as_variant();
            let read = |r: &Record| Some((r.variant_of(RESULT)? == "Ok", whole_payload(r)?));
            match record.and_then(|r| read(r)) {
                Some((true, value)) => Ok(Answer::Value(cx.program.prelude.ok(value))),
                Some((false, error)) => cx.start(Apply {
                    function,
                    argument: error,
                    then: Prelude::err,
                    failed: None,
                }),
                None => Err(refused(&[result])),
            }
        },
        // A subtype's rule that fails says the value does not hold it.
        "vm.when_rule" => |cx, _, args| {
            let [function, argument] = two(args)?;
            cx.start(Apply {
                function,
                argument,
                then: |_, holds| holds,
                failed: Some(Value::Bool(false)),
            })
        },
        "vm.hash_value" => |cx, _, args| match <[Value; 1]>::try_from(args) {
            Ok([value]) => cx.start(HashValue(Hashing::new(*hash_key(), value))),
            Err(args) => Err(refused(&args)),
        },
        "phrase/format.variant_name" => |_, _, args| match &args[..] {
            [Value::Record(r)] => {
                let variant = r.variant_desc().ok_or_else(|| refused(&args))?;
                Ok(Answer::Value(Value::String(variant.name.clone())))
            }
            _ => Err(refused(&args)),
        },
        "strings.capture_shape" => |_, _, args| match &args[..] {
            [Value::List(groups), Value::String(shape), _] => {
                captures(groups, shape).map(Answer::Value)
            }
            _ => Err(refused(&args)),
        },
        _ if LATER.contains(&name) => return Err(Halt::unsupported(format!("intrinsic {name}"))),
        _ => {
            return match nomi_host::find(name) {
                Some(host) => Ok(Arc::new(move |_, _, args| host(&args).map(Answer::Value))),
                None => Err(Halt::unsupported(format!("host {name}"))),
            }
        }
    };
    Ok(Arc::new(own))
}

/// The intrinsics still to write. Any other name is a host's.
const LATER: &[&str] = &[
    "fs/host.run_on",
    "http/host.answer_on",
    "http/host.recorded_on",
    "http/host.request_on",
    "http/host.run_on",
    "io.Reader.from_chunks",
    "io.Reader.from_text_chunks",
    "process/host.run_on",
];

/// Asks a function for its answer to one argument.
pub(crate) struct Apply {
    pub(crate) function: Value,
    pub(crate) argument: Value,
    /// What the answer makes.
    pub(crate) then: fn(&Prelude, Value) -> Value,
    /// The answer when the function fails. Without one, its failure is this
    /// operation's.
    pub(crate) failed: Option<Value>,
}

impl Native for Apply {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        match answer {
            None => ask(&self.function, vec![self.argument.clone()]),
            Some(answer) => Ok(Step::Done((self.then)(&cx.program.prelude, answer))),
        }
    }

    fn fail(&mut self, _: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        match (halt, self.failed.take()) {
            (Halt::Fault(_), Some(answer)) => Ok(Step::Done(answer)),
            (halt, _) => Err(halt),
        }
    }
}

/// The groups of a match as the type of its regex's captures, which `shape`
/// says (internal/vm/captureshape.go).
fn captures(groups: &List, shape: &str) -> Result<Value, Halt> {
    let wrong = || Halt::malformed(format!("capture shape {shape} of {} groups", groups.len()));
    let part = |(i, part): (usize, u8)| {
        let group = groups.skip(i).and_then(List::first).ok_or_else(wrong)?;
        if part == b'M' {
            return Ok(group.clone());
        }
        let text = group.as_variant().and_then(|r| r.payload());
        text.cloned().ok_or_else(wrong)
    };
    let parts = shape.bytes().skip(1).enumerate();
    match shape.as_bytes() {
        b"L" => Ok(Value::List(groups.clone())),
        b"U" => Ok(Value::Unit),
        [one @ (b'S' | b'M')] => part((0, *one)),
        [b'T', ..] => Ok(tuple(parts.map(part).collect::<Result<_, _>>()?)),
        // The regex says which group each name is.
        [b'R', ..] => Err(Halt::unsupported("captures by name")),
        _ => Err(wrong()),
    }
}

/// An index that a collection in memory can have.
fn position(index: &Int) -> Option<usize> {
    usize::try_from(index.as_i64()?).ok()
}

fn size(len: usize) -> Result<Answer, Halt> {
    Ok(Answer::Value(Value::Int((len as i64).into())))
}

fn one_map(args: &[Value]) -> Result<&Map, Halt> {
    match args {
        [Value::Map(map)] => Ok(map),
        _ => Err(refused(args)),
    }
}

fn map_and(args: Vec<Value>) -> Result<(Map, Value), Halt> {
    match two(args)? {
        [Value::Map(map), other] => Ok((map, other)),
        args => Err(refused(&args)),
    }
}

/// A Set's members.
fn items(set: &Value) -> Result<Map, Halt> {
    let items = set.as_record().and_then(|r| members(r));
    items
        .cloned()
        .ok_or_else(|| refused(std::slice::from_ref(set)))
}

fn sift(cx: &mut Cx<'_>, args: Vec<Value>, question: Question) -> Result<Answer, Halt> {
    let [a, b] = two(args)?;
    cx.start(Sift::new(items(&a)?, items(&b)?, question))
}

fn one_range(args: &[Value]) -> Result<Range, Halt> {
    match args {
        [range] => Range::of(range),
        _ => Err(refused(args)),
    }
}

fn unit() -> Result<Answer, Halt> {
    Ok(Answer::Value(Value::Unit))
}

fn fault(message: String) -> Halt {
    Halt::Fault(Fault::new(message))
}

fn refused(args: &[Value]) -> Halt {
    Halt::malformed(format!("an intrinsic called with {args:?}"))
}

fn one_text(args: &[Value]) -> Result<&str, Halt> {
    match args {
        [Value::String(text)] => Ok(text),
        _ => Err(refused(args)),
    }
}

fn two(args: Vec<Value>) -> Result<[Value; 2], Halt> {
    args.try_into().map_err(|args: Vec<Value>| refused(&args))
}

/// The payload of the variant `present`, or the default.
fn with_default(present: &str, args: Vec<Value>) -> Result<Answer, Halt> {
    let [value, default] = two(args)?;
    let record = value.as_variant();
    let named = |name| record.and_then(|r| r.variant_of(name));
    let Some(variant) = named(OPTION).or_else(|| named(RESULT)) else {
        return Err(refused(&[value]));
    };
    let payload = match variant == present {
        true => record.and_then(|r| whole_payload(r)),
        false => None,
    };
    Ok(Answer::Value(payload.unwrap_or(default)))
}

/// The expression a `must` trap shows: its first 60 characters
/// (`bangSource` in rt/unwrap.go).
fn shown(source: &str) -> String {
    match source.char_indices().nth(60) {
        Some((end, _)) => format!("{}...", &source[..end]),
        None => source.to_owned(),
    }
}

/// `DbgText` in rt/dbg.go, without color.
fn dbg_text(line: i32, source: &str, rendered: &str) -> String {
    let source = source.trim();
    if source.is_empty() {
        return format!("dbg line {line}: = {rendered}\n");
    }
    if !source.contains('\n') {
        return format!("dbg line {line}: {source} = {rendered}\n");
    }
    let mut out = format!("dbg line {line}:\n");
    for part in source.split('\n') {
        if !part.trim().is_empty() {
            out.push_str("  ");
            out.push_str(part);
        }
        out.push('\n');
    }
    out.push_str("  = ");
    out.push_str(rendered);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use nomi_image::{MakeKind, ProjKind, Temp, ValShape};

    use super::*;
    use crate::testing::Build;

    #[test]
    fn a_vectors_operations_stay_inside_it() {
        let out = Build::new().printed(|f| {
            let ns = [10, 20, 30].map(|n| f.int(n));
            let xs = f.collection(MakeKind::Vector, &ns);
            let empty = f.collection(MakeKind::Vector, &[]);
            let [below, zero, two, nine] = [-1, 0, 2, 9].map(|n| f.int(n));
            let mut each = |name: &str, args: &[Temp]| {
                let answer = f.intrinsic(name, args);
                f.show(answer);
            };
            for at in [below, zero, nine] {
                each("Vector.get", &[xs, at]);
                each("Vector.set", &[xs, at, two]);
            }
            for (start, stop) in [(below, two), (two, nine), (two, zero), (nine, nine)] {
                each("Vector.slice", &[xs, start, stop]);
            }
            each("Vector.push", &[empty, two]);
            each("Vector.concat", &[xs, xs]);
            each("Vector.length", &[xs]);
            each("Vector.next_item", &[xs]);
            each("Vector.next_item", &[empty]);
            for at in [0, -1] {
                let elem = f.proj(ProjKind::VectorElem, xs, "", at);
                f.show(elem);
            }
        });
        let want = [
            "None",
            "None",
            "Some(10)",
            "Some(Vector[2, 20, 30])",
            "None",
            "None",
            "Vector[10, 20]",
            "Vector[30]",
            "Vector[]",
            "Vector[]",
            "Vector[2]",
            "Vector[10, 20, 30, 10, 20, 30]",
            "3",
            "Some((10, Vector[20, 30]))",
            "None",
            "10",
            "30",
        ];
        assert_eq!(out.lines().collect::<Vec<_>>(), want);
    }

    #[test]
    fn lists_lose_an_element_and_compare_in_order() {
        let mut b = Build::new();
        let compare = b.symbol("compare");
        b.func(compare, 2, false, |f| {
            let order = f.order(Temp(1), Temp(2));
            f.ret(order);
        });
        let out = b.printed(|f| {
            let [one, two, three] = [1, 2, 3].map(|n| f.int(n));
            let xs = f.list(&[one, two, three]);
            for at in [-1, 1, 2, 3] {
                let at = f.int(at);
                let rest = f.intrinsic("List.remove_at", &[xs, at]);
                f.show(rest);
            }
            let compare = f.function(compare, false, &[]);
            let prefix = f.list(&[one, two]);
            let greater = f.list(&[one, three]);
            for (a, b) in [(prefix, xs), (greater, xs), (xs, xs), (xs, prefix)] {
                let order = f.intrinsic("List.compare", &[a, b, compare]);
                f.show(order);
            }
        });
        let want = [
            "None",
            "Some([1, 3])",
            "Some([1, 2])",
            "None",
            "Less",
            "Greater",
            "Equal",
            "Greater",
        ];
        assert_eq!(out.lines().collect::<Vec<_>>(), want);
    }

    #[test]
    fn a_rule_that_fails_is_false_and_an_error_is_mapped() {
        let mut b = Build::new();
        let [rule, note] = ["rule", "note"].map(|n| b.symbol(n));
        b.func(rule, 1, false, |f| {
            let fails = f.branch(Temp(1));
            f.ret(Temp(1));
            f.otherwise(fails);
            let never = f.unreachable("no rule");
            f.ret(never);
        });
        b.func(note, 1, false, |f| {
            let bang = f.text("!");
            let text = f.concat(&[Temp(1), bang]);
            f.ret(text);
        });
        let out = b.printed(|f| {
            let rule = f.function(rule, false, &[]);
            let note = f.function(note, false, &[]);
            let (one, two) = (f.int(1), f.int(2));
            for other in [one, two] {
                let value = f.equal(ValShape::Int, one, other);
                let answer = f.intrinsic("vm.when_rule", &[rule, value]);
                f.show(answer);
            }
            let text = f.text("bad");
            let ok = f.ok(text);
            let none = f.list(&[]);
            let none = f.intrinsic("List.first", &[none]);
            let err = f.intrinsic("Option.to_result", &[none, text]);
            for result in [ok, err] {
                let mapped = f.intrinsic("Result.map_err", &[result, note]);
                f.show(mapped);
            }
        });
        assert_eq!(out, "True\nFalse\nOk(bad)\nErr(bad!)\n");
    }

    #[test]
    fn a_matchs_groups_take_the_shape_of_the_captures() {
        let prelude = Prelude::default();
        let groups = [Some(Value::string("a")), None].map(|g| prelude.option(g));
        let groups = List::onto(groups, List::EMPTY);
        let shaped = |shape| captures(&groups, shape).map(|v| format!("{v:?}"));
        assert_eq!(shaped("U"), Ok(format!("{:?}", Value::Unit)));
        assert_eq!(shaped("S"), Ok(format!("{:?}", Value::string("a"))));
        let parts = captures(&groups, "TSM").unwrap();
        assert_eq!(parts.as_record().map(|r| r.fields().len()), Some(2));
        assert!(matches!(shaped("TSS"), Err(Halt::Malformed(_))));
        assert!(matches!(shaped("TSMM"), Err(Halt::Malformed(_))));
        assert!(matches!(shaped("Ra:S,b:M"), Err(Halt::Unsupported(_))));
    }

    #[test]
    fn dbg_has_three_layouts() {
        assert_eq!(dbg_text(3, " ", "1"), "dbg line 3: = 1\n");
        assert_eq!(dbg_text(3, "a + b ", "1"), "dbg line 3: a + b = 1\n");
        assert_eq!(
            dbg_text(3, "f(\n  1,\n\n)", "2"),
            "dbg line 3:\n  f(\n    1,\n\n  )\n  = 2\n"
        );
    }

    #[test]
    fn a_long_expression_is_cut_after_sixty_characters() {
        let long = "é".repeat(60);
        assert_eq!(shown(&long), long);
        assert_eq!(shown(&format!("{long}x")), format!("{long}..."));
    }
}
