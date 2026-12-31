//! The Specification section: `docs/spec.md` as a page for each numbered
//! section, and an index.
//!
//! A section reference in the prose is a link: `§13` to the page, `§38.1` to
//! the subsection whose heading has that number, and
//! ``§10, *Bindings with `else`*`` (`§10 *...*`, `§10's *...*`, and a quoted
//! heading) to that heading on the page. A link into the document goes to where its heading is, and
//! one to another file under `docs/` to the repository.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::markdown::{
    cell, first_paragraph, first_sentence, heading, heading_text, lines, numbered, page_slug,
    plain_slug, plain_text, rendered, with_references, with_targets, without_links, Line, Slugs,
};
use crate::site::{
    front, in_repository, index_front, is_elsewhere, link, made_from, read, sidebar, Made, SIDEBAR,
    SPEC,
};
use crate::Files;

/// The document, as its sections.
pub struct Spec {
    preamble: Vec<Line>,
    sections: Vec<Section>,
    /// Where each heading is, by the id that GitHub gives it in the document.
    anchors: HashMap<String, Target>,
}

struct Section {
    number: usize,
    title: String,
    slug: String,
    body: Vec<Line>,
    headings: Vec<Heading>,
    labels: Vec<Label>,
}

struct Heading {
    level: usize,
    text: String,
    anchor: String,
}

/// The bold words that a paragraph starts with, `**Logical:**`, which a
/// reference can name as it names a heading.
struct Label {
    text: String,
    /// Its line in the section.
    line: usize,
}

/// A place in the section at `section` of a document's, and the page itself
/// when `anchor` is empty.
struct Target {
    section: usize,
    anchor: String,
}

/// What the references of pages came to.
#[derive(Default)]
pub struct Found {
    /// Those that name nothing.
    pub unresolved: Vec<String>,
    /// The ids of the labels that one names, each by its section and its
    /// line. A page has no id for the others.
    labels: HashMap<(usize, usize), String>,
}

/// A section reference after its `§`.
struct Reference<'t> {
    number: usize,
    /// `38.1`
    subsection: Option<&'t str>,
    /// How long it is without the heading that it names.
    plain: usize,
    /// How long it is.
    len: usize,
    name: Option<&'t str>,
}

fn digits(text: &str) -> usize {
    text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len()
}

impl<'t> Reference<'t> {
    fn at_start(text: &'t str) -> Option<Reference<'t>> {
        let mut plain = digits(text);
        let number = text[..plain].parse().ok()?;
        let below = text[plain..].strip_prefix('.').map_or(0, digits);
        if below > 0 {
            plain += 1 + below;
        }
        let rest = &text[plain..];
        let named = [", ", "'s ", " "].iter().find_map(|x| {
            let named = rest.strip_prefix(x)?;
            let mark = named.chars().next().filter(|x| matches!(x, '*' | '"'))?;
            let end = named[1..].find(mark).filter(|&x| x > 0)?;
            Some((&named[1..=end], x.len() + end + 2))
        });
        Some(Reference {
            number,
            subsection: (below > 0).then_some(&text[..plain]),
            plain,
            len: plain + named.map_or(0, |x| x.1),
            name: named.map(|x| x.0.trim_matches(['*', '"'])),
        })
    }
}

/// `## 4. Types` as its number and its title.
fn section_heading(line: &str) -> Option<(usize, &str)> {
    let (level, text) = heading(line)?;
    numbered(text).filter(|_| level == 2)
}

/// The label that `line` starts with.
fn label(line: &str) -> Option<&str> {
    let text = line.strip_prefix("> ").unwrap_or(line);
    let (text, _) = text.strip_prefix("**")?.split_once('*')?;
    let end = &line[line.find(text)? + text.len()..];
    let label = text.strip_suffix(['.', ':']).unwrap_or(text);
    (end.starts_with("**") && !label.is_empty()).then_some(label)
}

/// Whether `name` is the text of `heading`, with or without its `38.1 `.
fn is_named(name: &str, heading: &str) -> bool {
    let name = plain_slug(name);
    let is = |x: &str| name == plain_slug(x);
    is(heading) || {
        let (number, title) = heading.split_once(' ').unwrap_or_default();
        let parts = number.split_once('.');
        let is_number = |x: &str| !x.is_empty() && digits(x) == x.len();
        parts.is_some_and(|x| is_number(x.0) && is_number(x.1)) && is(title)
    }
}

impl Section {
    fn label(&self) -> String {
        format!("{}. {}", self.number, heading_text(&self.title))
    }

    /// Its line in the index: the first sentence before its first subheading,
    /// or the names of its first ones.
    fn summary(&self) -> String {
        let first = first_paragraph(&self.body);
        if !first.is_empty() {
            return first_sentence(&first);
        }
        let names = self.headings.iter().filter(|x| x.level == 3);
        let names: Vec<&str> = names.take(4).map(|x| &x.text[..]).collect();
        names.join(", ") + "."
    }
}

impl Spec {
    pub fn read(path: &Path) -> Result<Spec, String> {
        let mut out = Spec {
            preamble: Vec::new(),
            sections: Vec::new(),
            anchors: HashMap::new(),
        };
        let (mut ids, mut own_ids) = (Slugs::default(), Slugs::default());
        for line in lines(&read(path)?) {
            let is_prose = !line.is_code;
            if let Some((number, title)) = section_heading(&line.text).filter(|_| is_prose) {
                let slug = page_slug(title);
                if let Some(had) = out.sections.iter().find(|x| x.slug == slug) {
                    let had = had.number;
                    return Err(format!("§{had} and §{number} would both be spec/{slug}.md"));
                }
                if out.at(number).is_some() {
                    return Err(format!("two sections are numbered {number}"));
                }
                let target = Target {
                    section: out.sections.len(),
                    anchor: String::new(),
                };
                let id = ids.add(&heading_text(&format!("{number}. {title}")));
                out.anchors.insert(id, target);
                out.sections.push(Section {
                    number,
                    title: title.trim().to_string(),
                    slug,
                    body: Vec::new(),
                    headings: Vec::new(),
                    labels: Vec::new(),
                });
                own_ids = Slugs::default();
                continue;
            }
            let at = out.sections.len();
            let section = out.sections.last_mut();
            if let Some((level, text)) = heading(&line.text).filter(|_| is_prose) {
                let text = heading_text(text);
                let id = ids.add(&text);
                match section {
                    Some(section) => {
                        let anchor = own_ids.add(&text);
                        let target = Target {
                            section: at - 1,
                            anchor: anchor.clone(),
                        };
                        out.anchors.insert(id, target);
                        section.headings.push(Heading {
                            level,
                            text,
                            anchor,
                        });
                        section.body.push(line);
                    }
                    None if level > 1 => out.preamble.push(line),
                    // The title of the document.
                    None => {}
                }
                continue;
            }
            let Some(section) = section else {
                out.preamble.push(line);
                continue;
            };
            if let Some(text) = label(&line.text).filter(|_| is_prose) {
                section.labels.push(Label {
                    text: text.to_string(),
                    line: section.body.len(),
                });
            }
            section.body.push(line);
        }
        if out.sections.is_empty() {
            let path = path.display();
            return Err(format!("{path} holds no `## N. Title` sections"));
        }
        Ok(out)
    }

    /// Where the section numbered `number` is of the document's.
    fn at(&self, number: usize) -> Option<usize> {
        self.sections.iter().position(|x| x.number == number)
    }

    fn link(&self, to: &Target, from: Option<usize>) -> String {
        let slug = &self.sections[to.section].slug;
        link(SPEC, slug, &to.anchor, from == Some(to.section))
    }

    /// The link to the heading that GitHub gives the id `anchor`.
    pub fn link_to_anchor(&self, anchor: &str, from: Option<usize>) -> Option<String> {
        Some(self.link(self.anchors.get(anchor)?, from))
    }

    /// The reference that starts `text`, which follows a `§`, on the page of
    /// the section at `from`: how long it is, and its link. One to a heading
    /// that its section does not have links to the section.
    pub fn reference(
        &self,
        text: &str,
        from: Option<usize>,
        found: &mut Found,
    ) -> Option<(usize, String)> {
        let of = Reference::at_start(text)?;
        let whole = &text[..of.len];
        let Some(section) = self.at(of.number) else {
            let why = format!("§{whole} (no such section)");
            found.unresolved.push(why);
            return None;
        };
        let (mut anchor, mut len) = (String::new(), of.len);
        if let Some(number) = of.subsection {
            let start = format!("{number} ");
            let headings = &self.sections[section].headings;
            match headings.iter().find(|x| x.text.starts_with(&start)) {
                Some(x) => anchor = x.anchor.clone(),
                None => found.unresolved.push(format!("§{number}")),
            }
        }
        if let Some(name) = of.name {
            match self.named(section, name, found) {
                Some(x) if of.subsection.is_none() => anchor = x,
                Some(_) => {}
                None => {
                    found.unresolved.push(format!("§{whole}"));
                    len = of.plain;
                }
            }
        }
        Some((len, self.link(&Target { section, anchor }, from)))
    }

    /// The anchor of what `name` names in the section at `at`: a heading with
    /// that text, one that starts with it before a colon or a dash, a label,
    /// or a heading that starts with its words.
    fn named(&self, at: usize, name: &str, found: &mut Found) -> Option<String> {
        let section = &self.sections[at];
        let own = [(&section.title[..], "")];
        let headings = section
            .headings
            .iter()
            .map(|x| (&x.text[..], &x.anchor[..]));
        let all: Vec<(&str, &str)> = own.into_iter().chain(headings).collect();
        let lead = |x: &str| {
            let cut = x.split_once(": ").or_else(|| x.split_once(" — "));
            cut.is_some_and(|x| is_named(name, x.0))
        };
        let exact = all.iter().find(|x| is_named(name, x.0));
        if let Some(x) = exact.or_else(|| all.iter().find(|x| lead(x.0))) {
            return Some(x.1.to_string());
        }
        if let Some(label) = section.labels.iter().find(|x| is_named(name, &x.text)) {
            if let Some(had) = found.labels.get(&(at, label.line)) {
                return Some(had.clone());
            }
            let mut taken: HashSet<&str> = all.iter().map(|x| x.1).collect();
            let of_section = found.labels.iter().filter(|x| x.0 .0 == at);
            taken.extend(of_section.map(|x| &x.1[..]));
            let base = plain_slug(&label.text);
            let mut again = (1..).map(|n| format!("{base}-{n}"));
            let mut id = base.clone();
            while taken.contains(&id[..]) {
                id = again.next()?;
            }
            found.labels.insert((at, label.line), id.clone());
            return Some(id);
        }
        let start = plain_slug(name) + "-";
        let starts = all.iter().find(|x| plain_slug(x.0).starts_with(&start));
        starts.map(|x| x.1.to_string())
    }

    /// The link to `target`, of a link that the document has, when it is
    /// another on the page of the section at `from`.
    fn target(&self, target: &str, from: Option<usize>, found: &mut Found) -> Option<String> {
        if is_elsewhere(target) {
            return None;
        }
        let (file, anchor) = target.split_once('#').unwrap_or((target, ""));
        if !matches!(file, "" | "spec.md") {
            return Some(in_repository(target));
        }
        if anchor.is_empty() {
            return Some(SPEC.to_string());
        }
        let link = self.link_to_anchor(anchor, from);
        if link.is_none() {
            found.unresolved.push(target.to_string());
        }
        link
    }

    fn prose(&self, line: &str, from: Option<usize>, found: &mut Found) -> String {
        let line = with_targets(line, &mut |x| self.target(x, from, found));
        with_references(&line, &mut |_, x| self.reference(x, from, found))
    }

    /// The section at `at` as its page has it. A reference on any page can
    /// give a label an id, so each page is rendered twice.
    fn body(&self, at: usize, found: &mut Found) -> String {
        rendered(&self.sections[at].body, &mut |line, text| {
            let text = self.prose(text, Some(at), found);
            let Some(id) = found.labels.get(&(at, line)) else {
                return text;
            };
            let (quote, text) = match text.strip_prefix("> ") {
                Some(text) => ("> ", text),
                None => ("", &text[..]),
            };
            format!("{quote}<a id=\"{id}\"></a>{text}")
        })
    }
}

/// The section's files, from the document at `path`.
pub fn pages(path: &Path) -> Made {
    let spec = Spec::read(path)?;
    let mut found = Found::default();
    for at in 0..spec.sections.len() {
        spec.body(at, &mut found);
    }
    found.unresolved.clear();
    let made = made_from("spec.md", "spec", "spec.md", "spec");
    let mut out = Files::new();
    let mut links = vec![("Overview".to_string(), SPEC.to_string())];
    let mut index = index_front(
        "Specification",
        "The Nomi language specification: what the language does, section by section.",
        &made,
    );
    index += &rendered(&spec.preamble, &mut |_, x| spec.prose(x, None, &mut found));
    index += &format!(
        "\nThese pages are generated from [`docs/spec.md`]({}) in the repository.\n\n\
         | § | Section | What it covers |\n|---|---|---|\n",
        in_repository("spec.md")
    );
    for (at, section) in spec.sections.iter().enumerate() {
        let summary = section.summary();
        let description = plain_text(&without_links(&summary));
        let page = front(&section.label(), &description, &made) + &spec.body(at, &mut found);
        out.insert(format!("{}.md", section.slug), page);
        let link = link(SPEC, &section.slug, "", false);
        let summary = cell(&spec.prose(&summary, None, &mut found));
        let title = heading_text(&section.title);
        index += &format!("| {} | [{title}]({link}) | {summary} |\n", section.number);
        links.push((section.label(), link));
    }
    out.insert("index.md".to_string(), index);
    out.insert(SIDEBAR.to_string(), sidebar(&links));
    Ok((out, found.unresolved))
}
