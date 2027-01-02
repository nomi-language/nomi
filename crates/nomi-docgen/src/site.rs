//! Where the generated sections are on the site, and what their pages share.

use std::path::Path;

use nomi_compile::command::files::refusal;
use nomi_project::clean_path;

use crate::markdown::quoted;
use crate::Files;

/// The files of a section, and each of its references that names nothing.
pub type Made = Result<(Files, Vec<String>), String>;

/// Where each section is on the site.
pub const SPEC: &str = "/spec/";
pub const WRITING: &str = "/writing/";
pub const TOOLING: &str = "/tooling/";
pub const STD: &str = "/std/";

/// Where a file of the repository is.
pub const REPOSITORY: &str = "https://github.com/nomi-language/nomi/blob/main/";

/// The file that has the links of a section's sidebar, which
/// `tour/astro.config.mjs` reads.
pub const SIDEBAR: &str = "_sidebar.json";

pub fn read(path: &Path) -> Result<String, String> {
    let text = std::fs::read(path).map_err(|x| refusal("open", path, &x))?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The link to `anchor` of the page `slug` of `section`, or to the page when
/// that is empty.
pub fn link(section: &str, slug: &str, anchor: &str, is_own_page: bool) -> String {
    match (anchor.is_empty(), is_own_page) {
        (false, true) => format!("#{anchor}"),
        (false, false) => format!("{section}{slug}/#{anchor}"),
        (true, _) => format!("{section}{slug}/"),
    }
}

/// Whether the target of a link is of the site or of another one, and so is
/// no file of the repository.
pub fn is_elsewhere(target: &str) -> bool {
    target.contains("://") || target.starts_with('/') || target.starts_with("mailto:")
}

/// The link to the file at `target`, a path from `docs/`.
pub fn in_repository(target: &str) -> String {
    let path = clean_path(&format!("docs/{target}"));
    format!("{REPOSITORY}{path}")
}

/// What a page starts with.
pub fn front(title: &str, description: &str, made: &str) -> String {
    let description = match description.is_empty() {
        true => String::new(),
        false => format!("description: {}\n", quoted(description)),
    };
    let title = quoted(title);
    format!("---\ntitle: {title}\n{description}---\n\n{made}\n\n")
}

/// What an index starts with. Its title is written as it is.
pub fn index_front(title: &str, description: &str, made: &str) -> String {
    let description = quoted(description);
    format!("---\ntitle: {title}\ndescription: {description}\n---\n\n{made}\n\n")
}

/// The comment that says what a page is made of.
pub fn made_from(file: &str, mode: &str, source: &str, dir: &str) -> String {
    format!(
        "<!-- Generated from docs/{file} by `nomi-docgen -{mode} docs/{source} \
         tour/src/content/docs/{dir}`. Do not edit. -->"
    )
}

/// The sidebar of a section, from the label and the link of each page.
pub fn sidebar(items: &[(String, String)]) -> String {
    let item = |(label, link): &(String, String)| {
        let (label, link) = (quoted(label), quoted(link));
        format!("\t{{\n\t\t\"label\": {label},\n\t\t\"link\": {link}\n\t}}")
    };
    let items: Vec<String> = items.iter().map(item).collect();
    format!("[\n{}\n]\n", items.join(",\n"))
}
