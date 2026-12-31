//! What is said once a program is lowered, which is after the check of it.

use super::*;

const INVALID: &str = "import std::calendar.Date\n\nfn main()\n    _ = Date\"2026-02-30\"\nend\n";

/// A literal that its type refuses is an error of the literal, and says what
/// the type says.
#[test]
fn a_literal_that_is_invalid() {
    for (name, text, end, why) in [
        (
            "regex",
            "import std::regex.Regex\n\nfn main()\n    _ = Regex\"[\"\nend\n",
            16,
            "typed literal Regex\"[\" is invalid: error parsing regexp: missing closing ]: `[`",
        ),
        (
            "date",
            "import std::calendar.Date\n\nfn main()\n    _ = Date\"2026-13-04\"\nend\n",
            24,
            "typed literal Date\"2026-13-04\" is invalid: invalid value: month out of range: 13",
        ),
    ] {
        let folder = Folder::new(name, &[("main.nomi", text)]);
        let uri = folder.uri("main.nomi");
        let mut session = Session::here(&folder.0, LIMIT);
        session.open(&uri, text);
        session.rest();
        assert_eq!(session.last(&uri), [(3, why.to_string())]);
        let found = &session.last[&uri][0];
        assert_eq!(found["code"], "invalid-literal", "{found}");
        let place = |character: u32| json!({"line": 3, "character": character});
        assert_eq!(
            found["range"],
            json!({"start": place(8), "end": place(end)})
        );
    }
}

/// The last of several fast edits is the one whose lowering is said, with no
/// save, and nothing is said of the others after that.
#[test]
fn an_edit_of_an_invalid_literal() {
    let folder = Folder::new("literal", &[("main.nomi", INVALID)]);
    let uri = folder.uri("main.nomi");
    let valid = INVALID.replace("02-30", "02-28");
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&uri, INVALID);
    session.rest();
    assert_eq!(session.last(&uri).len(), 1);
    for text in [&*valid, INVALID, &*valid] {
        session.edit(&uri, text);
    }
    session.rest();
    assert_eq!(session.last(&uri), []);
    for text in [INVALID, &*valid, INVALID] {
        session.edit(&uri, text);
    }
    session.rest();
    assert_eq!(session.last(&uri).len(), 1);
    // A save says nothing that the edit did not.
    session.tell(
        "textDocument/didSave",
        json!({"textDocument": {"uri": uri}}),
    );
    session.rest();
    assert_eq!(session.last(&uri).len(), 1);
}

/// What the lowering says of an imported file is at the top of the open one
/// that has it, with its place, and in the file itself once that is open. An
/// edit of the file takes it away in both, and a close gives it back until the
/// disk has the edit too.
#[test]
fn a_literal_in_an_imported_file() {
    let main =
        "import\n    std::io\n    days\nend\n\nfn main()\n    io.inspect(days.first())\nend\n";
    let days = "import std::calendar.Date\n\npub fn first() -> Date\n    Date\"2026-02-30\"\nend\n";
    let folder = Folder::new("days", &[("main.nomi", main), ("days.nomi", days)]);
    let (at_main, at_days) = (folder.uri("main.nomi"), folder.uri("days.nomi"));
    let valid = days.replace("02-30", "02-28");
    let mut session = Session::here(&folder.0, LIMIT);
    let is_above = |session: &Session| {
        let found = session.last(&at_main);
        let start = "in days.nomi:4:5: typed literal Date\"2026-02-30\" is invalid";
        matches!(&found[..], [(0, x)] if x.starts_with(start))
    };
    session.open(&at_main, main);
    session.rest();
    assert!(is_above(&session), "{:?}", session.last(&at_main));
    session.open(&at_days, days);
    session.rest();
    let found = session.last(&at_days);
    assert!(
        matches!(&found[..], [(3, x)] if x.contains("is invalid")),
        "{found:?}"
    );
    session.edit(&at_days, &valid);
    session.rest();
    assert_eq!(
        (session.last(&at_days), session.last(&at_main)),
        (vec![], vec![])
    );
    session.close(&at_days);
    session.rest();
    assert!(is_above(&session), "{:?}", session.last(&at_main));
    folder.write("days.nomi", &valid);
    session.on_disk(&[(&at_days, 2)]);
    session.rest();
    assert_eq!(session.last(&at_main), []);
}

/// Programs that lower, so nothing is said of them: one that imports a file at
/// the top of a block, one with a module of std that no other has, and one
/// whose files import one another.
#[test]
fn programs_that_are_lowered() {
    let block =
        "import std::io\n\nfn main()\n    import shapes\n    io.inspect(shapes.area(2))\nend\n";
    let uuid = "import\n    std::io\n    std::uuid.Uuid\nend\n\nfn main()\n    id = Uuid.nil()\n    io.print(\"${id} ${Uuid.version(id)}\")\nend\n";
    let ring = "import\n    std::io\n    ring\nend\n\npub fn base(n: Int) -> Int\n    n + 1\nend\n\nfn main()\n    io.inspect(ring.twice(2))\nend\n";
    let folder = Folder::new(
        "lowers",
        &[
            ("block/main.nomi", block),
            ("block/shapes.nomi", SHAPES),
            ("uuid/main.nomi", uuid),
            ("ring/main.nomi", ring),
            (
                "ring/ring.nomi",
                "import main\n\npub fn twice(n: Int) -> Int\n    main.base(n) * 2\nend\n",
            ),
        ],
    );
    let mut session = Session::here(&folder.0, LIMIT);
    for (path, text) in [("block", block), ("uuid", uuid), ("ring", ring)] {
        session.open(&folder.uri(&format!("{path}/main.nomi")), text);
    }
    session.rest();
    let wrong = session.last.iter().filter(|x| *x.1 != json!([]));
    assert_eq!(wrong.count(), 0, "{:?}", session.last);
}
