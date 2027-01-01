//! What is written of the language outside the compiler has the words of
//! [`nomi_syntax::keyword`] and the levels of [`nomi_syntax::precedence`]: the
//! specification, the tree-sitter grammar and its highlight query, and the
//! grammars of bat and VS Code. The queries of the other editors are generated
//! from the one that is named here (`crates/nomi-repo`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use nomi_regex::Regex;
use nomi_syntax::keyword::{CONTEXTUAL_WORDS, KEYWORDS};
use nomi_syntax::precedence::{self, operand, Assoc, Side, INFIX_OPERATORS, NOT_OPERAND, PREFIX};
use serde_json::Value;

const SPEC: &str = "docs/spec.md";
const GRAMMAR: &str = "tree-sitter-nomi/grammar.js";

fn read(name: &str) -> String {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(own.join("../..").join(name));
    text.unwrap_or_else(|why| panic!("{name}: {why}"))
}

fn regex(pattern: &str) -> Regex {
    Regex::compile(pattern).unwrap()
}

/// The groups of each match of `pattern` in `text`, "" for one that took no
/// part in it.
fn groups<'t>(pattern: &str, text: &'t str) -> Vec<Vec<&'t str>> {
    let all = regex(pattern).capture_groups_all(text).into_iter();
    let of_match = |x: Vec<Option<&'t str>>| x.into_iter().map(Option::unwrap_or_default);
    all.map(|x| of_match(x).collect()).collect()
}

fn firsts<'t>(pattern: &str, text: &'t str) -> Vec<&'t str> {
    groups(pattern, text).iter().map(|x| x[0]).collect()
}

/// Fails with every one of `problems`.
fn none(problems: &[String]) {
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// A word and why a file treats it in its own way.
type Reasons = &'static [(&'static str, &'static str)];

/// A list of Nomi's words in a file.
struct List {
    file: &'static str,
    /// The words that the text of the file has.
    words: fn(&str) -> Vec<String>,
    is_reserved: bool,
    is_contextual: bool,
    /// Those that it has and the lexer does not.
    extra: Reasons,
    /// Those of the lexer that it does not have. What a reason has in
    /// backticks is what the file has instead.
    lacks: Reasons,
}

const COLORED: Reasons = &[
    ("true", "a literal"),
    ("false", "a literal"),
    (
        "internal",
        "a part of a path that is colored by convention, and no keyword",
    ),
];

const LISTS: [List; 7] = [
    List {
        file: SPEC,
        words: |x| words_after("These words are reserved and cannot name anything:", x),
        is_reserved: true,
        is_contextual: false,
        extra: &[],
        lacks: &[],
    },
    List {
        file: SPEC,
        words: |x| {
            words_after(
                "These words have a meaning only where their construct stands",
                x,
            )
        },
        is_reserved: false,
        is_contextual: true,
        extra: &[],
        lacks: &[],
    },
    // The keywords that a part of an import's path can be: each reserved word.
    List {
        file: GRAMMAR,
        words: path_words,
        is_reserved: true,
        is_contextual: false,
        extra: &[
            (
                "setup",
                "a contextual word that the grammar has as a literal, so the rule of a path has it too",
            ),
            (
                "todo",
                "a contextual word that the grammar has as a literal, so the rule of a path has it too",
            ),
        ],
        lacks: &[],
    },
    // Each word that the grammar has as a literal.
    List {
        file: GRAMMAR,
        words: |x| quoted_words(r"(field\(|name: )?'([a-z]{2,})'", x),
        is_reserved: true,
        is_contextual: true,
        extra: &[("true", "a literal"), ("false", "a literal")],
        lacks: &[
            (
                "host",
                "the scanner's token `$.host_keyword`, a keyword only before `fn` or `type`",
            ),
            (
                "private",
                "the scanner's token `$.private_keyword`, a keyword only before a declaration",
            ),
            ("embed", "a `keyword_declaration:` starts with any name"),
            ("noun", "a `keyword_declaration:` starts with any name"),
            ("phrase", "a `keyword_declaration:` starts with any name"),
            (
                "old",
                "a name that the grammar cannot place; the comment of `struct_update_field`",
            ),
        ],
    },
    // Each word that the query has as a token.
    List {
        file: "tree-sitter-nomi/queries/highlights.scm",
        words: |x| quoted_words(r#"()"([a-z]{2,})""#, x),
        is_reserved: true,
        is_contextual: true,
        extra: COLORED,
        lacks: &[
            ("pub", "colored by `(pub) @keyword`"),
            ("export", "colored by `(export) @keyword`"),
            ("continue", "colored by `(continue_statement) @keyword`"),
            ("self", "colored by `(self_type) @keyword`"),
            ("host", "colored by `(host_keyword) @keyword`"),
            ("private", "colored by `(private_keyword) @keyword`"),
            ("on", "colored by `(on_error) @keyword`"),
            ("error", "colored by `(on_error) @keyword`"),
            (
                "noun",
                "colored by `(keyword_declaration`, whatever word starts it",
            ),
            (
                "phrase",
                "colored by `(keyword_declaration`, whatever word starts it",
            ),
        ],
    },
    List {
        file: "editors/bat/nomi.sublime-syntax",
        words: bat_words,
        is_reserved: true,
        is_contextual: true,
        extra: COLORED,
        lacks: &[],
    },
    List {
        file: "editors/vscode/syntaxes/nomi.tmLanguage.json",
        words: vscode_words,
        is_reserved: true,
        is_contextual: true,
        extra: COLORED,
        lacks: &[],
    },
];

fn owned(words: Vec<&str>) -> Vec<String> {
    words.into_iter().map(str::to_string).collect()
}

/// The words in backticks of the paragraph of the specification that starts
/// with `lead`, or of the one below it when that has none.
fn words_after(lead: &str, text: &str) -> Vec<String> {
    let (_, rest) = text.split_once(lead).unwrap_or_default();
    let paragraphs = rest.split("\n\n").take(2);
    let mut all = paragraphs.map(|x| firsts("`([a-z]+)`", x));
    owned(all.find(|x| !x.is_empty()).unwrap_or_default())
}

/// The alternatives of the pattern of `_import_path_keyword`. `type(alias)?` is
/// two words.
fn path_words(text: &str) -> Vec<String> {
    let rule = r"_import_path_keyword: _ => token\(prec\(-1, /([^/]+)/\)\)";
    let rule = firsts(rule, text);
    let words = rule.iter().flat_map(|x| x.split('|'));
    let each = words.flat_map(|x| match x.trim_end_matches(")?").split_once('(') {
        Some((start, end)) => vec![start.to_string(), format!("{start}{end}")],
        None => vec![x.to_string()],
    });
    each.collect()
}

/// Each word in quotes outside comments. The first group of `pattern` is what
/// makes one something else, as the name of a field, and the second the word.
fn quoted_words(pattern: &str, text: &str) -> Vec<String> {
    let lines = text.lines().filter(|x| {
        let x = x.trim_start();
        !x.starts_with("//") && !x.starts_with(';')
    });
    let words = lines.flat_map(|x| groups(pattern, x));
    let words = words.filter(|x| x[0].is_empty());
    words.map(|x| x[1].to_string()).collect()
}

/// The words of an expression: two lowercase letters or more that are in no
/// escape (`\b`), no range (`A-Za-z`) and no variable (`{{ident}}`).
fn pattern_words(pattern: &str) -> Vec<String> {
    let pattern = regex(r"\\.").replace_in(pattern, " ");
    let words = groups(r"([{A-Z]?)([a-z]+)([A-Z]?)", &pattern).into_iter();
    let words = words.filter(|x| x[0].is_empty() && x[2].is_empty() && x[1].len() > 1);
    words.map(|x| x[1].to_string()).collect()
}

/// The words of the patterns in the context `keywords` of bat's syntax.
fn bat_words(text: &str) -> Vec<String> {
    let (_, rest) = text.split_once("\n  keywords:\n").unwrap_or_default();
    let is_in = |x: &&str| x.trim().is_empty() || x.starts_with("   ");
    let lines = rest.lines().take_while(is_in);
    let patterns = lines.filter_map(|x| x.trim().strip_prefix("- match: "));
    patterns.flat_map(pattern_words).collect()
}

/// The words of the patterns in the entry `keywords` of VS Code's grammar.
fn vscode_words(text: &str) -> Vec<String> {
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(all) => {
                for (key, value) in all {
                    match value {
                        Value::String(x) if key == "match" => out.extend(pattern_words(x)),
                        value => walk(value, out),
                    }
                }
            }
            Value::Array(all) => all.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let grammar: Value = serde_json::from_str(text).unwrap();
    let mut out = Vec::new();
    walk(&grammar["repository"]["keywords"], &mut out);
    out
}

#[test]
fn the_words_of_a_pattern() {
    let pattern = r"\b(if|then)\b(?=[A-Za-z_])x{{ident}} on\s+error";
    assert_eq!(pattern_words(pattern), ["if", "then", "on", "error"]);
}

/// The words of the language are the lexer's in each file that lists them.
#[test]
fn the_lists_of_words_are_the_lexers() {
    let mut problems = Vec::new();
    for list in LISTS {
        let file = list.file;
        let text = read(file);
        let own: BTreeSet<String> = (list.words)(&text).into_iter().collect();
        let mut words = BTreeSet::new();
        if list.is_reserved {
            words.extend(KEYWORDS.iter().map(|x| x.word));
        }
        if list.is_contextual {
            words.extend(CONTEXTUAL_WORDS);
        }
        if own.is_empty() {
            problems.push(format!("{file}: no words are found where they were"));
            continue;
        }
        println!("{file}: {} words", own.len());
        let is_in = |all: Reasons, word: &str| all.iter().any(|x| x.0 == word);
        for word in &words {
            if !own.contains(*word) && !is_in(list.lacks, word) {
                problems.push(format!("{file} lacks {word}, which the lexer has"));
            }
        }
        for word in &own {
            if !words.contains(&word[..]) && !is_in(list.extra, word) {
                problems.push(format!("{file} has {word}, which the lexer does not"));
            }
        }
        let is_stale = |x: &str| own.contains(x) || !words.contains(x);
        let lacks = list.lacks.iter().filter(|x| is_stale(x.0));
        let extra = list.extra.iter().filter(|x| words.contains(x.0));
        for (word, _) in lacks.chain(extra) {
            problems.push(format!("{file}: {word} is an exception and need not be"));
        }
        for (word, reason) in list.lacks {
            for instead in firsts("`([^`]+)`", reason) {
                if !text.contains(instead) {
                    problems.push(format!(
                        "{file} lacks {word} for {instead:?}, which it does not have"
                    ));
                }
            }
        }
    }
    none(&problems);
}

/// The grammar has the numbers of the compiler's levels, and reads each infix
/// operator from the left. It reads a row of `is`, `in` or `as` so too, where
/// the compiler refuses one, which is no difference for a text without errors.
#[test]
fn the_grammar_has_the_levels_of_the_operators() {
    let grammar = read(GRAMMAR);
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    let mut level = |of: &str, op: &str, own: &str| {
        seen.insert(op.to_string());
        let level = precedence::of(op);
        if own != level.to_string() {
            problems.push(format!(
                "{of}: {op} is at level {own}, and the compiler has {level}"
            ));
        }
    };

    let body = grammar.split_once("function binaryExpression(operand) {");
    let body = body.and_then(|x| x.1.split_once("\n}\n")).unwrap().0;
    let left = "prec.left(p, seq(operand, op, operand))";
    assert!(body.contains(left), "binaryExpression has no {left}");
    let pairs = groups(r"\['([^']+)', (\d+)\]", body);
    assert!(!pairs.is_empty(), "binaryExpression has no pairs");
    for pair in pairs {
        level("binaryExpression", pair[0], pair[1]);
    }

    // The rules of one operator or two. A lambda's body has its own of each,
    // but of the pipe.
    let rules: [(&str, &[&str], usize); 4] = [
        ("is_expression", &["is"], 2),
        ("ascription_expression", &["as"], 2),
        ("range_expression", &["..", "..="], 2),
        ("pipe_expression", &["|>"], 1),
    ];
    for (rule, operators, count) in rules {
        let pattern = format!(r"(?m)^    (?:lambda_body_)?{rule}: \$ => prec\.(\w+)\((\d+), ");
        let own = groups(&pattern, &grammar);
        assert_eq!(own.len(), count, "the rules {rule}");
        for of in own {
            assert_eq!(of[0], "left", "{rule}");
            operators.iter().for_each(|x| level(rule, x, of[1]));
        }
    }
    for operator in INFIX_OPERATORS {
        if !seen.contains(operator.text) {
            problems.push(format!("no rule has {}", operator.text));
        }
    }

    // `not` holds all that follows it, down to its operand's level.
    let prefix = r"prec(\.right)?\((\d+), seq\('(-|~~~|not)', \$\._(?:lambda_body_)?expression\)\)";
    let prefix = groups(prefix, &grammar);
    for op in ["-", "~~~", "not"] {
        let own: Vec<_> = prefix.iter().filter(|x| x[2] == op).collect();
        assert_eq!(own.len(), 2, "the rules of the prefix {op}");
        let level = operand(op, Side::Prefix).to_string();
        for of in own {
            if of[1] != level || op == "not" && of[0].is_empty() {
                problems.push(format!(
                    "the prefix {op} is prec{}({}), and the compiler has {level}",
                    of[0], of[1]
                ));
            }
        }
    }
    none(&problems);
}

/// The specification numbers its levels in its own way, with one for `not`. So
/// two operators are held to be on one level, or one above the other, as the
/// compiler has them, and its notes to say which do not chain.
#[test]
fn the_specification_has_the_levels_of_the_operators() {
    let spec = read(SPEC);
    let section = spec.split_once("Precedence, from loosest to tightest:\n");
    let section = section.and_then(|x| x.1.split_once("\nOther operator tokens:"));
    let section = section.expect("the specification has a table of levels").0;
    let quoted = |text: &str| owned(firsts("`([^`]+)`", text));

    // A row is `| level | operators |`, with `\|` for a `|` of an operator's.
    let (mut infix, mut prefix) = (BTreeMap::new(), BTreeMap::new());
    for line in section.lines() {
        let line = line.replace(r"\|", "\0");
        let columns: Vec<&str> = line.split('|').collect();
        let [_, level, operators, _] = columns[..] else {
            continue;
        };
        let Ok(level) = level.trim().parse::<u8>() else {
            continue;
        };
        let operators = operators.replace('\0', "|");
        let kinds = "(prefix |postfix )?((?:`[^`]+`(?: and | )?)+)";
        for of in groups(kinds, &operators) {
            let all = quoted(of[1]).into_iter().map(|x| (x, level));
            match of[0] {
                "" => infix.extend(all),
                "prefix " => prefix.extend(all),
                _ => {}
            }
        }
    }

    let mut problems = Vec::new();
    let known: BTreeSet<&str> = INFIX_OPERATORS.iter().map(|x| x.text).collect();
    let own: BTreeSet<&str> = infix.keys().map(|x| &x[..]).collect();
    assert_eq!(own, known, "the infix operators of the table");
    let mut hold = |is_right: bool, a: &str, b: &str| {
        if !is_right {
            problems.push(format!("the table orders {a} and {b} in another way"));
        }
    };
    for a in INFIX_OPERATORS {
        let level = infix[a.text];
        for b in INFIX_OPERATORS {
            let own = level.cmp(&infix[b.text]);
            hold(own == a.prec.cmp(&b.prec), a.text, b.text);
        }
        for op in ["-", "~~~"] {
            let own = prefix[op].cmp(&level);
            hold(
                own == PREFIX.cmp(&a.prec),
                &format!("the prefix {op}"),
                a.text,
            );
        }
        // `not` has a level of its own, below each operator that its operand
        // holds.
        let own = match a.prec >= NOT_OPERAND {
            true => Ordering::Greater,
            false => Ordering::Less,
        };
        hold(level.cmp(&prefix["not"]) == own, "not", a.text);
    }

    let left = "Binary operators of one level associate to the left.";
    assert!(section.contains(left), "no note says: {left}");
    let mut alone = BTreeSet::new();
    for note in section.split("\n- ") {
        let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
        let is_of_alone = ["do not associate", "does not chain"];
        if is_of_alone.iter().any(|x| note.contains(x)) {
            let start = regex("^(?:`[^`]+`(?: and )?)+");
            alone.extend(quoted(start.find_in(&note).unwrap_or_default()));
        }
    }
    let operators = INFIX_OPERATORS.iter();
    let known = operators.filter(|x| x.assoc == Assoc::None);
    let known: BTreeSet<String> = known.map(|x| x.text.to_string()).collect();
    assert_eq!(
        alone, known,
        "the operators that the notes say do not chain"
    );
    none(&problems);
}
