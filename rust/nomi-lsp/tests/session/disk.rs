//! Files that are closed, that something else writes, and that are open too.

use super::*;

const LIB: &str = "/// Doubles n.\npub fn double(n: Int) -> Int\n    n * 2\nend\n\npub struct Pair\n    a: Int\nend\n";

/// `lib.nomi`, two files that use its function, and two that do not.
fn project(name: &str) -> Folder {
    let a = "import lib\n\npub fn quad(n: Int) -> Int\n    lib.double(lib.double(n))\nend\n";
    let b = "import lib.{double}\n\npub fn six(n: Int) -> Int\n    double(n) + double(n) + double(n)\nend\n";
    let main = "import a\n\nfn main()\n    dbg a.quad(1)\nend\n";
    let files = [
        ("lib.nomi", LIB),
        ("a.nomi", a),
        ("b.nomi", b),
        ("c.nomi", "pub fn other() -> Int\n    1\nend\n"),
        ("main.nomi", main),
    ];
    Folder::new(name, &files)
}

/// The files of `places`, each with how many are in it.
fn counts<'a>(folder: &Folder, uris: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
    let root = folder.uri("");
    let mut out = BTreeMap::new();
    for uri in uris {
        let name = uri.strip_prefix(&*root).unwrap_or(uri);
        let name = name.trim_start_matches('/').to_string();
        *out.entry(name).or_default() += 1;
    }
    out.into_iter().collect()
}

/// The uses of a name are found, and written, in open and in closed files.
#[test]
fn a_name_in_open_and_in_closed_files() {
    let folder = project("uses");
    let (at_lib, at_b) = (folder.uri("lib.nomi"), folder.uri("b.nomi"));
    let mut session = Session::new(&folder.0);
    session.open(&at_lib, LIB);
    // This text has one use fewer than the disk's.
    let b = "import lib.{double}\n\npub fn six(n: Int) -> Int\n    double(n) + double(n)\nend\n";
    let all =
        |of_b| [("a.nomi", 2), ("b.nomi", of_b), ("lib.nomi", 1)].map(|x| (x.0.to_string(), x.1));
    for of_b in [4, 3, 4] {
        match of_b {
            3 => session.open(&at_b, b),
            // The disk's is what counts again once the file is closed.
            _ => session.close(&at_b),
        }
        let more = json!({"context": {"includeDeclaration": true}});
        let found = session.ask_at("textDocument/references", &at_lib, (1, 8), more);
        let found = found.unwrap();
        let uris = found.as_array().unwrap().iter();
        let uris = uris.map(|x| x["uri"].as_str().unwrap());
        assert_eq!(counts(&folder, uris), all(of_b));

        let name = json!({"newName": "twice"});
        let edit = session.ask_at("textDocument/rename", &at_lib, (1, 8), name);
        let edit = edit.unwrap();
        let changes = edit["changes"].as_object().unwrap().iter();
        let uris = changes.flat_map(|x| x.1.as_array().unwrap().iter().map(|_| x.0.as_str()));
        assert_eq!(counts(&folder, uris), all(of_b));
    }
    // The name in an import leads to the closed file that declares it.
    session.close(&at_lib);
    session.open(&at_b, b);
    let found = session.ask_at("textDocument/definition", &at_b, (0, 13), json!({}));
    let found = found.unwrap();
    let found = found.get(0).unwrap_or(&found);
    assert_eq!(found["uri"], at_lib);
    let start = json!({"line": 1, "character": 7});
    assert_eq!(found["range"]["start"], start, "{found}");
}

/// A close leaves what the disk has, and what is opened then has its own.
#[test]
fn a_file_that_is_closed_and_opened_again() {
    let folder = Folder::new("again", &[("shapes.nomi", SHAPES)]);
    let uri = folder.uri("shapes.nomi");
    let wrong = SHAPES.replace("side * side", "side * sise");
    let mut session = Session::here(&folder.0, LIMIT);
    for _ in 0..2 {
        session.open(&uri, &wrong);
        session.rest();
        let found = session.last(&uri);
        assert!(
            matches!(&found[..], [(1, x)] if x.contains("sise")),
            "{found:?}"
        );
        session.close(&uri);
        session.rest();
        assert_eq!(session.last(&uri), []);
    }
    // What the disk has is what is wrong once the file is closed.
    folder.write("shapes.nomi", &wrong);
    session.open(&uri, SHAPES);
    session.rest();
    assert_eq!(session.last(&uri), []);
    session.close(&uri);
    session.rest();
    assert_eq!(session.last(&uri).len(), 1);
}

/// An open file is the editor's. What is written to the disk below it counts
/// once it is closed.
#[test]
fn an_open_file_that_is_written() {
    let main = format!("import std::io\n{MAIN}");
    let folder = Folder::new("below", &[("main.nomi", &main), ("shapes.nomi", SHAPES)]);
    let (at_main, at_shapes) = (folder.uri("main.nomi"), folder.uri("shapes.nomi"));
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&at_main, &main);
    session.open(&at_shapes, SHAPES);
    session.rest();
    folder.write("shapes.nomi", &SHAPES.replace("area", "size"));
    session.on_disk(&[(&at_shapes, 2)]);
    session.rest();
    assert_eq!(session.last(&at_main), []);
    session.close(&at_shapes);
    session.rest();
    let found = session.last(&at_main);
    assert!(found.iter().any(|x| x.1.contains("area")), "{found:?}");
    // It is closed now, so what is written counts at once.
    folder.write("shapes.nomi", SHAPES);
    session.on_disk(&[(&at_shapes, 2)]);
    session.rest();
    assert_eq!(session.last(&at_main), []);
}

/// What was wrong in a file is gone with it, and so is what it gave to others.
#[test]
fn a_file_that_is_deleted() {
    let main = format!("import std::io\n{MAIN}");
    let wrong = format!("{SHAPES}\nfn other() -> Int\n    \"text\"\nend\n");
    let folder = Folder::new("deleted", &[("main.nomi", &main), ("shapes.nomi", &wrong)]);
    let (at_main, at_shapes) = (folder.uri("main.nomi"), folder.uri("shapes.nomi"));
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&at_main, &main);
    session.rest();
    assert_eq!(session.last(&at_shapes).len(), 1);
    fs::remove_file(folder.0.join("shapes.nomi")).unwrap();
    session.on_disk(&[(&at_shapes, 3)]);
    session.rest();
    assert_eq!(session.last(&at_shapes), []);
    let found = session.last(&at_main);
    assert!(found.iter().any(|x| x.1.contains("shapes")), "{found:?}");
    // It is there again, with nothing wrong in it.
    folder.write("shapes.nomi", SHAPES);
    session.on_disk(&[(&at_shapes, 1)]);
    session.rest();
    assert_eq!(
        (session.last(&at_shapes), session.last(&at_main)),
        (vec![], vec![])
    );
}

/// An impl of an interface and a type that are both of other files is an error
/// of the file that it is in, whether that is open or closed, and however many
/// programs have the file.
#[test]
fn an_impl_that_is_wrong_in_an_imported_file() {
    let own = "pub struct Box\n    n: Int\nend\n";
    let child = format!("{own}\nimpl Display for Bool\n    fn to_string(_b: Bool) -> String\n        \"b\"\n    end\nend\n");
    let main =
        "import\n    std::io\n    child.Box\nend\n\nfn main()\n    io.inspect(Box{n: 1})\nend\n";
    let app = "import\n    std::io\n    fx::child.Box\nend\n\nfn main()\n    io.inspect(Box{n: 1})\nend\n";
    let folder = Folder::new(
        "orphan",
        &[
            ("app/nomi.toml", "[package]\nname = \"app\"\nentry_points = [\"main\", \"tool\", \"other\"]\n\n[dependencies]\nfx = { dir = \"../fx\" }\n"),
            ("app/main.nomi", main),
            ("app/tool.nomi", main),
            ("app/other.nomi", app),
            ("app/child.nomi", &child),
            ("fx/nomi.toml", "[package]\nname = \"fx\"\n"),
            ("fx/child.nomi", &child),
        ],
    );
    let users = ["main", "tool", "other"].map(|x| folder.uri(&format!("app/{x}.nomi")));
    let children = ["app", "fx"].map(|x| folder.uri(&format!("{x}/child.nomi")));
    let mut session = Session::here(&folder.0, LIMIT);
    for uri in &users {
        session.open(uri, if uri.contains("other") { app } else { main });
    }
    for is_open in [false, true] {
        if is_open {
            children.iter().for_each(|x| session.open(x, &child));
        }
        session.rest();
        for uri in &children {
            let found = session.last(uri);
            let at = found.iter().position(|x| x.1.starts_with("orphan impl:"));
            let at = at.unwrap_or_else(|| panic!("{uri}: {found:?}"));
            let start = &session.last[uri][at]["range"]["start"];
            assert_eq!(start, &json!({"line": 5, "character": 7}));
            let others = found.iter().filter(|x| x.1.starts_with("orphan impl:"));
            assert_eq!(others.count(), 1, "{found:?}");
        }
        for uri in &users {
            assert_eq!(session.last(uri), [], "{uri}");
        }
    }
    children.iter().for_each(|x| session.edit(x, own));
    session.rest();
    for uri in &children {
        assert_eq!(session.last(uri), [], "{uri}");
    }
}

/// The files of a folder with several projects are checked, and those of
/// `testdata` are not. Nothing is opened for that.
#[test]
fn the_files_of_a_folder() {
    let user = "import lib\n\npub fn f() -> Int\n    lib.triple(1)\nend\n";
    let folder = Folder::new(
        "projects",
        &[
            ("one/nomi.toml", "[package]\nname = \"one\"\n"),
            ("one/lib.nomi", LIB),
            ("one/user.nomi", user),
            ("two/nomi.toml", "[package]\nname = \"two\"\n"),
            ("two/lib.nomi", &LIB.replace("double", "triple")),
            ("two/user.nomi", user),
            ("testdata/broken/main.nomi", "fn main(\n"),
        ],
    );
    let mut session = Session::here(&folder.0, LIMIT);
    session.rest();
    let wrong = session.last.iter().filter(|x| *x.1 != json!([]));
    let wrong: Vec<&String> = wrong.map(|x| x.0).collect();
    assert_eq!(wrong, [&folder.uri("one/user.nomi")]);
    let found = session.last(wrong[0].clone().as_str());
    assert!(
        matches!(&found[..], [(3, x)] if x.contains("triple")),
        "{found:?}"
    );
}
