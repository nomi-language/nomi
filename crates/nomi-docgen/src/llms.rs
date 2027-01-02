//! The files for models: the cheat sheet's page, and at the site's root
//! `llms.txt`, `llms-full.txt` and the cheat sheet as Markdown.

use std::path::Path;

use nomi_compile::Refused;
use nomi_format::render_attached;
use nomi_hover::attached;

use crate::effects::Lowered;
use crate::entries::{entries, groups, shared_labels, Module, Std};
use crate::markdown::{heading, lines};
use crate::reference::{declared, module_doc, overview, variants};
use crate::site::read;
use crate::Files;

/// The site. What is read outside it links to it with this.
const SITE: &str = "https://nomi-lang.org";

const SUMMARY: &str = "Nomi is a statically typed, fully immutable, functional-first language. A body closes with `end` and braces hold only data, calls are qualified (`String.trim(s)`, never `s.trim()`), a named struct is built by its name (`Point{x: 1}`) and one with no name is its brace alone (`{x: 1}`, a field punned as `{x:}`), collection literals have no symbol (`[1, 2]` is a list, `{\"a\" => 1}` a map), errors are `Option` and `Result` values passed up with `try`, and tasks run inside `concurrent` blocks. A program is compiled to an image that Nomi's own engine runs, on a machine or in a browser, and `nomi build` writes an executable.";

/// The guides for those who write another language.
const COMING_FROM: &str = "Coming from…";

const CHEAT_SHEET: &str = "/cheat-sheet/";

/// The files, by their paths in the tour at `tour`, from the documents of the
/// repository at `root` and `api`, what std declares.
pub fn files(root: &Path, tour: &Path, api: &str) -> Result<Files, String> {
    let docs = root.join("docs");
    let cheat_sheet = read(&docs.join("cheatsheet.md"))?;
    let spec = read(&docs.join("spec.md"))?;
    let style = read(&docs.join("style.md"))?;
    let config = read(&tour.join("astro.config.mjs"))?;
    let page = cheat_sheet_page(&cheat_sheet);
    let cheat_sheet = without_runs(&cheat_sheet);
    let files = [
        ("src/content/docs/cheat-sheet.md", page),
        ("public/cheatsheet.md", absolute(&cheat_sheet)),
        ("public/llms.txt", index(&config, tour)),
        (
            "public/llms-full.txt",
            full([&cheat_sheet, &spec, &style], api),
        ),
    ];
    Ok(files.map(|x| (x.0.to_string(), x.1)).into())
}

/// `text` with `with` for each part from an `open` to the next `close`.
fn without(text: &str, open: &str, close: &str, with: &dyn Fn(&mut String, &mut &str)) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, from)) = rest.split_once(open) {
        let Some((_, after)) = from.split_once(close) else {
            break;
        };
        out.push_str(before);
        rest = after;
        with(&mut out, &mut rest);
    }
    out + rest
}

/// `text` with its examples as plain ones, and none of what they print.
fn without_runs(text: &str) -> String {
    let lines = text
        .split('\n')
        .map(|x| match x.starts_with("```nomi-run") {
            true => "```nomi",
            false => x,
        });
    let text = lines.collect::<Vec<_>>().join("\n");
    without(&text, "\n<!-- expect\n", "\n-->\n", &|out, _| {
        out.push('\n')
    })
}

/// `text` without its comments, which are for those who edit it. Each goes
/// with the ends of the lines around it, for one.
fn without_comments(text: &str) -> String {
    without(text, "<!--", "-->", &|out, rest| {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        *rest = rest.strip_prefix('\n').unwrap_or(rest);
    })
}

/// `text` with its links to the site as links from anywhere.
fn absolute(text: &str) -> String {
    text.replace("](/", &format!("]({SITE}/"))
}

/// The site's page of the cheat sheet, whose examples a reader can run.
fn cheat_sheet_page(text: &str) -> String {
    let (title, body) = text.split_once('\n').unwrap_or((text, ""));
    let title = title.strip_prefix("# ").unwrap_or(title).trim();
    let body = body.replace(&format!("]({SITE}/"), "](/");
    format!(
        "---\ntitle: {title}\ndescription: The rules of Nomi most often written wrong, each with \
         a checked example.\n---\n{body}"
    )
}

/// The labels and the links of the group `label` of the tour's sidebar.
fn group<'c>(config: &'c str, label: &str) -> Vec<(&'c str, &'c str)> {
    let start = format!("label: '{label}',");
    let Some((_, rest)) = config.split_once(&start) else {
        return Vec::new();
    };
    links(rest.split_once("],").map_or(rest, |x| x.0))
}

/// The labels and the links of the tour's sidebar from the group `from` to
/// the group `to`, whatever groups are between them.
fn span<'c>(config: &'c str, from: &str, to: &str) -> Vec<(&'c str, &'c str)> {
    let start = format!("label: '{from}',");
    let Some((_, rest)) = config.split_once(&start) else {
        return Vec::new();
    };
    let end = format!("label: '{to}',");
    links(rest.split_once(&end).map_or(rest, |x| x.0))
}

/// The label and the link of each item that `of` has.
fn links(of: &str) -> Vec<(&str, &str)> {
    let items = of.split("{ label: '").skip(1).filter_map(|x| {
        let (label, rest) = x.split_once("', link: '")?;
        Some((label, rest.split_once("' }")?.0))
    });
    items.collect()
}

/// What the front matter of the tour's page at `link` says it is about.
fn description(tour: &Path, link: &str) -> Option<String> {
    // A section's own page is the `index.md` of its directory.
    let page = tour.join("src/content/docs").join(link.trim_matches('/'));
    let files = [page.with_extension("md"), page.join("index.md")];
    let text = files.iter().find_map(|x| read(x).ok())?;
    let text = text.strip_prefix("---\n").unwrap_or(&text);
    let front = text.split_once("\n---").map_or(text, |x| x.0);
    let mut lines = front.lines();
    let of = lines.find_map(|x| x.strip_prefix("description:"))?.trim();
    let of = of.strip_prefix('"').unwrap_or(of);
    let of = of.strip_suffix('"').unwrap_or(of);
    Some(of.replace("\\\"", "\"")).filter(|x| !x.is_empty())
}

/// `llms.txt`: a map of the site.
fn index(config: &str, tour: &Path) -> String {
    let mut out = format!(
        "# Nomi\n\n> {SUMMARY}\n\n\
         Read the cheat sheet before writing Nomi: it lists the rules most often written wrong, \
         each with an example the compiler checks. llms-full.txt holds the cheat sheet, the \
         specification, Writing Nomi and every standard library module's API in one file.\n\n\
         ## Start here\n\n\
         - [Cheat sheet]({SITE}/cheatsheet.md): the rules most often written wrong, with checked \
         examples\n\
         - [Full text]({SITE}/llms-full.txt): the cheat sheet, the specification, Writing Nomi \
         and the standard library in one file\n"
    );
    let mut add = |heading: &str, items: Vec<(&str, &str)>, before: &str| {
        if !items.is_empty() {
            out += heading;
        }
        for (label, link) in items.into_iter().filter(|x| x.1 != CHEAT_SHEET) {
            let about = description(tour, link).map(|x| format!(": {x}"));
            let about = about.unwrap_or_default();
            out += &format!("- [{before}{label}]({SITE}{link}){about}\n");
        }
    };
    // Its heading is part of what each of these is called.
    add("", group(config, COMING_FROM), "Coming from ");
    // The tour's parts are groups of the sidebar, under one heading here, with
    // the pages that stand between them.
    let tour_pages = span(config, "Language Tour", "Libraries");
    add("\n## Language Tour\n\n", tour_pages, "");
    add("\n## Libraries\n\n", group(config, "Libraries"), "");
    out + &format!(
        "\n## Reference\n\n\
         - [Specification]({SITE}/spec/): what the language does, section by section\n\
         - [Writing Nomi]({SITE}/writing/): idiom and API design\n\
         - [Standard library]({SITE}/std/): every module's API, generated from its doc \
         comments\n\
         - [Tooling]({SITE}/tooling/): the `nomi` command, the editors and the language server\n\
         \n## Optional\n\n\
         - [Examples]({SITE}/examples/): Exercism exercises solved in Nomi, with their tests\n"
    )
}

/// `llms-full.txt`: the documents and then what std declares.
fn full(docs: [&str; 3], api: &str) -> String {
    let mut out = format!(
        "# Nomi: the full text\n\n> {SUMMARY}\n\n\
         This file holds, in order: the cheat sheet, the language specification, Writing Nomi \
         (idiom), and the standard library's API. Generated from the Nomi repository's docs/ and \
         std/.\n\n"
    );
    for doc in docs {
        out += absolute(&without_comments(doc)).trim();
        out += "\n\n";
    }
    out + &absolute(api)
}

/// What the reference of std says, as Markdown with no HTML.
pub fn api(std: Std) -> Result<String, Refused> {
    let mut out = "# Standard library\n\nEvery module's public API, from its doc comments. A \
                   module is imported as `import std::<module>`.\n\n"
        .to_string();
    for module in std.modules() {
        out += &module_api(std, module)?;
    }
    Ok(out)
}

fn module_api(std: Std, module: Module) -> Result<String, Refused> {
    let entries = entries(std, module);
    if entries.is_empty() {
        return Ok(String::new());
    }
    let lowered = Lowered::new(std, module)?;
    let path = module.path();
    let mut out = format!("## std::{path}\n\n");
    let doc = module_doc(&std.sources[module.file].text);
    if !doc.trim().is_empty() {
        // Its headings are below the module's.
        for line in lines(doc.trim()) {
            if !line.is_code && heading(&line.text).is_some() {
                out += "##";
            }
            out += &line.text;
            out.push('\n');
        }
        out.push('\n');
    }
    if entries.iter().any(|x| lowered.acts(std, module, x)) {
        out += &overview(module);
    }
    let shared = shared_labels(module, &entries);
    let effect = format!("Has effects: `std::{path}`.");
    for (group, entries) in groups(&entries) {
        out += &format!("### {}\n\n", group.label(module));
        for entry in entries {
            if !entry.heads_group() {
                let label = entry.label(module);
                out += &format!("#### {label}");
                if let Some(block) = &entry.block {
                    if shared.contains(&label) {
                        out += &format!(" {}", block.interface);
                    }
                    out += &format!(" ({})", block.header());
                } else if let Some(interface) = entry.interface {
                    out += &format!(" (impl {interface})");
                }
                out += "\n\n";
            }
            let Some(body) = declared(std, module, entry, &lowered, &effect) else {
                continue;
            };
            out += &body;
            if let Some(variants) = variants(entry) {
                out += &format!("Variants:\n\n{variants}");
            }
            for test in entry.shape.map_or(&[][..], attached) {
                let code = render_attached(&test.kind);
                if !code.is_empty() {
                    let code = code.trim_end_matches('\n');
                    out += &format!("```nomi\n{code}\n```\n\n");
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_out() {
        let text = "a\n```nomi-run manual\nx\n```\n<!-- expect\n1\n-->\nb";
        assert_eq!(without_runs(text), "a\n```nomi\nx\n```\nb");
        assert_eq!(
            without_comments("a\n<!-- b\nc -->\nd <!-- e --> f <!--"),
            "a\nd \n f <!--"
        );
    }

    #[test]
    fn the_groups_of_a_sidebar() {
        let config = "{ label: 'A', items: [\n{ label: 'b', link: '/b/' },\n\
                      { label: 'c d', link: '/c/' },\n],\n{ label: 'e', link: '/e/' }";
        assert_eq!(group(config, "A"), [("b", "/b/"), ("c d", "/c/")]);
        assert_eq!(group(config, "B"), []);
        let config = "label: 'A',\n{ label: 'b', link: '/b/' },\n{\nlabel: 'C',\nitems: [\n\
                      { label: 'd', link: '/d/' },\n],\n},\n{ label: 'e', link: '/e/' },\n\
                      {\nlabel: 'F',";
        assert_eq!(
            span(config, "A", "F"),
            [("b", "/b/"), ("d", "/d/"), ("e", "/e/")]
        );
    }
}
