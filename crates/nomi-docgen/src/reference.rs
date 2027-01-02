//! The reference of std: a page for each module, from its doc comments.

use std::collections::{BTreeSet, HashMap, HashSet};

use nomi_check::program::DeclKind;
use nomi_compile::Refused;
use nomi_format::render_attached;
use nomi_host::Asked;
use nomi_hover::{attached, in_reference};
use nomi_syntax::ast::EnumDef;
use nomi_syntax::shape::cast;

use crate::effects::{names, Lowered};
use crate::entries::{entries, groups, shared_labels, Entry, Group, Module, Std};
use crate::markdown::{escaped, lines};
use crate::site::{link, STD};
use crate::Files;

/// The pages, by file name, and the index that lists them.
pub fn pages(std: Std) -> Result<Files, Refused> {
    let modules = std.modules();
    let links = links(std, &modules);
    let mut out = Files::new();
    let mut index = "---\ntitle: Standard Library\n---\n\nThe Nomi standard library, generated \
                     from each module's `///` doc comments.\n\n"
        .to_string();
    for module in modules {
        let Some(page) = page(std, module, &links)? else {
            continue;
        };
        out.insert(format!("{}.md", module.name), page);
        index += &format!("- [std::{}]({})\n", module.path(), address(module));
    }
    out.insert("index.md".to_string(), index);
    Ok(out)
}

/// The address of a module's page on the site.
fn address(module: Module) -> String {
    link(STD, module.name, "", false)
}

/// Where each function of an interface is, by `Add.add`.
type Links = HashMap<String, String>;

fn links(std: Std, modules: &[Module]) -> Links {
    let mut out = Links::new();
    for &module in modules {
        for entry in entries(std, module) {
            if entry.kind == DeclKind::Member {
                let link = link(STD, module.name, &anchor(module, &entry), false);
                out.insert(format!("{}.{}", entry.group.name, entry.name), link);
            }
        }
    }
    out
}

fn page(std: Std, module: Module, links: &Links) -> Result<Option<String>, Refused> {
    let entries = entries(std, module);
    if entries.is_empty() {
        return Ok(None);
    }
    let lowered = Lowered::new(std, module)?;
    let acts = |x: &Entry| lowered.acts(std, module, x);
    let path = module.path();
    let mut out = format!("---\ntitle: std::{path}\n---\n\n");
    let doc = module_doc(&std.sources[module.file].text);
    let (intro, guide) = split_at_heading(&doc);
    add(&mut out, intro);
    out += &format!("Import with `import std::{path}`.\n\n");
    if entries.iter().any(acts) {
        out += &overview(module);
    }
    out += &exports(module, &entries);
    add(&mut out, guide);
    // A link to the page's own function names no page.
    let link = |of: &str| {
        let link = links.get(of)?;
        let own = link.strip_prefix(&address(module));
        Some(own.unwrap_or(link))
    };
    let shared = shared_labels(module, &entries);
    for (group, entries) in groups(&entries) {
        let label = group.label(module);
        out += &format!(
            "## {}{}\n\n",
            question(&label),
            group_heading(module, group)
        );
        for entry in entries {
            if !entry.heads_group() {
                out += &entry_heading(module, entry, &shared);
            }
            out += &body(std, module, entry, &lowered, &link);
        }
    }
    Ok(Some(out))
}

/// What a page says of its entries that have an effect.
pub fn overview(module: Module) -> String {
    format!(
        "Entries marked \"Has effects\" have effects, and a project with [effects \
         lists](/tooling/effects/#effects-lists) must allow `std::{}` to use one.\n\n",
        module.path()
    )
}

/// Adds the paragraphs of `text`, when it has any.
fn add(out: &mut String, text: &str) {
    if !text.is_empty() {
        out.push_str(text);
        out.push_str("\n\n");
    }
}

fn owned(owner: &str, name: &str) -> String {
    let (owner, name) = (escaped(owner), escaped(name));
    format!(
        "<span class=\"nomi-ref-owner\">{owner}.</span><span class=\"nomi-ref-name\">{name}</span>"
    )
}

fn group_heading(module: Module, group: Group) -> String {
    match group.kind {
        "function" | "value" => owned(module.short_name(), group.name),
        kind => format!(
            "<span class=\"nomi-ref-detail\">{kind} </span><span class=\"nomi-ref-name\">{}</span>",
            escaped(group.name)
        ),
    }
}

fn entry_heading(module: Module, entry: &Entry, shared: &HashSet<String>) -> String {
    let mut label = entry.label(module);
    let mut heading = owned(entry.group.name, entry.name);
    let block = entry.block.as_ref();
    if let Some(block) = block.filter(|_| shared.contains(&label)) {
        let interface = escaped(&block.interface);
        heading += &format!(" <span class=\"nomi-ref-detail\">{interface}</span>");
        label += &format!(" {}", block.interface);
    }
    let mut out = format!("### {}{heading}\n\n", question(&label));
    if let Some(block) = block {
        let header = escaped(&block.header());
        out += &format!("<p class=\"nomi-ref-context\">{header}</p>\n\n");
    }
    out
}

/// What a page says of the declaration of `entry`. `effect` is the line that
/// one with an effect has under its signature.
pub fn declared(
    std: Std,
    module: Module,
    entry: &Entry,
    lowered: &Lowered,
    effect: &str,
) -> Option<String> {
    let mut out = in_reference(std.program, std.sources, entry.decl)?;
    if lowered.acts(std, module, entry) {
        let end = out.find("\n```").map_or(0, |x| x + "\n```".len());
        out.insert_str(end, &format!("\n\n{effect}"));
    }
    Some(out + "\n\n")
}

fn body<'l>(
    std: Std,
    module: Module,
    entry: &Entry,
    lowered: &Lowered,
    link: &dyn Fn(&str) -> Option<&'l str>,
) -> String {
    let effect = format!(
        "<p class=\"nomi-ref-reach\">Has effects: <code>std::{}</code>.</p>",
        module.path()
    );
    let Some(mut out) = declared(std, module, entry, lowered, &effect) else {
        return String::new();
    };
    let of = entry.interface.map(|x| format!("{x}.{}", entry.name));
    if let Some((of, link)) = of.and_then(|x| Some((link(&x)?, x))).map(|x| (x.1, x.0)) {
        out = out.replace(
            &format!("*impl* `{of}`"),
            &format!("*impl* [`{of}`]({link})"),
        );
    }
    if let Some(variants) = variants(entry) {
        out += &format!("<p class=\"nomi-ref-context\">Variants</p>\n\n{variants}");
    }
    for test in entry.shape.map_or(&[][..], attached) {
        let code = escaped(&render_attached(&test.kind));
        if !code.is_empty() {
            out += &example(module, &code, &lowered.lacks(test.head.pos));
        }
    }
    out
}

/// The example `code`, which the page can run when it lacks nothing.
fn example(module: Module, code: &str, lacks: &BTreeSet<Asked>) -> String {
    let name = module.name;
    if lacks.is_empty() {
        return format!(
            "<pre data-nomi-stdlib-module=\"{name}\"><code class=\"language-nomi-test\">{code}\
             </code></pre>\n\n"
        );
    }
    let (names, does): (Vec<&str>, Vec<&str>) = lacks.iter().map(|&x| names(x)).unzip();
    let (names, does) = (names.join(" "), does.join(" and "));
    format!(
        "<pre data-nomi-stdlib-module=\"{name}\" data-nomi-browser-lacks=\"{names}\">\
         <code class=\"language-nomi\">{code}</code></pre>\n\n\
         <p class=\"nomi-ref-note\">Not run here: this example {does}, which a browser cannot do. \
         <code>nomi test</code> runs it.</p>\n\n"
    )
}

/// What the doc comments of an enum's variants say, for one that shows them
/// and that has any.
pub fn variants(entry: &Entry) -> Option<String> {
    let of = cast::<EnumDef>(entry.shape?).filter(|x| !x.opaque)?;
    let mut out = String::new();
    for variant in &of.variants {
        let doc = variant.kind.doc.trim();
        if doc.is_empty() {
            continue;
        }
        out += &format!("- **`{}`**\n\n", variant.kind.name);
        for line in doc.split('\n') {
            match line.trim().is_empty() {
                true => out.push('\n'),
                false => out += &format!("  {line}\n"),
            }
        }
        out.push('\n');
    }
    Some(out).filter(|x| !x.is_empty())
}

/// The links to the types, the interfaces and the values of a module.
fn exports(module: Module, entries: &[Entry]) -> String {
    let is_type = |x: DeclKind| x.is_type() && x != DeclKind::Interface;
    let lists: [(&str, &dyn Fn(DeclKind) -> bool); 3] = [
        ("Types", &is_type),
        ("Interfaces", &|x| x == DeclKind::Interface),
        ("Values", &|x| x == DeclKind::Once),
    ];
    let mut out = String::new();
    for (title, is_of) in lists {
        let mut seen = HashSet::new();
        let of = entries
            .iter()
            .filter(|x| is_of(x.kind) && seen.insert(x.name));
        let items = of.map(|x| {
            let (anchor, name) = (escaped(&anchor(module, x)), escaped(x.name));
            format!("<li><a href=\"#{anchor}\"><code>{name}</code></a></li>")
        });
        let items: String = items.collect();
        if !items.is_empty() {
            out += &format!("<section><p>{title}</p><ul>{items}</ul></section>\n");
        }
    }
    match out.is_empty() {
        true => out,
        false => format!("## Exports\n\n<div class=\"nomi-ref-exports\">\n{out}</div>\n\n"),
    }
}

fn anchor(module: Module, entry: &Entry) -> String {
    slug(&entry.label(module))
}

/// The id of the heading `label`. The site gives a heading its own, which
/// drops a `?`, so that `Float.nan` and `Float.nan?` would share one. Here it
/// is `-q`: `floatnan-q`.
fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' | '_' => out.push(c),
            '?' => out.push_str("-q"),
            ' ' | '\t' | '\n' | '-' if !out.is_empty() && !out.ends_with('-') => out.push('-'),
            _ => {}
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    out
}

/// The anchor that a heading with a `?` starts with, since the site's own id
/// of it drops that.
fn question(label: &str) -> String {
    match label.contains('?') {
        true => format!("<a id=\"{}\"></a>", slug(label)),
        false => String::new(),
    }
}

/// What a module's `//#` comments say.
pub fn module_doc(text: &str) -> String {
    let lines = text.split('\n').filter_map(|line| {
        let line = line.trim().strip_prefix("//#")?;
        Some(line.strip_prefix(' ').unwrap_or(line))
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The doc of a module before its first `## ` heading, which a page starts
/// with, and the rest, its guide.
fn split_at_heading(doc: &str) -> (&str, &str) {
    let mut at = 0;
    for line in lines(doc) {
        if !line.is_code && line.text.starts_with("## ") {
            return (doc[..at].trim(), doc[at..].trim());
        }
        at += line.text.len() + 1;
    }
    (doc.trim(), "")
}
