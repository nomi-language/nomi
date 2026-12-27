//! The calls the engine answers itself, by the callee's printed name (`hosts`
//! in internal/vm/vm.go).

use nomi_image::Pos;
use nomi_rt::{Fault, Halt, Value, OPTION, RESULT};

use crate::compare::Contains;
use crate::native::{Answer, Cx};
use crate::parts::whole_payload;

/// Answers a call at `Pos` with these operands.
pub(crate) type Intrinsic = Box<dyn Fn(&mut Cx<'_>, Pos, Vec<Value>) -> Result<Answer, Halt>>;

pub(crate) fn find(name: &str) -> Result<Intrinsic, Halt> {
    let own: fn(&mut Cx<'_>, Pos, Vec<Value>) -> Result<Answer, Halt> = match name {
        "io.print" | "io.inspect" => |cx, _, args| {
            let text = one_text(&args)?;
            cx.output.stdout.push_str(text);
            cx.output.stdout.push('\n');
            unit()
        },
        "io.write" => |cx, _, args| {
            cx.output.stdout.push_str(one_text(&args)?);
            unit()
        },
        "io.eprint" => |cx, _, args| {
            let text = one_text(&args)?;
            cx.output.stderr.push_str(text);
            cx.output.stderr.push('\n');
            unit()
        },
        "io.ewrite" => |cx, _, args| {
            cx.output.stderr.push_str(one_text(&args)?);
            unit()
        },
        "dbg" => |cx, pos, args| match &args[..] {
            [Value::String(source), Value::String(rendered)] => {
                let text = dbg_text(pos.line, source, rendered);
                cx.output.stdout.push_str(&text);
                unit()
            }
            _ => Err(refused(&args)),
        },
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
        "List.contains?" => |cx, _, args| match two(args)? {
            [Value::List(xs), sought] => cx.start(Contains::new(xs, sought)),
            other => Err(refused(&other)),
        },
        _ if LATER.contains(&name) => return Err(Halt::unsupported(format!("intrinsic {name}"))),
        _ => {
            return match nomi_host::find(name) {
                Some(host) => Ok(Box::new(move |_, _, args| host(&args).map(Answer::Value))),
                None => Err(Halt::unsupported(format!("host {name}"))),
            }
        }
    };
    Ok(Box::new(own))
}

/// The intrinsics still to write. Any other name is a host's.
const LATER: &[&str] = &[
    "ConcurrentScope.start_serving?",
    "List.compare",
    "List.remove_at",
    "Map.contains?",
    "Map.get",
    "Map.keys",
    "Map.map_keys",
    "Map.map_next",
    "Map.map_values",
    "Map.merge",
    "Map.put",
    "Map.remove",
    "Map.size",
    "Map.values",
    "Range.bounded?",
    "Range.containsFloat",
    "Range.contains?",
    "Range.inclusive?",
    "Range.known_count",
    "Range.start",
    "Range.step_by",
    "Range.stop",
    "Result.map_err",
    "Set.contains?",
    "Set.difference",
    "Set.insert",
    "Set.intersection",
    "Set.remove",
    "Set.size",
    "Set.subset_of?",
    "Set.union",
    "Slot.run",
    "Task.await",
    "Task.cancel",
    "Task.ended_within?",
    "Task.outcome",
    "Task.spawn",
    "Task.spawn_with_timeout",
    "Vector.compare",
    "Vector.concat",
    "Vector.contains?",
    "Vector.get",
    "Vector.length",
    "Vector.next_item",
    "Vector.push",
    "Vector.set",
    "Vector.slice",
    "concurrent",
    "concurrent.end",
    "concurrent.scope",
    "fs/host.run_on",
    "http/host.answer_on",
    "http/host.recorded_on",
    "http/host.request_on",
    "http/host.run_on",
    "io.Reader.from_chunks",
    "io.Reader.from_text_chunks",
    "io.run_captured",
    "io.run_replayed",
    "phrase/format.variant_name",
    "process/host.run_on",
    "strings.capture_shape",
    "vm.hash_value",
    "vm.task_start",
    "vm.when_rule",
    "vm.yield_guarded?",
];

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
    use super::*;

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
