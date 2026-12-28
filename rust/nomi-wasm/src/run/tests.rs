use super::*;

const ASKS: &[u8] = include_bytes!("../../testdata/asks.wasm");
const STARTS: &[u8] = include_bytes!("../../testdata/starts.wasm");

fn live(limit: usize) -> Live {
    match compile(ASKS).unwrap().instantiate(limit) {
        Now::Over(Ok((live, _))) => live,
        _ => panic!("no instance"),
    }
}

fn called(now: Now) -> Called {
    match now {
        Now::Called(called) => called,
        _ => panic!("it does not wait for an import"),
    }
}

fn over(now: Now) -> (Live, Vec<u64>) {
    match now {
        Now::Over(Ok(over)) => over,
        _ => panic!("it does not end well"),
    }
}

fn trap(now: Now) -> Trap {
    match now {
        Now::Over(Err(Failed::Trap(trap))) => trap,
        _ => panic!("no trap"),
    }
}

#[test]
fn the_same_bytes_are_compiled_once() {
    let (a, b) = (compile(ASKS).unwrap(), compile(ASKS).unwrap());
    assert!(Arc::ptr_eq(&a, &b));
}

#[test]
fn a_call_waits_for_an_import_on_any_thread() {
    let mut waits = called(live(1 << 20).call("go", &[41]));
    assert_eq!((waits.import, &waits.args[..]), (0, &[41][..]));
    // Its memory is there meanwhile, on another thread too.
    let write = |memory: &mut [u8]| memory[7] = 9;
    assert!(waits.with_memory(write).is_some());
    let done = std::thread::spawn(move || {
        assert_eq!(
            waits.with_memory(|memory| (memory.len(), memory[7])),
            Some((PAGE, 9))
        );
        waits.answer(Some(vec![6]))
    });
    let (mut live, results) = over(done.join().unwrap());
    assert_eq!(results, [7]);
    assert_eq!(live.memory()[7], 9);
}

#[test]
fn a_call_ends_at_an_import_that_does_not_answer() {
    let waits = called(live(1 << 20).call("go", &[1]));
    assert!(matches!(
        waits.answer(None),
        Now::Over(Err(Failed::Stopped))
    ));
    // And when nobody goes on with it.
    drop(called(live(1 << 20).call("go", &[1])));
}

#[test]
fn a_call_that_fails_says_how() {
    let call = |name: &str, args: &[u64]| trap(live(2 * PAGE).call(name, args));
    assert_eq!(call("dies", &[]), Trap::Unreachable);
    assert_eq!(call("load", &[PAGE as u64 - 3]), Trap::OutOfBounds);
    assert_eq!(call("deep", &[]), Trap::Other("stack overflow".to_owned()));
}

#[test]
fn a_memory_grows_to_its_limit() {
    let grow = |live: Live, by: u64| over(live.call("grow", &[by]));
    let (live_, was) = grow(live(2 * PAGE), 1);
    assert_eq!(was, [1]);
    let (mut live_, was) = grow(live_, 1);
    assert_eq!(was, [u64::from(u32::MAX)]);
    assert_eq!(live_.memory().len(), 2 * PAGE);
    // The limit is what it died of. What the module itself says is the most
    // is not.
    assert_eq!(trap(live_.call("grow_and_die", &[1])), Trap::MemoryLimit);
    let dies = live(2 * PAGE).call("grow_and_die", &[3]);
    assert_eq!(trap(dies), Trap::Unreachable);
}

#[test]
fn a_start_function_that_fails_leaves_a_trace() {
    let module = compile(STARTS).unwrap();
    let waits = called(module.instantiate(0));
    assert_eq!(waits.args, [3]);
    let Now::Over(Err(Failed::Uninstantiated(why))) = waits.answer(None) else {
        panic!("an instance");
    };
    let want = "start function[1] failed: std::wasm: an import failed (recovered by wazero)\n\
                wasm stack trace:\n\tenv.ask(i32) i32\n\t.$1()";
    assert_eq!(why, want);
    let waits = called(module.instantiate(0));
    over(waits.answer(Some(vec![0])));
}
