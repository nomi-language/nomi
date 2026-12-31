//! The grammar that the site and the editors color code with. Its module,
//! `tree-sitter-nomi.wasm`, is committed, and nothing builds it but
//! `make build-tour-grammar-wasm`, which needs Docker. So it is held to the
//! parser beside it, `src/parser.c`, and each query to the names that it has: a
//! query with one that it does not have is refused whole, and then nothing is
//! colored.
//!
//! The names are read from the module as tree-sitter reads them, from the
//! `TSLanguage` that its one function answers. A grammar with the same names and
//! other rules is not told apart.
//!
//! [`programs`] holds the rules of `src/parser.c` to the compiler's parser.

mod language;
mod programs;

use std::collections::BTreeSet;

use crate::files::{firsts, none, read, regex, root, tracked};

const MODULE: &str = "tree-sitter-nomi/tree-sitter-nomi.wasm";
const PARSER: &str = "tree-sitter-nomi/src/parser.c";
const REBUILD: &str = "make build-tour-grammar-wasm builds the module";

/// Where the queries of code are, the canonical ones first.
const QUERIES: [&str; 4] = [
    "tree-sitter-nomi/queries/",
    "editors/zed/languages/nomi/",
    "editors/helix/runtime/queries/nomi/",
    "editors/nvim/queries/nomi/",
];

/// The numbers that a `TSLanguage` of version 14 starts with, by their names in
/// `parser.c` (`src/tree_sitter/parser.h`). The last has two bytes, and pointers
/// follow.
const NUMBERS: [&str; 10] = [
    "LANGUAGE_VERSION",
    "SYMBOL_COUNT",
    "ALIAS_COUNT",
    "TOKEN_COUNT",
    "EXTERNAL_TOKEN_COUNT",
    "STATE_COUNT",
    "LARGE_STATE_COUNT",
    "PRODUCTION_ID_COUNT",
    "FIELD_COUNT",
    "MAX_ALIAS_SEQUENCE_LENGTH",
];

/// Where the pointers to the names of its nodes and of its fields are.
const SYMBOL_NAMES: usize = 56;
const FIELD_NAMES: usize = 60;

/// What a grammar says of itself.
#[derive(PartialEq, Debug)]
struct Language {
    numbers: Vec<usize>,
    /// The names of its nodes and of its tokens, by their numbers.
    symbols: Vec<String>,
    /// The names of its fields. The first is of none.
    fields: Vec<String>,
}

/// The bytes of a part of a module, read from the first.
struct Bytes<'b>(&'b [u8]);

impl<'b> Bytes<'b> {
    fn byte(&mut self) -> u8 {
        self.take(1)[0]
    }

    fn take(&mut self, count: usize) -> &'b [u8] {
        let (first, rest) = self.0.split_at(count);
        self.0 = rest;
        first
    }

    /// An integer, seven bits to a byte. One with a sign that is not negative
    /// is written the same.
    fn number(&mut self) -> usize {
        let mut out = 0;
        for shift in (0..).step_by(7) {
            let byte = self.byte();
            out |= usize::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                break;
            }
        }
        out
    }

    /// Bytes with their count before them.
    fn counted(&mut self) -> &'b [u8] {
        let count = self.number();
        self.take(count)
    }

    /// The names of the globals that the module imports, and how many functions
    /// it does.
    fn imports(&mut self) -> (Vec<&'b [u8]>, usize) {
        let (mut globals, mut functions) = (Vec::new(), 0);
        for _ in 0..self.number() {
            let _module = self.counted();
            let name = self.counted();
            let limits = |x: &mut Bytes| {
                let flags = x.byte();
                for _ in 0..=(flags & 1) {
                    x.number();
                }
            };
            match self.byte() {
                0 => {
                    self.number();
                    functions += 1;
                }
                1 => {
                    self.byte();
                    limits(self);
                }
                2 => limits(self),
                _ => {
                    self.take(2);
                    globals.push(name);
                }
            }
        }
        (globals, functions)
    }

    /// The address that an expression answers, from where the module's data
    /// starts: `__memory_base`, or a constant, or the one more than the other.
    fn address(&mut self, globals: &[&[u8]]) -> usize {
        let mut out = 0;
        loop {
            match self.byte() {
                0x23 => assert_eq!(globals[self.number()], b"__memory_base"),
                0x41 => out = self.number(),
                0x6a => {}
                0x0b => return out,
                other => panic!("{MODULE}: {other:#x} is no part of an address"),
            }
        }
    }
}

/// The grammar that a module has.
fn of_module(module: &[u8]) -> Language {
    assert_eq!(&module[..8], b"\0asm\x01\0\0\0", "{MODULE} is no module");
    let mut sections = Bytes(&module[8..]);
    let mut section: [&[u8]; 256] = [&[]; 256];
    while !sections.0.is_empty() {
        let id = sections.byte();
        section[usize::from(id)] = sections.counted();
    }
    let [imports, exports, code, data] = [2, 7, 10, 11].map(|x: usize| Bytes(section[x]));
    let (mut imports, mut exports, mut code, mut data) = (imports, exports, code, data);
    let (globals, imported) = imports.imports();
    let mut function = None;
    for _ in 0..exports.number() {
        let name = exports.counted();
        let (_kind, at) = (exports.byte(), exports.number());
        if name == b"tree_sitter_nomi" {
            function = Some(at - imported);
        }
    }
    code.number();
    for _ in 0..function.unwrap() {
        code.counted();
    }
    let mut body = Bytes(code.counted());
    assert_eq!(body.number(), 0, "the function has variables");
    let at = body.address(&globals);
    assert_eq!((data.number(), data.number()), (1, 0), "it has more data");
    assert_eq!(data.address(&globals), 0, "its data starts elsewhere");
    let data = data.counted();

    let long = |at: usize| {
        let bytes = data[at..at + 4].try_into().unwrap();
        u32::from_le_bytes(bytes) as usize
    };
    let last = NUMBERS.len() - 1;
    let mut numbers: Vec<usize> = (0..last).map(|i| long(at + 4 * i)).collect();
    // Another version has its fields in another order.
    assert_eq!(numbers[0], 14, "the version of {MODULE}");
    numbers.push(long(at + 4 * last) & 0xffff);
    let names = |from: usize, count: usize| {
        let pointers = (0..count).map(|i| long(long(at + from) + 4 * i));
        let name = |at| match at {
            0 => String::new(),
            _ => {
                let bytes = data[at..].split(|x| *x == 0).next().unwrap();
                String::from_utf8_lossy(bytes).into_owned()
            }
        };
        pointers.map(name).collect()
    };
    Language {
        symbols: names(SYMBOL_NAMES, numbers[1] + numbers[2]),
        fields: names(FIELD_NAMES, numbers[8] + 1),
        numbers,
    }
}

/// The text of a string of C's or of a query's.
fn unquoted(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some('r') => '\r',
                other => other.unwrap_or(c),
            },
            c => c,
        });
    }
    out
}

/// The grammar that `parser.c` has.
fn of_parser(source: &str) -> Language {
    let number = |name: &&str| {
        let found = firsts(&format!(r"(?m)^#define {name} (\d+)$"), source);
        found[0].parse().unwrap()
    };
    let names = |table: &str| {
        let head = format!("static const char * const {table}[] = {{");
        let (_, rest) = source.split_once(&head).unwrap();
        let (body, _) = rest.split_once("\n};").unwrap();
        let entry = r#"(?m)^ *\[\w+\] = (NULL|"(?:[^"\\]|\\.)*"),$"#;
        let entries = firsts(entry, body).into_iter();
        let name = |x: &str| {
            x.strip_prefix('"')
                .map_or(String::new(), |x| unquoted(&x[..x.len() - 1]))
        };
        entries.map(name).collect()
    };
    Language {
        numbers: NUMBERS.iter().map(number).collect(),
        symbols: names("ts_symbol_names"),
        fields: names("ts_field_names"),
    }
}

fn committed() -> Language {
    of_module(&std::fs::read(root().join(MODULE)).unwrap())
}

#[test]
fn the_module_is_the_parsers() {
    let (module, parser) = (committed(), of_parser(&read(PARSER)));
    let names = |x: &Language| [x.symbols.clone(), x.fields.clone()].concat();
    let numbers = module.numbers.iter().zip(&parser.numbers).zip(NUMBERS);
    let numbers = numbers.filter(|(x, _)| x.0 != x.1);
    let mut wrong: Vec<String> = numbers
        .map(|((module, parser), name)| format!("{name} is {module} in the module, and {parser}"))
        .collect();
    let (own, others) = (names(&module), names(&parser));
    println!("{} names", own.len());
    assert!(own.len() > 300);
    if own != others {
        let named: Vec<_> = own.iter().zip(&others).filter(|(x, y)| x != y).collect();
        wrong.push(format!(
            "{named:?} of {} and {} names",
            own.len(),
            others.len()
        ));
    }
    if !wrong.is_empty() {
        wrong.push(REBUILD.to_string());
    }
    none(&wrong);
}

/// A name that a query asks a grammar for.
#[derive(PartialEq, Debug)]
enum Named {
    Node(String),
    Field(String),
}

/// The names in a query, each with its line. What is in a `(#predicate? ...)` is
/// the predicate's, and what follows `@` is what the query calls a match.
fn named(query: &str) -> Result<Vec<(usize, Named)>, String> {
    let token = r##""(?:[^"\\\n]|\\.)*"|;[^\n]*|@[\w.-]+|#[\w?!-]+|![\w.-]+|[\w-][\w.-]*:?|\S"##;
    let token = regex(token);
    let mut out = Vec::new();
    let mut open = Vec::new();
    for (text, line) in query.lines().zip(1..) {
        let mut before = "";
        for word in token.find_all_in(text) {
            let first = word.chars().next().unwrap_or_default();
            let is_predicate = open.contains(&'#');
            let is_name = first.is_alphanumeric() || "_-".contains(first);
            match first {
                '#' if before == "(" => {
                    open.pop();
                    open.push('#');
                }
                '(' | '[' => open.push(first),
                ')' | ']' => {
                    let closes = open.pop();
                    if (closes == Some('[')) != (first == ']') || closes.is_none() {
                        return Err(format!("{line}: {first} closes nothing"));
                    }
                }
                _ if is_predicate => {}
                // The wildcard, and the nodes that every grammar has.
                _ if ["_", "ERROR", "MISSING"].contains(&word) => {}
                '"' if word.len() > 1 => {
                    let name = unquoted(&word[1..word.len() - 1]);
                    out.push((line, Named::Node(name)));
                }
                '!' if word.len() > 1 => {
                    out.push((line, Named::Field(word[1..].to_string())));
                }
                _ if is_name => out.push(match word.strip_suffix(':') {
                    Some(field) => (line, Named::Field(field.to_string())),
                    None => (line, Named::Node(word.to_string())),
                }),
                '@' if word.len() > 1 => {}
                ';' | '.' | '?' | '*' | '+' => {}
                _ => return Err(format!("{line}: {word} is no part of a query")),
            }
            before = word;
        }
    }
    match open.pop() {
        Some(open) => Err(format!("{open} is not closed")),
        None => Ok(out),
    }
}

#[test]
fn a_query_is_read_for_the_names_it_asks_for() {
    let node = |x: &str| Named::Node(x.to_string());
    let field = |x: &str| Named::Field(x.to_string());
    let query = "; a (comment)\n(call function: (name) @f !args [\"fn\" \"\\\"\"] . (_)*\n  (#eq? @f \"no )\") (ERROR))\n";
    let expect = vec![
        (2, node("call")),
        (2, field("function")),
        (2, node("name")),
        (2, field("args")),
        (2, node("fn")),
        (2, node("\"")),
    ];
    assert_eq!(named(query), Ok(expect));
    for wrong in ["(a", "(a]", "a)", "(\"a)"] {
        assert!(named(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_query_names_what_the_grammar_has() {
    let language = committed();
    let symbols: BTreeSet<&String> = language.symbols.iter().collect();
    let fields: BTreeSet<&String> = language.fields[1..].iter().collect();
    let mut files = Vec::new();
    for dir in QUERIES {
        let own = tracked(&[dir]).into_iter().filter(|x| x.ends_with(".scm"));
        let before = files.len();
        files.extend(own);
        assert!(files.len() > before, "{dir} has no query");
    }
    let mut wrong = Vec::new();
    let mut count = 0;
    for file in &files {
        let all = match named(&read(file)) {
            Ok(all) => all,
            Err(why) => {
                wrong.push(format!("{file}:{why}"));
                continue;
            }
        };
        if all.is_empty() {
            wrong.push(format!("{file} names nothing"));
        }
        count += all.len();
        for (line, name) in all {
            let is_there = match &name {
                Named::Node(name) => symbols.contains(name),
                Named::Field(name) => fields.contains(name),
            };
            if !is_there {
                wrong.push(format!("{file}:{line}: the grammar has no {name:?}"));
            }
        }
    }
    println!("{count} names in {} queries", files.len());
    if !wrong.is_empty() {
        wrong.push(format!("a name is wrong, or the module is old: {REBUILD}"));
    }
    none(&wrong);
}
