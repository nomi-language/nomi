//! What a help tells someone to write is what the checker accepts.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use nomi_check::diagnostic::Problem;

use crate::errors::{checked, helped_beside};

/// Adds the text of each file under `dir` that is a source of messages.
fn add_texts(dir: &Path, out: &mut String) {
    for entry in fs::read_dir(dir).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            add_texts(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs" || x == "txt") {
            out.push_str(&fs::read_to_string(&path).expect("a text"));
        }
    }
}

/// Each `Type.function` that `text` names. A path before the type is Rust's.
fn named(text: &str) -> BTreeSet<(&str, &str)> {
    let word = |c: char| !(c.is_alphanumeric() || c == '_' || c == '?');
    let mut found = BTreeSet::new();
    for (at, _) in text.match_indices('.') {
        let before = text[..at].rsplit_once(word);
        let (path, owner) = before.unwrap_or(("", &text[..at]));
        let name = text[at + 1..].split(word).next().unwrap_or_default();
        let starts = |x: &str, is: fn(&char) -> bool| x.chars().next().as_ref().is_some_and(is);
        let is_rust = text[path.len()..].starts_with(':');
        if !is_rust
            && starts(owner, char::is_ascii_uppercase)
            && starts(name, char::is_ascii_lowercase)
        {
            found.insert((owner, name));
        }
    }
    found
}

/// A message names a function of a type of the prelude only when the type has
/// one. The messages are the checker's, the parser's and `nomi mcp`'s, where
/// `Type.function` stands for any.
#[test]
fn a_function_that_a_message_names_exists() {
    let mut text = String::new();
    for dir in ["src", "../nomi-syntax/src", "../nomi-mcp/src"] {
        add_texts(&Path::new(env!("CARGO_MANIFEST_DIR")).join(dir), &mut text);
    }
    let named = named(&text);
    assert!(named.contains(&("Iter", "get")), "{named:?}");
    let reads = named
        .iter()
        .filter(|x| x.0 != "Type")
        .map(|(x, y)| format!("    _ = {x}.{y}\n"));
    let program = checked(
        &[],
        &format!("fn main()\n{}end\n", reads.collect::<String>()),
    );
    let missing = program.diagnostics.iter().map(|x| &x.problem);
    let missing = missing.filter(|x| matches!(x, Problem::NoTypeMember { .. }));
    let missing: Vec<String> = missing.map(|x| x.message(&program)).collect();
    assert_eq!(missing, Vec::<String>::new());
}

/// A subtype has no impls of its own, and no impl is written of `Distinct` or
/// `Struct`, so the help of a type that lacks one never says to write it.
#[test]
fn a_help_asks_for_an_impl_that_may_be_written() {
    let text = "interface Tagged
    fn tag(t: self) -> String
end

type Name String end

subtype Port Int
    when fn p -> p >= 1
end

fn wraps<T>(_x: T) where T: Distinct<Int> end

fn fields<T>(_x: T) where T: Struct end

fn tagged<T>(_x: T) where T: Tagged end

fn held(_x: Tagged) end

fn named(n: Name, p: Port)
    wraps(n)
    wraps((1, 2))
    fields(n)
    tagged(p)
    held(p)
end
";
    let wraps = "each type over Int, such as `type Name Int end`, is a Distinct<Int>, and \
                 no impl makes another type one";
    let tagged = "`Port` has the impls of Int, and none of its own: write an `impl Tagged \
                  for Int` block with `fn tag(t: Int) -> String`";
    let want = [
        format!(
            "20:5 Name does not implement Distinct<Int> (required by `where T: Distinct<Int>`); \
             {wraps}"
        ),
        format!(
            "21:5 (Int, Int) does not implement Distinct<Int> (required by `where T: \
             Distinct<Int>`); {wraps}"
        ),
        "22:5 Name does not implement Struct (required by `where T: Struct`); each struct, \
         named or anonymous, is a Struct, and no impl makes another type one"
            .into(),
        format!("23:5 Port does not implement Tagged (required by `where T: Tagged`); {tagged}"),
        format!("24:10 argument 1: expected Tagged, got Port; {tagged}"),
    ];
    assert_eq!(helped_beside(&[], text), want);
}

/// An impl for a subtype says where the subtype's own functions go, and the
/// type it offers instead is one the checker takes.
#[test]
fn an_impl_for_a_subtype_says_what_to_write() {
    let port = "subtype Port Int\n    when fn p -> p >= 1\nend\n\n";
    let display =
        "impl Display for Port\n    fn to_string(_p: Port) -> String\n        \"x\"\n    \
                   end\nend\n";
    let want =
        "5:1 a subtype implements no interface of its own: `Port` is an Int at run time and \
                has Int's impls; to give `Port` behavior of its own, write functions in the body \
                of its declaration; for a type with its own `Display`, declare a distinct type, \
                `type Port Int end`, which takes a `when` rule too";
    assert_eq!(helped_beside(&[], &format!("{port}{display}")), [want]);
    let distinct = port.replace("subtype", "type");
    assert_eq!(
        helped_beside(&[], &format!("{distinct}{display}")),
        Vec::<String>::new()
    );
}

/// The help for a name that lacks its `?` is about that name.
#[test]
fn a_predicates_help_has_its_name() {
    let text = "fn full(n: Int) -> Bool\n    n > 9\nend\n";
    let want = "1:4 a function that returns Bool is named with a `?`: `full` is `full?`; the `?` \
                is part of the name, written wherever the function is named: `full?(...)`";
    assert_eq!(helped_beside(&[], text), [want]);
}
