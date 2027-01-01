//! A guide under `docs/` as a page for each of its `## Topic`s: Writing Nomi
//! (`style.md`) and Tooling (`tooling.md`), whose first page is `install.md`
//! whole.
//!
//! A bare `§N` in Writing Nomi names its rule N. `spec §N`, in the forms that
//! the spec's own pages read, names a section of the spec. A paragraph's lines
//! are joined before the references are read, so a reference can wrap.

use std::collections::HashMap;
use std::path::Path;

use crate::markdown::{
    cell, first_paragraph, first_sentence, heading, heading_text, lines, list_item, numbered,
    page_slug, plain_text, rendered, with_references, with_targets, Line, Slugs,
};
use crate::site::{
    front, in_repository, index_front, is_elsewhere, link, made_from, read, sidebar, Made, SIDEBAR,
    SPEC, TOOLING, WRITING,
};
use crate::spec::{Found, Spec};
use crate::tabs::expanded;
use crate::Files;

/// The name of the page of `docs/install.md` in the Tooling section.
const INSTALL: &str = "install";

struct Guide<'s> {
    /// Where its section is on the site.
    site: &'static str,
    /// Its name in `docs/`.
    file: &'static str,
    preamble: Vec<Line>,
    topics: Vec<Topic>,
    /// The `### N. Rule`s, in order from 1, of one that has them.
    rules: Vec<Rule>,
    /// Where each heading is, by the id that GitHub gives it in the document:
    /// its topic, and its anchor there, which is empty for the topic's own.
    anchors: HashMap<String, (usize, String)>,
    spec: &'s Spec,
}

struct Topic {
    title: String,
    slug: String,
    body: Vec<Line>,
}

struct Rule {
    title: String,
    topic: usize,
    anchor: String,
}

/// A heading of a page with its link.
struct Part {
    title: String,
    link: String,
}

fn is_whole(line: &Line) -> bool {
    let text = line.text.trim();
    line.is_code || text.is_empty() || text == "---" || text.starts_with(['#', '|', '>', '<'])
}

/// `lines` with those of each paragraph and list item as one.
fn joined(lines: &[Line]) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for line in lines {
        let text = line.text.trim();
        match out.last_mut() {
            Some(last) if !is_whole(last) && !is_whole(line) && list_item(text).is_none() => {
                last.text.push(' ');
                last.text.push_str(text);
            }
            _ => out.push(line.clone()),
        }
    }
    out
}

impl<'s> Guide<'s> {
    fn read(
        path: &Path,
        site: &'static str,
        file: &'static str,
        spec: &'s Spec,
    ) -> Result<Guide<'s>, String> {
        let shown = path.display().to_string();
        let has_rules = site == WRITING;
        let mut out = Guide {
            site,
            file,
            preamble: Vec::new(),
            topics: Vec::new(),
            rules: Vec::new(),
            anchors: HashMap::new(),
            spec,
        };
        let (mut ids, mut own_ids) = (Slugs::default(), Slugs::default());
        for line in expanded(&shown, &lines(&read(path)?))? {
            let of = heading(&line.text).filter(|_| !line.is_code);
            if let Some((level, text)) = of {
                let shown_text = heading_text(text);
                if level == 1 && out.topics.is_empty() {
                    continue;
                }
                let id = ids.add(&shown_text);
                if level == 2 {
                    let slug = page_slug(text);
                    if out.topics.iter().any(|x| x.slug == slug) {
                        return Err(format!("two topics would both be {site}{slug}/"));
                    }
                    out.anchors.insert(id, (out.topics.len(), String::new()));
                    out.topics.push(Topic {
                        title: text.trim().to_string(),
                        slug,
                        body: Vec::new(),
                    });
                    own_ids = Slugs::default();
                    continue;
                }
                let Some(topic) = out.topics.len().checked_sub(1) else {
                    let line = nomi_text::quote::quote(line.text.as_bytes());
                    return Err(format!(
                        "{shown}: heading {line} comes before the first `## Topic`"
                    ));
                };
                let anchor = own_ids.add(&shown_text);
                out.anchors.insert(id, (topic, anchor.clone()));
                let rule = numbered(text).filter(|_| has_rules && level == 3);
                if let Some((number, title)) = rule {
                    let last = out.rules.len();
                    if number != last + 1 {
                        return Err(format!(
                            "{shown}: rule {number} follows rule {last}; number the rules 1, 2, \
                             3, ... in order"
                        ));
                    }
                    out.rules.push(Rule {
                        title: title.trim().to_string(),
                        topic,
                        anchor,
                    });
                }
            }
            match out.topics.last_mut() {
                Some(topic) => topic.body.push(line),
                None => out.preamble.push(line),
            }
        }
        if out.rules.is_empty() && has_rules {
            return Err(format!("{shown} holds no `### N. Rule` sections"));
        }
        if out.topics.is_empty() {
            return Err(format!("{shown} holds no `## ` sections"));
        }
        Ok(out)
    }

    fn link(&self, topic: usize, anchor: &str, from: Option<usize>) -> String {
        let slug = &self.topics[topic].slug;
        link(self.site, slug, anchor, from == Some(topic))
    }

    /// The link to `target`, of a link that the document has, when it is
    /// another on the page of the topic at `from`.
    fn target(&self, target: &str, from: Option<usize>, found: &mut Found) -> Option<String> {
        if is_elsewhere(target) {
            return None;
        }
        let (file, anchor) = target.split_once('#').unwrap_or((target, ""));
        let is_section = anchor.is_empty();
        let link = match file {
            "spec.md" if is_section => Some(SPEC.to_string()),
            "spec.md" => self.spec.link_to_anchor(anchor, None),
            x if x.is_empty() || x == self.file => match is_section {
                true => Some(self.site.to_string()),
                false => self.anchors.get(anchor).map(|x| self.link(x.0, &x.1, from)),
            },
            "install.md" => Some(link(TOOLING, INSTALL, anchor, false)),
            "style.md" if is_section => Some(WRITING.to_string()),
            "tooling.md" if is_section => Some(TOOLING.to_string()),
            _ => Some(in_repository(target)),
        };
        if link.is_none() {
            found.unresolved.push(target.to_string());
        }
        link
    }

    fn prose(&self, line: &str, from: Option<usize>, found: &mut Found) -> String {
        let line = with_targets(line, &mut |x| self.target(x, from, found));
        with_references(&line, &mut |before, text| {
            if before.ends_with("spec ") {
                return self.spec.reference(text, None, found);
            }
            let number = text.trim_start_matches(|c: char| c.is_ascii_digit());
            let number = &text[..text.len() - number.len()];
            let at: usize = number.parse().ok()?;
            let Some(rule) = at.checked_sub(1).and_then(|x| self.rules.get(x)) else {
                found.unresolved.push(format!("§{number} (no such rule)"));
                return None;
            };
            let link = self.link(rule.topic, &rule.anchor, from);
            Some((number.len(), link))
        })
    }

    fn render(&self, lines: &[Line], from: Option<usize>, found: &mut Found) -> String {
        rendered(&joined(lines), &mut |_, x| self.prose(x, from, found))
    }

    /// The `###` headings of the topic at `at`.
    fn parts(&self, at: usize) -> Vec<Part> {
        let mut ids = Slugs::default();
        let headings = self.topics[at].body.iter().filter(|x| !x.is_code);
        let headings = headings.filter_map(|x| heading(&x.text).filter(|x| x.0 >= 3));
        let parts = headings.filter_map(|(level, text)| {
            let id = ids.add(&heading_text(text));
            (level == 3).then(|| Part {
                title: text.trim().to_string(),
                link: self.link(at, &id, None),
            })
        });
        parts.collect()
    }
}

/// The text of `titles` in a page's description.
fn listed<'t>(titles: impl Iterator<Item = &'t String>) -> String {
    let titles: Vec<String> = titles.map(|x| plain_text(x)).collect();
    titles.join("; ")
}

/// The files of Writing Nomi, from the guide at `path` and the spec beside it.
pub fn writing(path: &Path) -> Made {
    let spec = Spec::read(&path.with_file_name("spec.md"))?;
    let guide = Guide::read(path, WRITING, "style.md", &spec)?;
    let mut found = Found::default();
    let made = made_from("style.md", "style", "style.md", "writing");
    let mut out = Files::new();
    let mut links = vec![("Overview".to_string(), WRITING.to_string())];
    let mut index = index_front(
        "Writing Nomi",
        "How to write idiomatic Nomi: conventions for layout, names, calls, types, patterns, \
         failure, collections, tests and module APIs.",
        &made,
    );
    index += &guide.render(&guide.preamble, None, &mut found);
    index += &format!(
        "\nThese pages are generated from [`docs/style.md`]({}) in the repository.\n",
        in_repository("style.md")
    );
    for (at, topic) in guide.topics.iter().enumerate() {
        let title = heading_text(&topic.title);
        let rules = guide.rules.iter().enumerate();
        let rules: Vec<_> = rules.filter(|x| x.1.topic == at).collect();
        let description = match (rules.first(), rules.last()) {
            (Some(first), Some(last)) => {
                let (first, last) = (first.0 + 1, last.0 + 1);
                let titles = listed(rules.iter().map(|x| &x.1.title));
                format!("Writing Nomi, rules {first} to {last}: {titles}.")
            }
            _ => String::new(),
        };
        let page = guide.render(&topic.body, Some(at), &mut found);
        out.insert(
            format!("{}.md", topic.slug),
            front(&title, &description, &made) + &page,
        );
        links.push((title, guide.link(at, "", None)));
        index += &format!("\n## {}\n\n", topic.title);
        for (n, rule) in rules {
            let link = guide.link(at, &rule.anchor, None);
            index += &format!("- [{}. {}]({link})\n", n + 1, rule.title);
        }
    }
    out.insert("index.md".to_string(), index);
    out.insert(SIDEBAR.to_string(), sidebar(&links));
    Ok((out, found.unresolved))
}

/// The row of a page in the Tooling section's index: its parts, or `lead` for
/// one that has none.
fn row(title: &str, link: &str, parts: &[Part], lead: &str) -> String {
    let parts = parts.iter().map(|x| format!("[{}]({})", x.title, x.link));
    let parts = parts.collect::<Vec<_>>().join(", ");
    let covers = if parts.is_empty() { lead } else { &parts };
    format!("| [{}]({link}) | {} |\n", cell(title), cell(covers))
}

/// The files of Tooling, from the guide at `path` and the documents beside it.
pub fn tooling(path: &Path) -> Made {
    let spec = Spec::read(&path.with_file_name("spec.md"))?;
    let guide = Guide::read(path, TOOLING, "tooling.md", &spec)?;
    let mut found = Found::default();
    let mut of_install = Found::default();
    let install = install(&path.with_file_name("install.md"), &spec, &mut of_install)?;
    let made = made_from("tooling.md", "tooling", "tooling.md", "tooling");
    let mut out = Files::new();
    let at_install = link(TOOLING, INSTALL, "", false);
    let mut links = vec![
        ("Overview".to_string(), TOOLING.to_string()),
        (install.title.clone(), at_install.clone()),
    ];
    let mut index = index_front(
        "Tooling",
        "The nomi command and its flags, nomi.toml, effects lists, packages and dependencies, the \
         test runner, builds, environment variables and editor support.",
        &made,
    );
    index += &guide.render(&guide.preamble, None, &mut found);
    index += &format!(
        "\nThese pages are generated from [`docs/tooling.md`]({}) and [`docs/install.md`]({}) in \
         the repository.\n\n| Page | What it covers |\n|---|---|\n",
        in_repository("tooling.md"),
        in_repository("install.md")
    );
    index += &row(&install.title, &at_install, &install.parts, "");
    out.insert(format!("{INSTALL}.md"), install.page);
    for (at, topic) in guide.topics.iter().enumerate() {
        let title = heading_text(&topic.title);
        let parts = guide.parts(at);
        let description = match parts.is_empty() {
            true => String::new(),
            false => format!("Nomi tooling: {}.", listed(parts.iter().map(|x| &x.title))),
        };
        let page = guide.render(&topic.body, Some(at), &mut found);
        out.insert(
            format!("{}.md", topic.slug),
            front(&title, &description, &made) + &page,
        );
        let lead = first_sentence(&first_paragraph(&topic.body));
        let lead = guide.prose(&lead, Some(at), &mut found);
        let link = guide.link(at, "", None);
        index += &row(&topic.title, &link, &parts, &lead);
        links.push((title, link));
    }
    found.unresolved.append(&mut of_install.unresolved);
    out.insert("index.md".to_string(), index);
    out.insert(SIDEBAR.to_string(), sidebar(&links));
    Ok((out, found.unresolved))
}

struct Install {
    title: String,
    page: String,
    parts: Vec<Part>,
}

/// `docs/install.md` as one page. Its first topics can be numbered steps,
/// `## 1. Install`, which the page shows as a list.
fn install(path: &Path, spec: &Spec, found: &mut Found) -> Result<Install, String> {
    let text = read(path)?;
    let title = text.lines().next().unwrap_or_default();
    let title = title.strip_prefix("# ").unwrap_or(title).trim();
    let guide = Guide::read(path, TOOLING, "install.md", spec)?;
    let made = made_from("install.md", "tooling", "tooling.md", "tooling");
    let mut page = front(title, "", &made) + &guide.render(&guide.preamble, None, found);
    let mut ids = Slugs::default();
    let mut parts = Vec::new();
    let steps = guide
        .topics
        .iter()
        .take_while(|x| numbered(&x.title).is_some());
    let steps = steps.count();
    for (at, topic) in guide.topics.iter().enumerate() {
        let body = guide.render(&topic.body, None, found);
        let step = numbered(&topic.title);
        if step.is_some_and(|x| at >= steps || x.0 != at + 1) {
            let (path, title) = (path.display(), &topic.title);
            return Err(format!(
                "{path}: step `## {title}` is out of order; number the steps 1, 2, 3, ... in the \
                 page's first sections"
            ));
        }
        let title = step.map_or(&topic.title[..], |x| x.1);
        page += &match step {
            Some(_) => {
                let open = if at == 0 {
                    "\n<ol class=\"nomi-steps\">\n"
                } else {
                    ""
                };
                let close = if at + 1 == steps { "\n</ol>\n" } else { "" };
                format!("{open}\n<li class=\"nomi-step\">\n\n## {title}\n\n{body}\n</li>\n{close}")
            }
            None => format!("\n## {title}\n\n{body}"),
        };
        parts.push(Part {
            title: title.to_string(),
            link: link(TOOLING, INSTALL, &ids.add(&heading_text(title)), false),
        });
    }
    Ok(Install {
        title: title.to_string(),
        page,
        parts,
    })
}
