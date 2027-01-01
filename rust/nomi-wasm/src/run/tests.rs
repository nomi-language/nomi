use super::*;

const ASKS: &[u8] = include_bytes!("../../testdata/asks.wasm");
const STARTS: &[u8] = include_bytes!("../../testdata/starts.wasm");

fn compile(data: &[u8]) -> Result<Arc<Module>, String> {
    Compiler::new(None)?.compile(data)
}

fn live(limit: u64) -> Live {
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

/// What a process of [`machine_code_is_kept_for_another_process`] is told: the
/// directory, and whether it finds the machine code there.
const KEPT: &str = "NOMI_WASM_TEST_KEPT";
const FINDS: &str = "NOMI_WASM_TEST_FINDS";

#[test]
#[ignore = "a process that the test below starts"]
fn a_process_with_a_directory() {
    let dir = std::env::var_os(KEPT).unwrap();
    let finds = std::env::var(FINDS).unwrap() == "true";
    let cache = cache_in(Path::new(&dir)).unwrap();
    let compiler = Compiler::over(Some(cache.clone())).unwrap();
    let modules = [ASKS, STARTS].map(|data| compiler.compile(data).unwrap());
    // How many modules it read and how many it compiled.
    let want = if finds { (2, 0) } else { (0, 2) };
    assert_eq!((cache.cache_hits(), cache.cache_misses()), want);
    // What is read runs.
    let (live, _) = over(modules[0].instantiate(1 << 20));
    let waits = called(live.call("go", &[41]));
    assert_eq!(over(waits.answer(Some(vec![6]))).1, [7]);
}

/// wasmtime writes to the directory from a thread that nothing waits for, and
/// that ends with its process.
#[test]
fn machine_code_is_kept_for_another_process() {
    let dir = format!("nomi-wasm-{}", std::process::id());
    let dir = std::env::temp_dir().join(dir);
    for finds in ["false", "true"] {
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact"])
            .arg("run::tests::a_process_with_a_directory")
            .env(KEPT, &dir)
            .env(FINDS, finds)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
    }
    // It is there, so the processes ran the test.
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
    assert_eq!(call("load", &[PAGE - 3]), Trap::OutOfBounds);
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
fn a_memory_has_all_that_32_bits_address() {
    // (module (memory 65536)).
    let module = b"\0asm\x01\0\0\0\x05\x05\x01\0\x80\x80\x04";
    let all = u64::from(MOST_PAGES) * PAGE;
    let module = compile(module).unwrap();
    assert!(module.starts_within(all) && !module.starts_within(all - 1));
    let (mut live, _) = over(module.instantiate(all));
    assert_eq!(live.memory().size(), 1 << 32);
}

#[test]
fn a_start_function_fails_as_a_call_does() {
    // (module (memory 1) (func ...) (start 0)), of a function with this body.
    let starts = |body: &[u8]| {
        let (size, all) = (body.len() as u8 + 1, body.len() as u8 + 3);
        let head = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x05\x03\x01\0\x01\x08\x01\0";
        [&head[..], &[10, all, 1, size, 0], body].concat()
    };
    let limit = |module: &[u8]| trap(compile(module).unwrap().instantiate(PAGE));
    assert_eq!(limit(&starts(b"\0\x0b")), Trap::Unreachable);
    let deep = Trap::Other("stack overflow".to_owned());
    assert_eq!(limit(&starts(b"\x10\0\x0b")), deep);
    // It asks for a page more, and dies.
    let grows = starts(b"\x41\x01\x40\0\x1a\0\x0b");
    assert_eq!(limit(&grows), Trap::MemoryLimit);
    // No function runs in one whose data, at the end of its page, does not fit.
    let data = b"\x0b\x0a\x01\0\x41\xff\xff\x03\x0b\x02aa";
    let outside = [&starts(b"\0\x0b")[..], data].concat();
    match compile(&outside).unwrap().instantiate(PAGE) {
        Now::Over(Err(Failed::Uninstantiated(why))) => {
            assert_eq!(why, "data[0]: out of bounds memory access")
        }
        _ => panic!("no reason"),
    }
    let module = compile(STARTS).unwrap();
    let waits = called(module.instantiate(0));
    assert_eq!(waits.args, [3]);
    let stopped = waits.answer(None);
    assert!(matches!(stopped, Now::Over(Err(Failed::Stopped))));
    let waits = called(module.instantiate(0));
    over(waits.answer(Some(vec![0])));
}
