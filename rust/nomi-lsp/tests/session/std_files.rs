//! Files of std: which one a name leads to, and what an open one does.

use super::*;

const USER: &str =
    "import std::regex.Regex\n\nfn main()\n    _ = Some(1)\n    _ = Regex.compile(\"a\")\nend\n";
const SOME: (u32, u32) = (3, 8);
const REGEX: (u32, u32) = (0, 18);

/// A server whose std's source tree is `tree/std`, and whose copies are below
/// `cache`.
fn start(folder: &Folder) -> Session {
    let (tree, cache) = (folder.0.join("tree/std"), folder.0.join("cache"));
    let set = [
        ("NOMI_STD_PATH", tree.as_os_str()),
        ("NOMI_STD_CACHE_ROOT", cache.as_os_str()),
    ];
    Session::started(set, None).of(&folder.0.join("app"))
}

/// The file that the name at `place` of the user's file leads to, which has
/// `name` at the place it leads to.
fn leads(session: &mut Session, uri: &str, place: (u32, u32), name: &str) -> PathBuf {
    let found = session.ask_at("textDocument/definition", uri, place, json!({}));
    let found = found.unwrap();
    let found = found.get(0).unwrap_or(&found);
    let path = uri::path(found["uri"].as_str().unwrap()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let start = &found["range"]["start"];
    let line = text.lines().nth(start["line"].as_u64().unwrap() as usize);
    let there = &line.unwrap()[start["character"].as_u64().unwrap() as usize..];
    assert!(there.starts_with(name), "{name} is {there:?} of {path:?}");
    path
}

/// A name of std leads to the source tree's file while that is what the server
/// was built from, and else to a copy of what it was built from.
#[test]
fn a_source_tree_that_changes() {
    let std = LIBRARY.clone();
    let option = std.text("option").unwrap();
    let folder = Folder::new(
        "tree",
        &[
            ("app/main.nomi", USER),
            ("tree/std/option.nomi", option),
            ("tree/std/regex.nomi", std.text("regex").unwrap()),
        ],
    );
    let uri = folder.uri("app/main.nomi");
    let real = folder.0.canonicalize().unwrap();
    let (tree, cache) = (real.join("tree/std"), real.join("cache"));
    let mut session = start(&folder);
    session.open(&uri, USER);
    let mut is_in = |place, name, dir: &Path, file: &str| {
        let path = leads(&mut session, &uri, place, name)
            .canonicalize()
            .unwrap();
        assert!(
            path.starts_with(dir) && path.ends_with(file),
            "{name}: {path:?}"
        );
    };
    is_in(SOME, "Some", &tree, "option.nomi");
    is_in(REGEX, "Regex", &tree, "regex.nomi");
    folder.write(
        "tree/std/option.nomi",
        &format!("// a later one\n\n{option}"),
    );
    is_in(SOME, "Some", &cache, "option.nomi");
    is_in(REGEX, "Regex", &tree, "regex.nomi");
    folder.write("tree/std/option.nomi", option);
    is_in(SOME, "Some", &tree, "option.nomi");
    // As long as the server's, with another character.
    folder.write("tree/std/option.nomi", &option.replacen('o', "0", 1));
    is_in(SOME, "Some", &cache, "option.nomi");
}

/// An open file of std with another text than the server's has one note of
/// that, and the user's files are checked with the server's std.
#[test]
fn an_open_file_of_std() {
    let std = LIBRARY.clone();
    let regex = std.text("regex").unwrap();
    let folder = Folder::new(
        "std",
        &[("app/main.nomi", USER), ("tree/std/regex.nomi", regex)],
    );
    let uri = folder.uri("app/main.nomi");
    let mut session = start(&folder);
    session.open(&uri, USER);
    assert_eq!(session.published(&uri), []);
    // One is the source tree's, and the other a copy.
    let in_tree = leads(&mut session, &uri, REGEX, "Regex");
    let option = leads(&mut session, &uri, SOME, "Some");
    for (path, text) in [(in_tree, regex), (option, std.text("option").unwrap())] {
        let at_std = uri::of(&path);
        session.open(&at_std, text);
        assert_eq!(session.published(&at_std), [], "{path:?}");
        let other = text.replace("fn compile(", "fn compile_pattern(");
        session.edit(&at_std, &format!("// a later one\n{other}"));
        let found = session.published(&at_std);
        let differs = "differs from the std this language server runs";
        assert!(
            matches!(&found[..], [(_, x)] if x.contains(differs)),
            "{found:?}"
        );
        // What is wrong in the user's file is what was before.
        session.edit(&uri, &USER.replace("compile(\"a\")", "compile(1)"));
        let found = session.published(&uri);
        assert!(
            matches!(&found[..], [(4, x)] if x.contains("String")),
            "{found:?}"
        );
        session.edit(&uri, USER);
        session.settles(&uri, &[]);
        session.edit(&at_std, text);
        session.settles(&at_std, &[]);
    }
}
