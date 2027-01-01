//! The blocks of the specification parse. Many are no programs but parts of
//! one. In a block, `...` is what it leaves out, which Nomi does not have, so
//! each is read with a name in its place. A block can be the variants of an enum
//! alone.
//!
//! The blocks that are whole programs run in `crates/nomi-cli/tests/expect`.

use nomi_docgen::markdown::fences;
use nomi_syntax::ast::{Node, NodeKind};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::token::Pos;

use crate::files::{none, read};

fn parse(code: &str) -> Result<Vec<Node>, String> {
    let code = code.replace("...", "elided");
    let file = parse_file(&lex(code.as_bytes()));
    let file = file.or_else(|why| {
        let variants = format!("enum _E\n{code}\nend");
        parse_file(&lex(variants.as_bytes())).map_err(|_| why)
    });
    let file = file.map_err(|x| x.at(Pos::default()).to_string());
    file.map(|x| x.nodes)
}

/// Whether a statement at the top of a file is a literal that has no type, or
/// an empty block, which a literal without its fields is.
fn is_literal_alone(node: &Node) -> bool {
    let NodeKind::ExprStmt(of) = &node.kind else {
        return false;
    };
    match &of.expr.kind {
        NodeKind::StructLit(x) => x.type_name.is_none(),
        NodeKind::Block(_) => true,
        _ => false,
    }
}

#[test]
fn a_literal_alone_is_found() {
    let count = |code: &str| {
        let nodes = parse(code).unwrap();
        nodes.iter().filter(|x| is_literal_alone(x)).count()
    };
    assert_eq!(count("user = users.User\n\n{name: \"Alice\", age: 30}"), 1);
    assert_eq!(count("User{name: \"Alice\"}\nuser = User{name: ...}"), 0);
    assert!(parse("fn fn").is_err());
    assert_eq!(count("Red\nBlue Int // a variant"), 0);
}

/// `user = users.User` and, a line below, `{name: "Alice"}` parse as two
/// statements, of which the second makes a value and drops it. That is a
/// literal that lost the name of its type.
#[test]
fn each_block_of_the_specification_parses() {
    let spec = read("docs/spec.md");
    let mut problems = Vec::new();
    let mut count = 0;
    for block in fences(&spec) {
        if block.language() != "nomi" {
            continue;
        }
        count += 1;
        let line = block.line;
        let nodes = parse(&block.text).unwrap_or_else(|why| {
            let text = &block.text;
            problems.push(format!(
                "docs/spec.md:{line}: does not parse: {why}\n{text}\n"
            ));
            Vec::new()
        });
        for node in nodes.iter().filter(|x| is_literal_alone(x)) {
            // The first line of the block is the one below its fence.
            let line = line + node.pos().line as usize;
            problems.push(format!("docs/spec.md:{line}: a literal without its type"));
        }
    }
    println!("{count} blocks");
    assert!(count > 100, "the specification has {count} blocks");
    none(&problems);
}
