//! What a manifest does to the files of its package, and packages that the
//! cache has and has not.

use nomi_project::files::slashed;

use super::*;

fn open_manifest(session: &mut Session, uri: &str, text: &str) {
    let document = json!({"uri": uri, "languageId": "toml", "version": 1, "text": text});
    session.tell("textDocument/didOpen", json!({"textDocument": document}));
}

/// An error of a manifest stops every file of its package. Each open one has
/// that error at its top, with the place, and nothing else. The manifest has it
/// at its line, once, whether it is open or closed.
#[test]
fn a_manifest_that_stops_its_package() {
    let manifest = "[package]\nname = \"app\"\nentry_point = [\"main\"]\n";
    let main =
        "import\n    std::io\n    app::util\nend\n\nfn main()\n    io.print(util.word())\nend\n";
    let util = "pub fn word() -> String\n    undefined_here()\nend\n";
    let files = [
        ("nomi.toml", manifest),
        ("main.nomi", main),
        ("util.nomi", util),
    ];
    let folder = Folder::new("stopped", &files);
    let why = "[package] has no key `entry_point`; did you mean `entry_points`?";
    let mut session = Session::here(&folder.0, LIMIT);
    for (path, text) in &files[1..] {
        session.open(&folder.uri(path), text);
    }
    session.rest();
    let at = format!("{}:3: {why}", slashed(&folder.0.join("nomi.toml")));
    for (path, _) in &files[1..] {
        let found = session.last(&folder.uri(path));
        assert!(
            matches!(&found[..], [(0, x)] if x.starts_with(&at)),
            "{path}: {found:?}"
        );
    }
    let uri = folder.uri("nomi.toml");
    assert_eq!(session.last(&uri), [(2, why.to_string())]);
    open_manifest(&mut session, &uri, manifest);
    session.rest();
    assert_eq!(session.last(&uri), [(2, why.to_string())]);

    // The error of the file itself comes once the manifest is right.
    session.edit(&uri, &manifest.replace("entry_point", "entry_points"));
    session.rest();
    assert_eq!(session.last(&uri), []);
    let found = session.last(&folder.uri("util.nomi"));
    assert!(
        matches!(&found[..], [(1, x)] if x.contains("undefined_here")),
        "{found:?}"
    );
}

const LISTED: &str = "members = [\"app\", \"libs/*\"]\n";
const MEMBER: &str =
    "import\n    std::io\n    a::text\nend\n\nfn main()\n    io.print(text.word())\nend\n";

fn workspace(name: &str, text: &str) -> Folder {
    Folder::new(
        name,
        &[
            ("nomi-workspace.toml", text),
            ("app/nomi.toml", "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\na = { dir = \"../libs/a\" }\n"),
            ("app/main.nomi", MEMBER),
            ("libs/a/nomi.toml", "[package]\nname = \"a\"\n"),
            ("libs/a/text.nomi", "pub fn word() -> String\n    \"a\"\nend\n"),
            ("libs/b/nomi.toml", "[package]\nname = \"b\"\n"),
            ("vendor/v/nomi.toml", "[package]\nname = \"v\"\n"),
        ],
    )
}

/// An error of a workspace stops its members, and is at its line, or at the
/// start when no line has it.
#[test]
fn a_workspace_that_stops_its_members() {
    for (name, text, line, why) in [
        (
            "unknown",
            "members = [\"app\", \"libs/*\"]\nbogus = 1\n",
            1,
            "nomi-workspace.toml has no key `bogus`; its keys are `members`, `exclude`",
        ),
        (
            "no-members",
            "exclude = [\"vendor\"]\n",
            0,
            "a workspace needs members, the directories of its packages from here, such as members = [\"billing\", \"lib/*\"]",
        ),
    ] {
        let folder = workspace(name, text);
        let (uri, at_main) = (folder.uri("nomi-workspace.toml"), folder.uri("app/main.nomi"));
        let mut session = Session::here(&folder.0, LIMIT);
        session.open(&at_main, MEMBER);
        open_manifest(&mut session, &uri, text);
        session.rest();
        let path = folder.0.join("nomi-workspace.toml");
        let at = match line {
            0 => format!("{}: {why}", slashed(&path)),
            _ => format!("{}:{}: {why}", slashed(&path), line + 1),
        };
        let found = session.last(&at_main);
        assert!(matches!(&found[..], [(0, x)] if x.starts_with(&at)), "{found:?}");
        assert_eq!(session.last(&uri), [(line, why.to_string())]);
    }
}

/// `text` with the one edit of `edits`, which is of whole lines, made.
fn applied(text: &str, edits: &serde_json::Value) -> String {
    let [edit] = &edits.as_array().unwrap()[..] else {
        panic!("{edits}");
    };
    let (start, end) = (&edit["range"]["start"], &edit["range"]["end"]);
    assert_eq!([&start["character"], &end["character"]], [0, 0], "{edit}");
    let line = |x: &serde_json::Value| x["line"].as_u64().unwrap() as usize;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let with = edit["newText"].as_str().unwrap();
    [
        &lines[..line(start)].concat(),
        with,
        &lines[line(end)..].concat(),
    ]
    .concat()
}

/// A workspace that is written on the disk is read again. A package that it does
/// not list then has an error, in its manifest and in its open files, until it
/// is listed again.
#[test]
fn a_workspace_that_loses_a_member() {
    let folder = workspace("unlisted", LISTED);
    let (uri, at_main) = (
        folder.uri("nomi-workspace.toml"),
        folder.uri("app/main.nomi"),
    );
    let at_manifest = folder.uri("app/nomi.toml");
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&at_main, MEMBER);
    session.rest();
    assert_eq!(session.last(&at_main), []);

    folder.write("nomi-workspace.toml", "members = [\"libs/*\"]\n");
    session.on_disk(&[(&uri, 2)]);
    session.rest();
    let path = folder.0.join("app/nomi.toml");
    let at = format!("{}:1: this package is under the workspace", slashed(&path));
    let found = session.last(&at_main);
    assert!(
        matches!(&found[..], [(0, x)] if x.starts_with(&at)),
        "{found:?}"
    );
    let in_manifest = session.last(&at_manifest);
    assert!(
        matches!(&in_manifest[..], [(0, x)] if x.starts_with("this package is under the workspace")),
        "{in_manifest:?}"
    );
    // Each offers the edit of the workspace that lists the package.
    let read = |x: &str| std::fs::read_to_string(folder.0.join(x)).unwrap();
    session.shown = session.last[&at_main].clone();
    let of_main = fixes(&mut session, &at_main, 0);
    session.shown = session.last[&at_manifest].clone();
    open_manifest(&mut session, &at_manifest, &read("app/nomi.toml"));
    let of_manifest = fixes(&mut session, &at_manifest, 0);
    let mut listed = String::new();
    for found in [of_main, of_manifest] {
        let [one] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(one["title"], "Add \"app\" to the workspace's members");
        listed = applied(&read("nomi-workspace.toml"), &one["edit"]["changes"][&uri]);
        assert_eq!(listed, "members = [\"libs/*\", \"app\"]\n");
    }
    folder.write("nomi-workspace.toml", &listed);
    session.on_disk(&[(&uri, 2)]);
    session.rest();
    assert_eq!(session.last(&at_main), []);
    assert_eq!(session.last(&at_manifest), []);
}

/// Whether nothing has an effect that a package lists is not known while one of
/// its programs has an error, so it is not said then.
#[test]
fn a_program_that_does_not_check_has_no_unused_name() {
    let manifest = "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[effects.self]\neffects = [\"std::io\", \"std::net\"]\n";
    let main = "import std::io\n\nfn main()\n    io.print(\"a\")\nend\n";
    let wrong = main.replace("\"a\"", "1 + \"a\"");
    let folder = Folder::new("names", &[("nomi.toml", manifest), ("main.nomi", &wrong)]);
    let (uri, at_main) = (folder.uri("nomi.toml"), folder.uri("main.nomi"));
    let mut session = Session::here(&folder.0, LIMIT);
    open_manifest(&mut session, &uri, manifest);
    session.rest();
    assert_eq!(session.last(&uri), []);
    folder.write("main.nomi", main);
    session.on_disk(&[(&at_main, 2)]);
    session.rest();
    let why = "nothing in this package's own code has the effect std::net";
    assert_eq!(session.last(&uri), [(5, why.to_string())]);
}

/// A TOML file that is no manifest and no catalog is nothing to the server, and
/// what is typed in one changes nothing else.
#[test]
fn a_toml_file_that_is_no_input() {
    let folder = Folder::new("other-toml", &[("main.nomi", "fn main() end\n")]);
    let uri = folder.uri("rustfmt.toml");
    let mut session = Session::here(&folder.0, LIMIT);
    open_manifest(&mut session, &uri, "[package\n");
    session.edit(&uri, "= =\n");
    session.rest();
    assert_eq!(session.last(&uri), []);
    for method in protocol::REQUESTS {
        // A rename of nothing is an error that says so.
        if let Err(why) = session.ask(method, protocol::params(&uri, (0, 0))) {
            assert_ne!(why["code"], -32603, "{method}: {why}");
        }
    }
    session.close(&uri);
    session.rest();
    assert_eq!(session.last(&folder.uri("main.nomi")), []);
}

/// A package that the cache lacks is an error of the import, and says how to
/// get it. The server gets none itself, and makes no cache. Once the cache has
/// the package, the import leads to its file.
#[test]
fn a_package_that_is_not_in_the_cache() {
    let manifest = "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\ngreet = { repo = \"example.com/greet\", version = \"v0.1.0\" }\n";
    let main = "import\n    greet\n    std::io\nend\n\nfn main()\n    io.print(greet.hello(\"you\"))\nend\n";
    let files = [("app/nomi.toml", manifest), ("app/main.nomi", main)];
    let folder = Folder::new("packages", &files);
    let (uri, cache) = (folder.uri("app/main.nomi"), folder.0.join("cache"));
    // An address that nothing listens on, so a download would be an error too.
    let hosts = "example.com=http://127.0.0.1:9";
    let start = || {
        let set = [
            ("NOMI_PACKAGE_CACHE", cache.as_os_str()),
            ("NOMI_TEST_PACKAGE_HOSTS", OsStr::new(hosts)),
        ];
        Session::started(set, None).of(&folder.0.join("app"))
    };
    let mut session = start();
    session.open(&uri, main);
    let found = session.published(&uri);
    let is_it = |x: &(u64, String)| {
        x.0 == 1
            && x.1.contains("no module `greet`")
            && x.1.contains(
                "example.com/greet v0.1.0, which is not in the package cache; run `nomi fetch`",
            )
    };
    assert!(found.iter().any(is_it), "{found:?}");
    session.settle();
    assert!(!cache.exists());

    let tree = "cache/example.com/greet@v0.1.0";
    let package = [
        (
            "greet.nomi",
            "pub fn hello(name: String) -> String\n    \"hello, ${name}\"\nend\n",
        ),
        ("nomi.toml", "[package]\nname = \"greet\"\n"),
    ];
    let mut list = format!("commit {}\n", "0".repeat(40));
    for (path, text) in package {
        folder.write(&format!("{tree}/{path}"), text);
        let sum = nomi_crypto::sha256(text.as_bytes());
        let sum: String = sum.iter().map(|x| format!("{x:02x}")).collect();
        list.push_str(&format!("{sum}  {path}\n"));
    }
    folder.write(&format!("{tree}+files"), &list);
    let mut session = start();
    session.open(&uri, main);
    assert_eq!(session.published(&uri), []);
    let found = session.ask_at("textDocument/definition", &uri, (1, 6), json!({}));
    let found = found.unwrap();
    let found = found.get(0).unwrap_or(&found);
    assert_eq!(found["uri"], folder.uri(&format!("{tree}/greet.nomi")));
}
