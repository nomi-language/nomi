//! What an edit changes, and what is answered while it is made.

use super::*;

/// Three files: an entry, what it imports, and a test file that imports it too.
const PROJECT: [(&str, &str); 3] = [
    (
        "main.nomi",
        r#"import
    std::io
    shapes.{self, Shape, Circle, Square}
end

fn main()
    io.print(Shape.area(Circle{radius: 2}))
    io.print(shapes.describe(Square{side: 3}))
end
"#,
    ),
    (
        "shapes.nomi",
        r#"pub interface Shape
    fn area(value: self) -> Int
end

pub struct Circle
    radius: Int
end

pub struct Square
    side: Int
end

impl Shape for Circle
    fn area(value: Circle) -> Int
        value.radius * value.radius * 3
    end
end

impl Shape for Square
    fn area(value: Square) -> Int
        value.side * value.side
    end
end

pub fn describe(shape: Shape) -> String
    size = Shape.area(shape)
    "a shape of area ${size}"
end
"#,
    ),
    (
        "shapes_test.nomi",
        r#"import shapes.{Shape, Circle}

test "a circle's area"
    assert Shape.area(Circle{radius: 1}) == 3
end
"#,
    ),
];

/// `text` with a test at its end, in which `typed` stands, and the place after
/// that.
fn typed_in(text: &str, typed: &str) -> (String, (u32, u32)) {
    let line = text.matches('\n').count() as u32 + 1;
    let text = format!("{text}test \"typing\"\n    {typed}\nend\n");
    (text, (line, 4 + typed.len() as u32))
}

const DATES: &str = "import std::calendar.{Date, DateTime}\n\ntest \"a date\"\n    d = Date\"2026-05-04\"\n    assert Date.day(d) == 4\n    assert DateTime.date(DateTime\"2026-05-04T00:00:00\") == d\nend\n\n";

fn names(items: &Value) -> Vec<&str> {
    let items = items["items"].as_array().or(items.as_array());
    let items = items.into_iter().flatten();
    items.map(|x| x["label"].as_str().unwrap()).collect()
}

/// Each key is an edit and a request, and nothing waits between them. Each
/// request is answered from the text that it came after.
#[test]
fn a_burst_of_keys() {
    let folder = Folder::new("burst", &[("dates_test.nomi", DATES)]);
    let uri = folder.uri("dates_test.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, DATES);
    session.published(&uri);
    let mut asked = Vec::new();
    for typed in ["D", "Da", "Dat", "Date", "Date."] {
        let (text, (line, character)) = typed_in(DATES, typed);
        session.edit(&uri, &text);
        let params = json!({
            "textDocument": {"uri": uri},
            "position": {"line": line, "character": character},
        });
        asked.push(session.start_asking("textDocument/completion", params));
    }
    let answers: Vec<Value> = asked.iter().map(|x| session.answer(x).unwrap()).collect();
    assert!(names(&answers[1]).contains(&"DateTime"), "{}", answers[1]);
    let last = names(&answers[4]);
    assert!(last.contains(&"day") && last.contains(&"add"), "{last:?}");
    assert!(!last.contains(&"DateTime"), "{last:?}");
}

/// A server that does not wait for the check answers from the program before
/// the edit, with the places of the text that is there now.
#[test]
fn an_answer_that_does_not_wait() {
    let old = "fn f(count: Int) -> Int\n    total = count + 1\n    total\nend\n";
    let folder = Folder::new("stale", &[("main.nomi", old)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::here(&folder.0, Duration::ZERO);
    session.open(&uri, old);
    session.rest();

    let above = "// a comment\n// and another\n\n";
    let text = format!("{above}{}", old.replace("+ 1\n", "+ 1\n    tot\n"));
    session.edit(&uri, &text);
    let at = (5, 7);
    let found = session.ask_at("textDocument/completion", &uri, at, json!({}));
    let found = found.unwrap();
    assert!(names(&found).contains(&"total"), "{found}");

    // The import that comes with an item is written at the top of the text now.
    let text = format!("\n\n{}", old.replace("+ 1\n", "+ 1\n    jso\n"));
    session.edit(&uri, &text);
    let found = session.ask_at("textDocument/completion", &uri, (4, 7), json!({}));
    let found = found.unwrap();
    let items = found["items"].as_array().unwrap();
    let item = items.iter().find(|x| x["label"] == "json").unwrap();
    let item = session.ask("completionItem/resolve", item.clone()).unwrap();
    let import = &item["additionalTextEdits"][0];
    assert_eq!(import["range"]["start"]["line"], 0, "{item}");
    assert_eq!(import["newText"], "import std::json\n\n", "{item}");
}

/// A server that does not wait still has no program of a file that was just
/// opened, and one of an older text after an edit. An answer that there is no
/// earlier program for waits for the check, and so does one that edits the
/// text.
#[test]
fn an_answer_that_has_to_wait() {
    let text = "phrase items(count: Int) `{$count} items`\n\nfn main()\n    _ = items\nend\n";
    let folder = Folder::new("waits", &[("main.nomi", text)]);
    let uri = folder.uri("main.nomi");
    let opened = || {
        let mut session = Session::here(&folder.0, Duration::ZERO);
        session.open(&uri, text);
        session
    };
    let hover = opened().ask_at("textDocument/hover", &uri, (3, 9), json!({}));
    let hover = hover.unwrap().to_string();
    assert!(hover.contains("items"), "{hover}");
    assert_ne!(tokens(&mut opened(), &uri), []);

    let actions = |session: &mut Session, line: u32| {
        let place = json!({"line": line, "character": 30});
        let more = json!({
            "range": {"start": place, "end": place},
            "context": {"diagnostics": [], "only": ["refactor.rewrite"]},
        });
        let found = session.ask_at("textDocument/codeAction", &uri, (line, 30), more);
        found.unwrap()
    };
    let mut session = opened();
    let title = "Add plural forms for `$count`";
    let found = actions(&mut session, 0);
    assert_eq!(found[0]["title"], title, "{found}");
    session.rest();
    session.edit(&uri, &format!("// more\n{text}"));
    let found = actions(&mut session, 1);
    assert_eq!(found[0]["title"], title, "{found}");
    session.edit(&uri, &format!("// more\n// and more\n{text}"));
    let name = json!({"newName": "things"});
    let said = session.ask_at("textDocument/rename", &uri, (5, 9), name);
    let said = said.unwrap();
    assert_eq!(said["changes"][&uri].as_array().unwrap().len(), 2, "{said}");
}

/// A rename is of the text that it was asked about, or is refused when that
/// has changed since.
#[test]
fn a_rename_of_a_text_that_changes() {
    let text = "fn f(count: Int) -> Int\n    count + 1\nend\n";
    let folder = Folder::new("unchecked", &[("main.nomi", text)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::here(&folder.0, Duration::ZERO);
    session.open(&uri, text);
    let mut asked = Vec::new();
    for above in 1..30 {
        session.edit(&uri, &format!("{}{text}", "// more\n".repeat(above)));
        let params = json!({
            "textDocument": {"uri": uri},
            "position": {"line": above, "character": 6},
            "newName": "size",
        });
        asked.push((above, session.start_asking("textDocument/rename", params)));
    }
    let mut made = 0;
    for (above, id) in &asked {
        match session.answer(id) {
            Ok(said) => {
                let edits = said["changes"][&uri].as_array().unwrap();
                let lines: Vec<_> = { edits.iter() }
                    .map(|x| x["range"]["start"]["line"].as_u64().unwrap())
                    .collect();
                assert_eq!(lines, [*above as u64, *above as u64 + 1], "{said}");
                made = *above;
            }
            Err(why) => assert_eq!(why["code"], -32801, "{why}"),
        }
    }
    assert_eq!(made, 29, "nothing changed after the last was asked");
}

/// A hover waits for the check of the edit before it.
#[test]
fn a_hover_after_an_edit() {
    let folder = Folder::new("hover", &[("dates_test.nomi", DATES)]);
    let uri = folder.uri("dates_test.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, DATES);
    session.edit(&uri, &DATES.replace("    d = ", "    renamed = "));
    let found = session.ask_at("textDocument/hover", &uri, (3, 6), json!({}));
    let found = found.unwrap().to_string();
    assert!(found.contains("renamed"), "{found}");
}

/// The files that import a name have an error when an edit of a file that
/// neither they nor the editor has open takes the name away. The imports are in
/// a block, and the files import one another.
#[test]
fn an_edit_reaches_the_closed_files() {
    let variant = |port: u32| {
        format!(
            "import configuration.AppEnv\n\npub fn build() -> AppEnv\n    AppEnv{{port: {port}}}\nend\n"
        )
    };
    let configuration = "import\n    configuration::dev.{build as dev_build}\n    configuration::prod.{build as prod_build}\nend\n\npub struct AppEnv\n    port: Int = 3000\nend\n\npub fn load(is_dev: Bool) -> AppEnv\n    if is_dev then dev_build() else prod_build()\nend\n";
    let main = "import configuration.load\n\nfn main()\n    dbg load(True)\nend\n";
    let folder = Folder::new(
        "propagation",
        &[
            ("main.nomi", main),
            ("configuration.nomi", configuration),
            ("configuration/dev.nomi", &variant(8080)),
            ("configuration/prod.nomi", &variant(8081)),
        ],
    );
    let uri = folder.uri("configuration.nomi");
    let closed = ["dev", "prod"].map(|x| folder.uri(&format!("configuration/{x}.nomi")));
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&uri, configuration);
    session.rest();
    for uri in closed.iter().chain([&uri]) {
        assert_eq!(session.last(uri), [], "{uri}");
    }
    session.edit(&uri, &configuration.replace("AppEnv", "Config"));
    session.rest();
    for uri in &closed {
        let found = session.last(uri);
        let is_it = |x: &(u64, String)| x.0 == 0 && x.1.contains("AppEnv");
        assert!(found.iter().any(is_it), "{uri}: {found:?}");
    }
    session.edit(&uri, configuration);
    session.rest();
    for uri in &closed {
        assert_eq!(session.last(uri), [], "{uri}");
    }
}

/// Many edits at once end with what is wrong in the last of them.
#[test]
fn a_burst_of_edits() {
    let greeter = "pub fn hello() -> String\n    \"hi\"\nend\n";
    let main =
        "import\n    greeter\n    std::io\nend\n\nfn main()\n    io.print(greeter.hello())\nend\n";
    let folder = Folder::new("edits", &[("main.nomi", main), ("greeter.nomi", greeter)]);
    let (uri, at_main) = (folder.uri("greeter.nomi"), folder.uri("main.nomi"));
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&uri, greeter);
    for n in 0..50 {
        // Every other text lacks what `main.nomi` calls.
        let name = if n % 2 == 0 { "hallo" } else { "hello" };
        let text = greeter.replace("hello", name);
        session.edit(&uri, &text.replace("hi", &format!("hi {n}")));
    }
    session.rest();
    assert_eq!(session.last(&at_main), []);
    session.edit(&uri, &greeter.replace("hello", "hallo"));
    session.rest();
    let found = session.last(&at_main);
    assert!(
        matches!(&found[..], [(6, x)] if x.contains("hello")),
        "{found:?}"
    );
}

/// The requests about three open files while one of them is edited over and
/// over. None fails, except one whose text has changed, and what is said at the
/// end is what a server says that starts then.
#[test]
fn requests_between_edits() {
    let folder = Folder::new("between", &PROJECT);
    let mut session = Session::here(&folder.0, LIMIT);
    let uris = PROJECT.map(|x| folder.uri(x.0));
    for (uri, (_, text)) in uris.iter().zip(PROJECT) {
        session.open(uri, text);
    }
    session.rest();
    let mut asked = Vec::new();
    let mut last = String::new();
    for n in 0..40 {
        let body = format!("value.side * value.side + {n}");
        last = PROJECT[1].1.replace("value.side * value.side", &body);
        if n % 3 == 0 {
            // A line more, so every place after it moves.
            last = last.replace("Shape.area(shape)\n", "Shape.area(shape)\n\n");
        }
        if n == 39 {
            last = last.replace("${size}", "${sise}");
        }
        session.edit(&uris[1], &last);
        for uri in &uris {
            let place = json!({"line": n % 20, "character": 8});
            for method in [
                "textDocument/hover",
                "textDocument/definition",
                "textDocument/documentHighlight",
                "textDocument/semanticTokens/full",
                "textDocument/references",
            ] {
                let params = json!({
                    "textDocument": {"uri": uri},
                    "position": place,
                    "context": {"includeDeclaration": true},
                });
                asked.push((method, session.start_asking(method, params)));
            }
        }
    }
    for (method, id) in &asked {
        if let Err(why) = session.answer(id) {
            assert_eq!(why["code"], -32801, "{method}: {why}");
        }
    }
    session.rest();
    let mut fresh = Session::here(&folder.0, LIMIT);
    fresh.open(&uris[1], &last);
    fresh.rest();
    assert_ne!(session.last(&uris[1]), []);
    for uri in &uris {
        assert_eq!(session.last(uri), fresh.last(uri), "{uri}");
    }
}

/// What an editor writes when one of these is typed.
const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"')];

/// A document that is typed from nothing, `step` characters at a time.
/// The editor closes a bracket when it is opened, and a closed one is typed
/// over. At each key it asks what can be typed there, and at some keys all else
/// that an editor asks.
fn types(name: &str, text: &str, step: usize) {
    let folder = Folder::new(name, &[("main.nomi", "")]);
    let uri = folder.uri("main.nomi");
    // An editor that types fast has its answers from the program before.
    let mut session = Session::here(&folder.0, Duration::ZERO);
    session.open(&uri, "");
    let characters: Vec<char> = text.chars().collect();
    let (mut before, mut after) = (String::new(), String::new());
    for (n, typed) in characters.chunks(step).enumerate() {
        for &typed in typed {
            before.push(typed);
            if after.starts_with(typed) {
                after.remove(0);
            } else if let Some(pair) = PAIRS.iter().find(|x| x.0 == typed) {
                after.insert(0, pair.1);
            }
        }
        session.edit(&uri, &format!("{before}{after}"));
        let line = before.matches('\n').count() as u32;
        let last = before.rsplit('\n').next().unwrap();
        let at = (line, last.encode_utf16().count() as u32);
        let methods = match n % 16 {
            15 => protocol::REQUESTS,
            _ => &["textDocument/completion", "textDocument/signatureHelp"],
        };
        for method in methods {
            if let Err(why) = session.ask(method, protocol::params(&uri, at)) {
                assert_ne!(why["code"], -32603, "{method}: {why}\n{before}|{after}");
            }
        }
    }
    session.edit(&uri, text);
    session.rest();
    let mut fresh = Session::here(&folder.0, LIMIT);
    fresh.open(&uri, text);
    fresh.rest();
    let found = session.last(&uri);
    assert_eq!(found, fresh.last(&uri));
    let is_own = |x: &(u64, String)| x.1.starts_with("internal ");
    assert!(!found.iter().any(is_own), "{found:?}");
}

/// Types that hold themselves.
#[test]
fn types_in_a_ring_are_typed() {
    let text = "type E E end\n\ntype A B end\n\ntype B List<A> end\n\ntypealias X Y\n\ntypealias Y X\n\nfn main() end\n";
    types("ring", text, 1);
}

/// Thousands of open brackets.
#[test]
fn a_deep_nesting_is_typed() {
    let text = format!("fn main()\n  x = {}\n  todo\n", "{".repeat(3000));
    types("deep", &text, 200);
}

/// `a:` is a field of a struct or of a call until its comma or bracket.
#[test]
fn structs_without_a_name_are_typed() {
    let text = r#"import std::io

struct P
    a: Int
    b: Int
end

fn show(p: {a: Int, b: Int}, label: String) -> String
    "${label} ${p.a} ${p.b}"
end

fn main()
    total = begin
        a: Int = 1
        a + 1
    end
    a = total
    b = 2
    p = P{a:, b:}
    q = {a:, b: 3}
    {a: x, b:} = q
    io.print("${x} ${b}")
    label = "q"
    io.print(show({..q, a: x}, label:))
    io.print(case p
        P{a:, b: 2} -> "two ${a}"
        _ -> "other"
    end)
    dbg {a:}
end
"#;
    types("structs", text, 1);
}

/// Bodies that a line opens and `end` closes, in every state between.
#[test]
fn bodies_are_typed() {
    let text = r#"import std::io

enum Shape
    Circle Float
    Square Float
end

fn area(s: Shape) -> Float
    case s
        .Circle(r) ->
            d = r * 2.0
            d * r

        .Square(w) -> w * w
    end
end

fn sign(n: Int) -> String
    if n < 0 then
        "minus"
    else if n == 0 then
        "zero"
    else
        "plus"
    end
end

fn main()
    xs = [1, -2, 3]
    total = begin
        n = Iter.count(xs)
        n * 2
    end
    labels =
        xs
        |> Iter.map(fn x ->
            s = sign(x)
            "${s} ${x}"
        end)
        |> Iter.to_list()
    Some(first) = List.first(labels) else return
    io.print(if total > 2 then first else "none")
    io.print("${area(.Circle(1.0))}")
end
"#;
    types("bodies", text, 1);
}
