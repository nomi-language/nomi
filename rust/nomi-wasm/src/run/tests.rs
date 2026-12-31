use super::*;

const ASKS: &[u8] = include_bytes!("../../testdata/asks.wasm");
const STARTS: &[u8] = include_bytes!("../../testdata/starts.wasm");

fn compile(data: &[u8]) -> Result<Arc<Module>, String> {
    Compiler::new(None)?.compile(data)
}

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
    let compiler = Compiler::new(None).unwrap();
    let compile = || compiler.compile(ASKS).unwrap();
    assert!(Arc::ptr_eq(&compile(), &compile()));
}

#[test]
fn machine_code_is_kept_for_another_process() {
    let dir = format!("nomi-wasm-{}", std::process::id());
    let dir = std::env::temp_dir().join(dir);
    // How many modules a process that is given these bytes reads and compiles.
    let process = |data: &[u8]| {
        let cache = cache_in(&dir).unwrap();
        let compiler = Compiler::over(Some(cache.clone())).unwrap();
        let module = compiler.compile(data).unwrap();
        (module, cache.cache_hits(), cache.cache_misses())
    };
    let counts = |data| {
        let (_, read, compiled) = process(data);
        (read, compiled)
    };
    assert_eq!(counts(ASKS), (0, 1));
    assert_eq!(counts(STARTS), (0, 1));
    assert_eq!(counts(STARTS), (1, 0));
    let (module, read, compiled) = process(ASKS);
    assert_eq!((read, compiled), (1, 0));
    // What is read runs.
    let (live, _) = over(module.instantiate(1 << 20));
    let waits = called(live.call("go", &[41]));
    assert_eq!(over(waits.answer(Some(vec![6]))).1, [7]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_directory_that_cannot_be_is_as_none() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let compiler = Compiler::new(Some(&file.join("below"))).unwrap();
    assert!(compiler.compile(ASKS).is_ok());
}

#[test]
fn a_call_waits_for_an_import_on_any_thread() {
    let mut waits = called(live(1 << 20).call("go", &[41]));
    assert_eq!((waits.import, &waits.args[..]), (0, &[41][..]));
    // Its memory is there meanwhile, on another thread too.
    let write = |memory: &mut Memory| memory.write(7, &[9]);
    assert!(waits.with_memory(write).is_some());
    let done = std::thread::spawn(move || {
        assert_eq!(
            waits.with_memory(|memory| (memory.size(), memory.read(7, 1, <[u8]>::to_vec))),
            Some((PAGE, Some(vec![9])))
        );
        waits.answer(Some(vec![6]))
    });
    let (mut live, results) = over(done.join().unwrap());
    assert_eq!(results, [7]);
    assert_eq!(live.memory().read(7, 1, <[u8]>::to_vec), Some(vec![9]));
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
    assert_eq!(live_.memory().size(), 2 * PAGE);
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
