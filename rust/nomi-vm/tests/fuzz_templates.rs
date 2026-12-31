//! A value in the slot of an `Html` literal changes no markup. For each
//! template that the checker takes, a page is made with a value of one letter in
//! every slot, and one with the input's:
//!
//! * nothing panics;
//! * the two have the same tags, with the same attributes, in the same order;
//! * no link leads to a script that the template does not name.
//!
//! An input is a template, with an `@` for each slot, and the value. The program
//! that is run has the template as a literal, so what is held is the reader of
//! templates, the function that it chooses for each slot, and what that writes.
//!
//! ```text
//! NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-vm --test fuzz_templates -- --nocapture
//! ```

use std::path::Path;
use std::sync::Arc;

use nomi_compile::command::program::{checked, read, For};
use nomi_vm::{run_on, Clock, Host, Outcome, Program};

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::projects::place;
use fuzz::random::Random;
use fuzz::{generate, numbered, replay, Held, Input, Saved, Value};

const TARGET: &str = "FuzzTemplateEscaping";

/// What a run may take. A page takes a few thousand.
const STEPS: u64 = 2_000_000;

/// What is written between the two pages.
const BETWEEN: &str = "\n=== the other page ===\n";

/// The value that no slot has to write otherwise.
const HARMLESS: &str = "x";

/// `Raw` is a text that every slot takes.
const HEAD: &str = r#"import
    std::html.{Css, CssValue, Html, OptionalAttribute, UrlValue}
    std::io
    std::url.Url
end

type Raw String end

impl Display for Raw
    fn to_string(Raw(text)) -> String
        text
    end
end

impl UrlValue for Raw
    fn to_url(Raw(text)) -> String
        Url.parse(text) |> Result.to_option() |> UrlValue.to_url()
    end
end

impl CssValue for Raw
    fn to_css(Raw(text)) -> String
        CssValue.to_css(Css(text))
    end
end

impl OptionalAttribute for Raw
    fn attribute(Raw(text)) -> Option<String>
        Some(text)
    end
end
"#;

struct Filled {
    template: String,
    value: String,
}

impl Saved for Filled {
    fn of(values: Vec<Value>) -> Option<Filled> {
        match <[Value; 2]>::try_from(values) {
            Ok([Value::Text(template), Value::Text(value)]) => Some(Filled {
                template: String::from_utf8(template).ok()?,
                value: String::from_utf8(value).ok()?,
            }),
            _ => None,
        }
    }

    fn values(&self) -> Vec<Value> {
        let text = |x: &str| Value::Text(x.as_bytes().to_vec());
        vec![text(&self.template), text(&self.value)]
    }

    fn shown(&self) -> String {
        format!("{}with {:?}", numbered(&self.template), self.value)
    }
}

/// `text` as it is between the quotes of a literal.
fn literal(text: &str) -> String {
    let one = |c: char| match c {
        '"' | '\\' | '{' => format!("\\u{{{:x}}}", u32::from(c)),
        ' '..='~' => c.to_string(),
        _ => format!("\\u{{{:x}}}", u32::from(c)),
    };
    text.chars().map(one).collect()
}

fn program(of: &Filled) -> String {
    let parts: Vec<String> = of.template.split('@').map(literal).collect();
    let page = parts.join("${v}");
    let pages = [HARMLESS, &of.value].map(|x| {
        let value = literal(x);
        format!("    io.write(Html.to_string(page(Raw(\"{value}\"))))\n")
    });
    let between = literal(BETWEEN);
    format!(
        "{HEAD}\nfn page(v: Raw) -> Html\n    _ = v\n    Html\"{page}\"\nend\n\n\
         fn main()\n{}    io.write(\"{between}\")\n{}end\n",
        pages[0], pages[1]
    )
}

/// A tag of a page, or a comment or a doctype, which has no attribute.
#[derive(Debug, PartialEq)]
struct Tag {
    name: String,
    /// Each with its value.
    attributes: Vec<(String, String)>,
}

/// The tags of `page` as a browser finds them, where a quote and a `<` have
/// their meaning by what comes before them.
fn tags(page: &str) -> Vec<Tag> {
    let mut out: Vec<Tag> = Vec::new();
    let mut rest = page;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let none = |name: &str| Tag {
            name: name.to_string(),
            attributes: Vec::new(),
        };
        if let Some(comment) = rest.strip_prefix("!--") {
            out.push(none("!--"));
            rest = comment.split_once("-->").map_or("", |x| x.1);
            continue;
        }
        let is_tag = |x: &str| x.starts_with(|c: char| c.is_ascii_alphabetic());
        if !is_tag(rest.trim_start_matches(['/', '!'])) {
            continue;
        }
        let ends = |c: char| c.is_ascii_whitespace() || c == '>';
        let end = rest[1..].find(|c| ends(c) || c == '/');
        let (name, of_it) = rest.split_at(end.map_or(rest.len(), |x| x + 1));
        let mut tag = none(&name.to_ascii_lowercase());
        rest = of_it;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
            if let Some(after) = rest.strip_prefix('>') {
                rest = after;
                break;
            }
            if rest.is_empty() {
                break;
            }
            let end = rest[1..].find(|c| ends(c) || c == '/' || c == '=');
            let (name, after) = rest.split_at(end.map_or(rest.len(), |x| x + 1));
            rest = after;
            let mut value = "";
            if let Some(after) = rest.trim_start().strip_prefix('=') {
                let after = after.trim_start();
                (value, rest) = match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => {
                        after[1..].split_once(quote).unwrap_or((&after[1..], ""))
                    }
                    _ => after.split_at(after.find(ends).unwrap_or(after.len())),
                };
            }
            tag.attributes
                .push((name.to_ascii_lowercase(), value.to_string()));
        }
        // Their text has no tag but their own end.
        let end = match &*tag.name {
            "title" => "</title",
            "textarea" => "</textarea",
            _ => "",
        };
        let text = rest.to_ascii_lowercase();
        rest = &rest[text.find(end).unwrap_or(rest.len())..];
        out.push(tag);
    }
    out
}

/// The attributes that lead to another page.
const LINKS: &[&str] = &["action", "formaction", "href", "src"];

fn is_script(url: &str) -> bool {
    let mut url = url.trim_start().chars();
    let mut script = "javascript:".chars();
    script.all(|x| url.next().is_some_and(|y| y.eq_ignore_ascii_case(&x)))
}

/// How `page` is not the one that has the tags `want`.
fn differs(want: &[Tag], page: &[Tag]) -> Option<String> {
    let names = |x: &Tag| {
        let names = x.attributes.iter().map(|x| x.0.clone());
        (x.name.clone(), names.collect::<Vec<_>>())
    };
    for i in 0..want.len().max(page.len()) {
        let (one, other) = (want.get(i), page.get(i));
        if one.map(names) != other.map(names) {
            return Some(format!(
                "tag {i} is {one:?} with one letter and then {other:?}"
            ));
        }
        let (Some(one), Some(other)) = (one, other) else {
            continue;
        };
        for (one, other) in one.attributes.iter().zip(&other.attributes) {
            if LINKS.contains(&&*other.0) && is_script(&other.1) && !is_script(&one.1) {
                return Some(format!("tag {i} leads to a script: {other:?}"));
            }
        }
    }
    None
}

fn rule(dir: &Path, of: &Filled) -> Held {
    if [&of.template, &of.value]
        .iter()
        .any(|x| x.contains(BETWEEN))
    {
        return Ok("no input");
    }
    std::fs::create_dir_all(dir).expect("a directory for the program");
    let entry = dir.join("main.nomi");
    std::fs::write(&entry, program(of)).expect("a program is written");
    let Ok(checked) = read(&entry).and_then(checked) else {
        return Ok("refused");
    };
    let name = |path: &Path| path.display().to_string();
    let Ok((made, missing)) = checked.image(&name, For::Run) else {
        return Err("the checker takes it, and it is not lowered".into());
    };
    if !missing.is_empty() {
        return Err("the checker takes it, and it is not lowered whole".into());
    }
    let program = Program::of(made.image.clone(), &made.region()?);
    let program = program.map_err(|why| format!("the image does not link: {why:?}"))?;
    let ran = run_on(&Arc::new(program), STEPS, Clock::Virtual, Host::default());
    let pages = String::from_utf8_lossy(&ran.output.stdout);
    let Some((want, page)) = pages.split_once(BETWEEN) else {
        return Err(format!("no pages: {:?}", ran.outcome));
    };
    if ran.outcome != Outcome::Exited(0) {
        return Err(format!("the engine stops it: {:?}", ran.outcome));
    }
    match differs(&tags(want), &tags(page)) {
        Some(why) => Err(format!("{why}\nin {page}")),
        None if of.template.contains('@') => Ok("same markup"),
        None => Ok("no slot"),
    }
}

const TEXTS: &[&str] = &[
    "@",
    "Hello, @!",
    "a &amp; b",
    "1 < 2",
    "@@",
    " ",
    "<!-- c -->",
    "<br>",
    "é @",
];

const ATTRIBUTES: &[&str] = &[
    "href='@'",
    "href=\"@\"",
    "href='/p/@'",
    "href='/s?q=@&r=@#@'",
    "href=\"https://a.b/@\"",
    "src='@'",
    "action=\"@\"",
    "class=\"a @ b\"",
    "class='@'",
    "title=@",
    "checked=@",
    "disabled",
    "value=\"@\"",
    "style='width: @%'",
    "style=\"color: @; top: @\"",
    "data-n='@'",
    "id=main",
    "alt=''",
];

const VOID: &[&str] = &["br", "hr", "img", "input"];

const ELEMENTS: &[&str] = &[
    "a", "b", "div", "form", "li", "my-tag", "p", "section", "svg", "table", "textarea", "title",
    "ul",
];

/// What a value is made of.
const VALUES: &[&str] = &[
    "\"",
    "'",
    "<",
    ">",
    "&",
    "`",
    "=",
    " ",
    "\n",
    "/",
    "/>",
    "\"><b>",
    "'><b>",
    "</title>",
    "</textarea>",
    "</p>",
    "<script>",
    "<!--",
    "-->",
    "javascript:",
    "JaVaScRiPt:alert(1)",
    "&lt;",
    "&#60;",
    "\0",
    "x",
    "é",
    "\u{2028}",
    "onclick=x",
    "%22",
    "\\",
    "{",
    "${v}",
    "@",
    ":",
    "//a.b",
    "?",
    "#",
    ";",
    "url(",
    ")",
];

fn element(random: &mut Random, depth: usize, out: &mut String) {
    let is_void = random.chance(0.2);
    let name = *random.pick(if is_void { VOID } else { ELEMENTS });
    out.push('<');
    out.push_str(name);
    for _ in 0..random.below(3) {
        out.push(' ');
        out.push_str(random.pick::<&str>(ATTRIBUTES));
    }
    out.push('>');
    if !is_void {
        content(random, depth, out);
        out.push_str(&format!("</{name}>"));
    }
}

fn content(random: &mut Random, depth: usize, out: &mut String) {
    for _ in 0..1 + random.below(2) {
        match depth > 0 && random.chance(0.6) {
            true => element(random, depth - 1, out),
            false => out.push_str(random.pick::<&str>(TEXTS)),
        }
    }
}

/// A page and a value, and one time in five a stretch is cut out of the page.
fn filled(n: u64) -> Input<Filled> {
    let mut random = Random::new(n);
    let mut template = String::new();
    content(&mut random, 3, &mut template);
    if random.chance(0.2) {
        let (one, other) = (place(&template, &mut random), place(&template, &mut random));
        template.replace_range(one.min(other)..one.max(other), "");
    }
    let count = 1 + random.below(5);
    let value = (0..count).map(|_| *random.pick(VALUES)).collect();
    Input {
        name: format!("page {n}"),
        text: Filled { template, value },
    }
}

#[test]
fn the_saved_pages_keep_their_markup() {
    let tally = replay(TARGET, rule);
    assert!(tally.contains_key("same markup"), "no input is a page");
}

#[test]
fn new_pages_keep_their_markup() {
    generate(TARGET, filled, rule);
}

/// What the reader of tags tells apart, so that a target whose pages all look
/// the same to it does not pass.
#[test]
fn another_markup_is_seen() {
    let differs = |one: &str, other: &str| differs(&tags(one), &tags(other));
    assert_eq!(
        differs("<p a='x'>x</p>", "<p a='&#39;&lt;'>&lt;b></p>"),
        None
    );
    for (one, other) in [
        ("<p>x</p>", "<p><b></p>"),
        ("<p a=\"x\">", "<p a=\"\" b=\"\">"),
        ("<p a='x'>", "<p a=''><b '>"),
        ("<p a=x>", "<p a=x b>"),
        ("<title>x</title>", "<title></title></title>"),
        ("<!-- x --><p>", "<!-- --><b> --><p>"),
        ("<a href='x'>", "<a href='JavaScript:x'>"),
    ] {
        assert!(differs(one, other).is_some(), "{one} and {other}");
    }
}
