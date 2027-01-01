use super::*;
use crate::ask::Ask;
use crate::testing::Caller;

const ASKS: &[u8] = include_bytes!("../../../nomi-wasm/testdata/asks.wasm");
const STARTS: &[u8] = include_bytes!("../../../nomi-wasm/testdata/starts.wasm");
const SAME: &[u8] = include_bytes!("../../../nomi-wasm/testdata/same.wasm");

const LIMIT: i64 = 1 << 20;

/// A result of numbers and texts, written out.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_string(),
        Value::Int(n) => n.to_string(),
        Value::List(list) => list.iter().map(text).collect::<Vec<_>>().join(" "),
        Value::Bytes(bytes) => format!("{:?}", &**bytes),
        _ => match value.as_variant().and_then(|result| result.payload()) {
            Some(payload) => text(payload),
            None => format!("{value:?}"),
        },
    }
}

fn said(cx: &mut Caller, name: &str, args: &[Value]) -> String {
    text(&cx.call(name, args))
}

fn compiled(cx: &mut Caller, data: &[u8]) -> Value {
    cx.must("wasm/host.compile", &[Bytes::from(data).answer()])
}

/// Makes an instance with an import `env.ask`, whose function no test runs,
/// that answers this when its task stops.
fn instantiate(cx: &mut Caller, data: &[u8], stopping: Vec<i64>) -> Reply {
    let int = || vec![vec![I32]].answer();
    let args = [
        compiled(cx, data),
        vec!["env"].answer(),
        vec!["ask"].answer(),
        int(),
        int(),
        vec![stopping].answer(),
        vec![Value::Unit].answer(),
        "state".answer(),
        LIMIT.answer(),
    ];
    cx.begin("wasm/host.instantiate", &args)
}

fn instance(cx: &mut Caller, data: &[u8], stopping: Vec<i64>) -> Value {
    match instantiate(cx, data, stopping) {
        Reply::Value(made) => made.as_variant().unwrap().payload().unwrap().clone(),
        Reply::Ask(_) => panic!("it waits"),
    }
}

fn go(cx: &mut Caller, on: &Value) -> Ask {
    let args = [on.clone(), "go".answer(), vec![I32, 4].answer()];
    asks(cx.begin("wasm/host.call", &args))
}

fn asks(reply: Reply) -> Ask {
    match reply {
        Reply::Ask(ask) => ask,
        Reply::Value(value) => panic!("{value:?}"),
    }
}

/// What the import's function is given, and whether a cancel ends its call.
fn given(ask: &Ask) -> (Vec<Value>, bool) {
    match ask.wants() {
        Wants::Call(_, args) => (args.clone(), true),
        Wants::Whole(wants) => match &**wants {
            Wants::Call(_, args) => (args.clone(), false),
            _ => panic!("it waits for something else"),
        },
        _ => panic!("it waits for something else"),
    }
}

fn print(reply: Result<Reply, Halt>) -> String {
    match reply {
        Ok(Reply::Value(value)) => text(&value),
        Ok(Reply::Ask(_)) => "it waits".to_owned(),
        Err(halt) => format!("{halt:?}"),
    }
}

#[test]
fn an_import_is_given_the_memory_the_state_and_its_arguments() {
    let cx = &mut Caller::default();
    let on = instance(cx, ASKS, Vec::new());
    let ask = go(cx, &on);
    let (args, ends) = given(&ask);
    assert!(!ends, "the function runs whole");
    let [memory, state, values] = &args[..] else {
        panic!("{args:?}");
    };
    assert_eq!(state.as_str().map(|s| &**s), Some("state"));
    assert_eq!(Vec::<i64>::read(values), Some(vec![I32, 4]));
    let size = |cx: &mut Caller| said(cx, "wasm/host.memory_size", std::slice::from_ref(memory));
    assert!(size(cx).contains("65536"));

    // Another operation waits for the instance.
    let other = asks(cx.begin("wasm/host.size", std::slice::from_ref(&on)));
    assert!(matches!(other.wants(), Wants::Whole(time) if matches!(**time, Wants::Time(_))));

    let answer = Tried::<_, ()>(Ok((vec![I32, 6], "next"))).answer();
    let answer = print(ask.answer(cx, &answer));
    assert!(answer.contains('7'), "{answer}");
    assert!(size(cx).contains("expired"));
    assert!(print(other.answer(cx, &Value::Unit)).contains("65536"));
    let left = cx.call("wasm/host.drop", std::slice::from_ref(&on));
    assert_eq!(left.as_str().map(|s| &**s), Some("next"));
    assert!(said(cx, "wasm/host.size", &[on]).contains("dropped"));
}

#[test]
fn an_import_that_fails_kills_the_instance() {
    let cx = &mut Caller::default();
    let on = instance(cx, ASKS, Vec::new());
    let refused = Tried::<(), _>(Err("not now")).answer();
    let answer = print(go(cx, &on).answer(cx, &refused));
    assert!(
        answer.contains("trapped") && answer.contains("not now"),
        "{answer}"
    );
    let after = said(cx, "wasm/host.size", &[on]);
    assert!(
        after.contains("dead") && after.contains("env.ask"),
        "{after}"
    );
}

#[test]
fn a_fault_of_an_import_goes_on_through_the_call() {
    let cx = &mut Caller::default();
    let on = instance(cx, ASKS, Vec::new());
    let ask = go(cx, &on);
    let fault = crate::fault("oh");
    assert_eq!(ask.fail(cx, fault.clone()).err(), Some(fault.clone()));
    let after = said(cx, "wasm/host.size", &[on]);
    assert!(after.contains("its function trapped"), "{after}");
    // So it does where the module's start function called it.
    let ask = asks(instantiate(cx, STARTS, Vec::new()));
    assert_eq!(ask.fail(cx, fault.clone()).err(), Some(fault));
}

#[test]
fn a_start_function_whose_import_fails_leaves_no_instance() {
    let cx = &mut Caller::default();
    let ask = asks(instantiate(cx, STARTS, Vec::new()));
    let refused = Tried::<(), _>(Err("not now")).answer();
    let answer = print(ask.answer(cx, &refused));
    assert_eq!(answer, "trapped import_failed env.ask not now");
}

#[test]
fn a_start_function_that_traps_is_a_trapped_call() {
    let cx = &mut Caller::default();
    // (module (func unreachable) (start 0)).
    let module =
        b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x08\x01\0\x0a\x05\x01\x03\0\0\x0b";
    let module = compiled(cx, module);
    let none = || Vec::<Vec<i64>>::new().answer();
    let names = || Vec::<&str>::new().answer();
    let given = Vec::<Value>::new().answer();
    let (limit, state) = (LIMIT.answer(), Value::Unit);
    let args = [
        module,
        names(),
        names(),
        none(),
        none(),
        none(),
        given,
        state,
        limit,
    ];
    assert_eq!(
        said(cx, "wasm/host.instantiate", &args),
        "trapped unreachable"
    );
}

#[test]
fn an_import_of_a_task_that_stops_answers_what_it_said() {
    let cx = &mut Caller::default();
    let on = instance(cx, ASKS, vec![1, I32, 8]);
    let ask = go(cx, &on);
    assert!(given(&ask).1, "a cancel ends the function");
    cx.canceled = true;
    let answer = print(ask.fail(cx, Halt::Canceled));
    assert!(answer.contains('9'), "{answer}");
    assert!(said(cx, "wasm/host.size", &[on]).contains("65536"));
}

#[test]
fn a_call_that_nobody_goes_on_with_leaves_a_dead_instance() {
    let cx = &mut Caller::default();
    let on = instance(cx, ASKS, Vec::new());
    drop(go(cx, &on));
    assert!(said(cx, "wasm/host.size", &[on]).contains("dead"));
}

#[test]
fn a_run_copies_its_input_in_and_its_output_out() {
    let cx = &mut Caller::default();
    let module = compiled(cx, SAME);
    let mut run = |name: &str, input: &[u8], limit: i64| {
        let input = Bytes::from(input).answer();
        let args = [module.clone(), name.answer(), input, limit.answer()];
        said(cx, "wasm/host.run", &args)
    };
    let same = "[104, 105]";
    assert_eq!(run("same", b"hi", LIMIT), same);
    assert!(run("nope", b"hi", LIMIT).contains("no_export"));
    assert!(run("alloc", b"hi", LIMIT).contains("must take two I32s"));
    assert!(run("same", &[0; 1 << 16], LIMIT).contains("alloc returned 8"));
    assert!(run("same", b"hi", 65535).contains("memory_limit"));
}

#[test]
fn a_memory_of_all_that_32_bits_address_has_its_size() {
    let cx = &mut Caller::default();
    // (module (memory 65536)).
    let module = b"\0asm\x01\0\0\0\x05\x05\x01\0\x80\x80\x04";
    let none = || Vec::<Vec<i64>>::new().answer();
    let names = || Vec::<&str>::new().answer();
    let args = [
        compiled(cx, module),
        names(),
        names(),
        none(),
        none(),
        none(),
        Vec::<Value>::new().answer(),
        Value::Unit,
        (1_i64 << 32).answer(),
    ];
    let on = cx.must("wasm/host.instantiate", &args);
    let size = cx.must("wasm/host.size", std::slice::from_ref(&on));
    assert_eq!(text(&size), "4294967296");
    let last = (1_i64 << 32) - 1;
    let write = [on.clone(), last.answer(), Bytes::from(&b"x"[..]).answer()];
    cx.must("wasm/host.write", &write);
    let read = |cx: &mut Caller, length: i64| {
        let args = [on.clone(), last.answer(), length.answer()];
        said(cx, "wasm/host.read", &args)
    };
    assert_eq!(read(cx, 1), "[120]");
    assert_eq!(read(cx, 2), "out_of_range 4294967296");
}

#[test]
fn numbers_cross_and_memory_has_its_limit() {
    assert_eq!(limit_of(&Int::from(-1i64)), 65536 * PAGE);
    assert_eq!(limit_of(&Int::from(2 * PAGE - 1)), PAGE);
    assert_eq!(outward(I32, u64::from(u32::MAX)), [I32, -1]);
    assert_eq!(outward(F32, 0xffc0_0001), [F32, 0xffc0_0001]);
    assert_eq!(inward(I32, -1), u64::from(u32::MAX));
    let cx = &mut Caller::default();
    let on = instance(cx, ASKS, Vec::new());
    let read = |cx: &mut Caller, at: i64, length: i64| {
        said(
            cx,
            "wasm/host.read",
            &[on.clone(), at.answer(), length.answer()],
        )
    };
    assert!(!read(cx, 65535, 1).contains("out_of_range"));
    assert!(!read(cx, 65536, 0).contains("out_of_range"));
    for (at, length) in [(65535, 2), (-1, 1), (0, -1), (i64::MAX, i64::MAX)] {
        assert!(read(cx, at, length).contains("out_of_range"));
    }
}
