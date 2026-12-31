//! Each link within the site leads to a page that it has, and to a heading or
//! another place with an id there. The sections that are generated are made
//! here, so a heading or a page with another name fails before the site breaks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use nomi_compile::command::on_its_own_stack;
use nomi_docgen::markdown::{code_span, heading, heading_text, lines, Slugs};
use nomi_docgen::site::{SPEC, TOOLING, WRITING};
use nomi_docgen::{guide, of_std, reference, spec, Files};
use nomi_hover::keyword_docs::DOCS;

const REFERENCE: &str = "/reference/";

/// The sections that are written below the tour's pages and are in no
/// repository, so that what is there is of an earlier build.
const GENERATED: [&str; 4] = ["spec", "writing", "tooling", "reference"];

/// The page that reads the query of a link to it, for its table's filters.
const EXAMPLES: &str = "/examples/";

fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.ancestors().nth(2).unwrap().to_path_buf()
}

/// The part of `text` between each `open` and the next `close`.
fn between<'t>(text: &'t str, open: &'t str, close: &'t str) -> impl Iterator<Item = &'t str> {
    let parts = text.split(open).skip(1);
    parts.filter_map(move |x| Some(x.split_once(close)?.0))
}

/// `text` without its marks of HTML, and with its entities as what they are.
fn without_marks(text: &str) -> String {
    let mut parts = text.split('<');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        match part.split_once('>') {
            Some((_, rest)) => out += rest,
            None => out = out + "<" + part,
        }
    }
    let entities = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ];
    entities
        .into_iter()
        .fold(out, |x, (from, to)| x.replace(from, to))
}

/// The pages of the site, each by its path there.
#[derive(Default)]
struct Site {
    pages: BTreeMap<String, Page>,
}

struct Page {
    text: String,
    ids: BTreeSet<String>,
}

impl Site {
    /// Adds the pages of a section that starts at `section`.
    fn add(&mut self, section: &str, files: Files) {
        for (name, text) in files {
            let Some(name) = name.strip_suffix(".md") else {
                continue;
            };
            let name = match name.strip_suffix("index") {
                Some(folder) if folder.is_empty() || folder.ends_with('/') => folder.to_string(),
                _ => format!("{name}/"),
            };
            let ids = ids(&text, section == REFERENCE);
            self.pages
                .insert(format!("{section}{name}"), Page { text, ids });
        }
    }

    /// What is wrong with the link to `target` on the page `from`.
    fn wrong(&self, from: &str, target: &str) -> Option<String> {
        let (path, id) = target.split_once('#').unwrap_or((target, ""));
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let path = match path {
            "" => from.to_string(),
            path => format!("{}/", path.trim_end_matches('/')),
        };
        let Some(page) = self.pages.get(&path) else {
            return Some(format!("{target}: there is no such page"));
        };
        if !matches!(id, "" | "_top") && !page.ids.contains(id) {
            return Some(format!("{target}: the page has no such id"));
        }
        if !query.is_empty() && path != EXAMPLES {
            return Some(format!("{target}: the page reads no query"));
        }
        let mut parts = query.split('&').filter(|x| !x.is_empty());
        let other = parts.find(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            let select = format!("<select data-filter=\"{name}\">");
            let of = between(&page.text, &select, "</select>").next();
            let value = value.replace('+', " ").replace("%20", " ");
            !of.is_some_and(|x| between(x, "<option value=\"", "\"").any(|x| x == value))
        });
        other.map(|x| format!("{target}: the table has no filter {x}"))
    }
}

/// The ids of a page: its headings', and those that its HTML has. The headings
/// of the reference are written in HTML.
fn ids(text: &str, is_reference: bool) -> BTreeSet<String> {
    let mut slugs = Slugs::default();
    let mut out = BTreeSet::new();
    for line in lines(text).iter().filter(|x| !x.is_code) {
        if let Some((2.., title)) = heading(&line.text) {
            out.insert(slugs.add(&match is_reference {
                true => heading_text(&without_marks(title)),
                false => heading_text(title),
            }));
        }
        let own = match is_reference {
            true => " id=\"",
            false => "<a id=\"",
        };
        out.extend(between(&line.text, own, "\"").map(str::to_string));
    }
    out
}

/// `text` without its spans of code, which have no links.
fn without_code(mut text: &str) -> String {
    let mut out = String::new();
    while let Some(at) = text.find('`') {
        out += &text[..at];
        text = &text[at + code_span(&text[at..]).1..];
    }
    out + text
}

/// The links of a page to pages of the site, each with its line.
fn links(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (line, at) in lines(text).iter().zip(1..).filter(|x| !x.0.is_code) {
        let prose = without_code(&line.text);
        for open in ["](", "href=\""] {
            for rest in prose.split(open).skip(1) {
                let is_end = |c: char| c.is_whitespace() || matches!(c, ')' | '"');
                let target = rest.split(is_end).next().unwrap_or_default();
                if target.starts_with(['/', '#']) {
                    out.push((at, target.to_string()));
                }
            }
        }
    }
    out
}

/// The tour's own pages, by their paths below its content.
fn chapters() -> Files {
    let dir = root().join("tour/src/content/docs");
    let mut out = Files::new();
    let mut left = vec![dir.clone()];
    while let Some(at) = left.pop() {
        for entry in fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(&dir).unwrap().to_str().unwrap();
            let name = name.replace('\\', "/");
            if GENERATED.contains(&&name[..]) {
                continue;
            }
            if path.is_dir() {
                left.push(path);
            } else if name.ends_with(".md") {
                out.insert(name, fs::read_to_string(&path).unwrap());
            }
        }
    }
    out
}

/// The modules that the tour's sidebar lists.
fn listed(config: &str) -> Vec<&str> {
    let of = between(config, "const referenceItems = [", "].map(").next();
    let of = of.and_then(|x| x.split_once("...[")).unwrap_or_default().1;
    of.split('\'').skip(1).step_by(2).collect()
}

#[test]
fn a_page_is_read_for_its_links_and_its_ids() {
    let text =
        "# A\n## `b?` c\n<a id=\"d\"></a> [`x`](/y/#z) [w](v) `[u](/t/)`\n```\n[x](/n/)\n```\n<a href=\"#d\">";
    assert_eq!(
        ids(text, false).into_iter().collect::<Vec<_>>(),
        ["b-c", "d"]
    );
    let expect = [(3, "/y/#z".to_string()), (7, "#d".to_string())];
    assert_eq!(links(text), expect);
    let of = "### <span class=\"a\">List&lt;T&gt;</span>\n<tr id=\"e\">";
    assert_eq!(
        ids(of, true).into_iter().collect::<Vec<_>>(),
        ["e", "listt"]
    );
    let config = "const referenceItems = [\n{ label: 'S' },\n...[\n'a',\n'b/c',\n].map((x) => 'd')";
    assert_eq!(listed(config), ["a", "b/c"]);
}

#[test]
fn a_wrong_link_is_found() {
    let mut site = Site::default();
    let select = "<select data-filter=\"subject\"><option value=\"a b\"></select>";
    let files = [("index.md", "## A"), ("examples/index.md", select)];
    site.add("/", files.map(|(x, y)| (x.into(), y.into())).into());
    let wrong = |target: &str| site.wrong("/", target).unwrap_or_default();
    for target in [
        "/",
        "/#a",
        "#a",
        "#_top",
        "/examples",
        "/examples/?subject=a+b",
    ] {
        assert_eq!(wrong(target), "");
    }
    assert_eq!(wrong("/b/"), "/b/: there is no such page");
    assert_eq!(wrong("#b"), "#b: the page has no such id");
    assert_eq!(wrong("/?a=b"), "/?a=b: the page reads no query");
    let other = "/examples/?subject=c";
    assert_eq!(
        wrong(other),
        format!("{other}: the table has no filter subject=c")
    );
}

#[test]
fn each_link_of_the_site_leads_to_a_place_that_it_has() {
    let docs = root().join("docs");
    let mut wrong = Vec::new();
    let mut site = Site::default();
    let sections = [
        (SPEC, spec::pages(&docs.join("spec.md"))),
        (WRITING, guide::writing(&docs.join("style.md"))),
        (TOOLING, guide::tooling(&docs.join("tooling.md"))),
    ];
    for (section, made) in sections {
        let (files, unresolved) = made.unwrap();
        wrong.extend(
            unresolved
                .iter()
                .map(|x| format!("{section}: {x} names nothing")),
        );
        site.add(section, files);
    }
    site.add("/", chapters());
    // The pages of the reference have links to one another alone, which their
    // generator makes from the pages that there are.
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut found = Vec::new();
    for (name, page) in &site.pages {
        found.extend(links(&page.text).into_iter().map(|x| (name.clone(), x)));
    }
    let made = on_its_own_stack(|| of_std(reference::pages));
    let made = made.map_err(|x| x.to_string()).and_then(|x| x).unwrap();
    let modules = made.keys().filter_map(|x| x.strip_suffix(".md"));
    let modules: Vec<String> = modules
        .filter(|x| *x != "index")
        .map(str::to_string)
        .collect();
    site.add(REFERENCE, made);

    for (page, (line, target)) in &found {
        let to = target.trim_start_matches('/').split(['/', '#']).next();
        *counts.entry(to.unwrap_or_default()).or_default() += 1;
        wrong.extend(
            site.wrong(page, target)
                .map(|x| format!("{page}:{line}: {x}")),
        );
    }
    for doc in DOCS {
        let why = site.wrong("/", doc.link);
        wrong.extend(why.map(|x| format!("the hover of `{}`: {x}", doc.word)));
    }
    let config = fs::read_to_string(root().join("tour/astro.config.mjs")).unwrap();
    let listed = listed(&config);
    println!(
        "{} links and {} of keywords, to {} pages; {} modules in the sidebar",
        found.len(),
        DOCS.len(),
        site.pages.len(),
        listed.len()
    );
    assert!(
        counts["reference"] >= 100 && counts["pipes"] >= 20,
        "{counts:?}"
    );
    assert_eq!(wrong, [""; 0]);
    assert_eq!(
        listed, modules,
        "the sidebar's modules, and those with a page"
    );
}
