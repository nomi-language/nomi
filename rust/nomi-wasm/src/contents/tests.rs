use super::*;

const ASKS: &[u8] = include_bytes!("../../testdata/asks.wasm");
const STARTS: &[u8] = include_bytes!("../../testdata/starts.wasm");
const SAME: &[u8] = include_bytes!("../../testdata/same.wasm");

/// A module of these sections.
fn module(sections: &[(u8, &[u8])]) -> Vec<u8> {
    let mut whole = b"\0asm\x01\0\0\0".to_vec();
    for &(id, body) in sections {
        whole.push(id);
        whole.extend(unsigned(body.len() as u32));
        whole.extend_from_slice(body);
    }
    whole
}

#[test]
fn a_modules_functions_are_read_with_their_types() {
    let contents = read(ASKS).unwrap();
    let int = Signature {
        params: vec![Type(0x7f)],
        results: vec![Type(0x7f)],
    };
    let [ask] = &contents.imports[..] else {
        panic!("{} imports", contents.imports.len());
    };
    assert_eq!((&ask.module[..], &ask.name[..]), ("env", "ask"));
    assert!(ask.signature == int && contents.exports["go"] == int);
    assert_eq!(contents.exports["dies"], Signature::default());
    assert_eq!(contents.exports.len(), 6);
    assert_eq!(contents.functions.len(), 7);
    assert_eq!(contents.memory, Some(1));
    assert!(contents.other.is_none() && contents.start.is_none());
}

#[test]
fn a_memory_that_is_not_exported_becomes_so() {
    let contents = read(ASKS).unwrap();
    let exported = contents.with_memory_exported(ASKS).unwrap();
    let again = read(&exported).unwrap();
    assert!(!again.hidden && again.memory_name == contents.memory_name);
    assert_eq!(again.exports, contents.exports);
    // A module without a section of exports gets one, before the ones that
    // stand after it, and the name is one that is free.
    let bare = module(&[(5, b"\x01\0\x01"), (12, b"\0"), (11, b"\0")]);
    let exported = read(&bare).unwrap().with_memory_exported(&bare).unwrap();
    let want = module(&[
        (5, b"\x01\0\x01"),
        (7, b"\x01\x06memory\x02\0"),
        (12, b"\0"),
        (11, b"\0"),
    ]);
    assert_eq!(exported, want);
    let global = b"\x01\x7f\0\x41\0\x0b";
    let taken = module(&[
        (5, b"\x01\0\x01"),
        (6, global),
        (7, b"\x01\x06memory\x03\0"),
    ]);
    assert_eq!(read(&taken).unwrap().memory_name, "memory_");
}

/// What each kind of mistake is called.
#[test]
fn bytes_that_are_no_module_are_refused_in_wazeros_words() {
    let cut = |at: usize| SAME[..at].to_vec();
    let cases: &[(Vec<u8>, &str)] = &[
        (Vec::new(), "invalid magic number"),
        (b"no module".to_vec(), "invalid magic number"),
        (b"\0asm\x02\0\0\0".to_vec(), "invalid version header"),
        (cut(9), "get size of section type: EOF"),
        (
            cut(14),
            "section type: read 0-th type: could not read result count: EOF",
        ),
        (module(&[(3, b"\0"), (1, b"\0")]), "invalid section order"),
        (module(&[(14, b"")]), "invalid section order"),
        (
            module(&[(1, b"\0\0")]),
            "section type: invalid section length: expected to be 2 but got 1",
        ),
        (
            module(&[(1, b"\x01\x60\x01\x55\0")]),
            "section type: read 0-th type: could not read parameter types: \
             invalid value type: 85",
        ),
        (
            module(&[(1, b"\x01\x60\0\0"), (3, b"\x01\0")]),
            "function and code section have inconsistent lengths: 1 != 0",
        ),
        (
            module(&[(2, b"\x01\0\x01n\x02\0\x01")]),
            "import[0] has an empty module name",
        ),
        (
            module(&[(5, b"\x01\x01\x05\x02")]),
            "section memory: min 5 pages (320 Ki) > max 2 pages (128 Ki)",
        ),
        (
            module(&[(7, b"\x01\x01a\0\x07")]),
            "unknown function for export[\"a\"]",
        ),
        (
            module(&[
                (1, b"\x01\x60\x01\x7f\0"),
                (3, b"\x01\0"),
                (8, b"\0"),
                (10, b"\x01\x02\0\x0b"),
            ]),
            "invalid start function: func[0] must have an empty (nullary) signature: i32_v",
        ),
        (
            module(&[(6, b"\x01\x7f\0\x41\xff\xff\xff\xff\x4f\x0b")]),
            "global[0]: read value: overflows a 32-bit integer",
        ),
        (
            module(&[(1, b"\x01\x4e\x01\x60\0\0")]),
            "std::wasm cannot run this module: the module declares a type of the form 0x4e, \
             which std::wasm does not run",
        ),
        (
            module(&[(0, b"\x01x")]),
            "failed to read custom section name[x]: EOF",
        ),
    ];
    for (data, want) in cases {
        match read(data) {
            Err(why) => assert_eq!(why, *want),
            Ok(_) => panic!("a module, and not: {want}"),
        }
    }
}

#[test]
fn a_module_cut_anywhere_is_read_or_refused() {
    for module in [ASKS, SAME] {
        for at in 0..module.len() {
            let _ = read(&module[..at]);
            for byte in [0, 0x7f, 0x80, 0xff] {
                let mut other = module.to_vec();
                other[at] = byte;
                let _ = read(&other);
            }
        }
    }
}

#[test]
fn signed_numbers_are_read_to_their_width() {
    let read = |data, bits| Reader { data, at: 0 }.signed(bits);
    assert_eq!(read(b"\x7f", 32), Ok(-1));
    assert_eq!(read(b"\x80\x80\x80\x80\x78", 32), Ok(i64::from(i32::MIN)));
    assert_eq!(read(b"\xff\xff\xff\xff\x07", 32), Ok(i64::from(i32::MAX)));
    assert!(read(b"\xff\xff\xff\xff\x0f", 32).is_err());
    let least = b"\x80\x80\x80\x80\x80\x80\x80\x80\x80\x7f";
    assert_eq!(read(least, 64), Ok(i64::MIN));
    assert!(read(b"\x80", 32).is_err());
}

#[test]
fn a_memory_is_limited_to_so_many_pages() {
    let of = |memory: &[u8], pages| {
        let data = module(&[(5, memory), (12, b"\0")]);
        limited(&read(&data).unwrap(), &data, pages)
    };
    let with = |memory: &[u8]| Some(module(&[(5, memory), (12, b"\0")]));
    assert_eq!(of(b"\x01\0\x01", 300), with(b"\x01\x01\x01\xac\x02"));
    assert_eq!(of(b"\x01\x01\x01\x09", 3), with(b"\x01\x01\x01\x03"));
    // It has what it starts with.
    assert_eq!(of(b"\x01\x01\x05\x09", 3), with(b"\x01\x01\x05\x05"));
    assert_eq!(of(b"\x01\x01\x01\x03", 3), None);
    assert_eq!(limited(&read(STARTS).unwrap(), STARTS, 0), None);
}
