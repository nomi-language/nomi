//! The groups of tabs of a guide. The source is Markdown that reads in order
//! on GitHub:
//!
//! ```text
//! <!-- tabs: os -->
//!
//! **macOS**
//!
//! ...
//!
//! **Windows**
//!
//! ...
//!
//! <!-- end tabs -->
//! ```
//!
//! A page has the HTML that the site shows as tabs, with a blank line around
//! each line of it, so that the Markdown inside renders.

use nomi_text::quote::quote;

use crate::markdown::{escaped, heading, Line};

const CLOSE: &str = "<!-- end tabs -->";

/// The key of the group that `text` opens.
fn opened(text: &str) -> Option<&str> {
    let key = text.strip_prefix("<!-- tabs: ")?.strip_suffix(" -->")?;
    let is_in = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '-');
    let is_key = key.starts_with(|c: char| c.is_ascii_lowercase()) && key.chars().all(is_in);
    is_key.then_some(key)
}

/// The label of the tab that `text` starts.
fn label(text: &str) -> Option<&str> {
    let label = text.strip_prefix("**")?.strip_suffix("**")?;
    (!label.is_empty() && !label.contains('*')).then_some(label.trim())
}

/// A group that no line has closed yet.
struct Group<'l> {
    /// Its first line.
    line: usize,
    key: &'l str,
    tabs: Vec<Tab<'l>>,
}

struct Tab<'l> {
    line: usize,
    label: &'l str,
    is_empty: bool,
}

#[derive(Default)]
struct Page(Vec<Line>);

impl Page {
    /// Ends what is before with one blank line.
    fn blank(&mut self) {
        let last = self.0.last();
        if last.is_some_and(|x| x.is_code || !x.text.is_empty()) {
            self.0.push(Line::default());
        }
    }

    fn html(&mut self, text: String) {
        self.blank();
        let is_code = false;
        self.0.extend([Line { text, is_code }, Line::default()]);
    }
}

/// `lines` with each group as HTML, or what is wrong with one. `file` is what
/// the lines are of.
pub fn expanded(file: &str, lines: &[Line]) -> Result<Vec<Line>, String> {
    let mut out = Page::default();
    let mut group: Option<Group> = None;
    let text_at = |x: usize| lines.get(x).map_or("", |x| x.text.trim());
    for (at, line) in lines.iter().enumerate() {
        let (n, text) = (at + 1, line.text.trim());
        let fail = |why: String| Err(format!("{file}:{n}: {why}"));
        let quoted = || quote(text.as_bytes());
        if !line.is_code {
            if text.starts_with("<!-- tabs") && opened(text).is_none() {
                return fail(format!(
                    "{} does not open a tab group; write `<!-- tabs: <key> -->`, the key in \
                     lowercase letters, digits and dashes",
                    quoted()
                ));
            }
            if text.starts_with("<!-- end tabs") && text != CLOSE {
                return fail(format!(
                    "{} does not close a tab group; write `{CLOSE}`",
                    quoted()
                ));
            }
        }
        let opens = opened(text).filter(|_| !line.is_code);
        let Some(of) = &mut group else {
            if let Some(key) = opens {
                out.html(format!("<div class=\"nomi-tabgroup\" data-tabs=\"{key}\">"));
                group = Some(Group {
                    line: n,
                    key,
                    tabs: Vec::new(),
                });
            } else if text == CLOSE && !line.is_code {
                return fail(format!("`{CLOSE}` closes no tab group"));
            } else if line.is_code || !text.is_empty() || at == 0 || text_at(at - 1) != CLOSE {
                // The HTML of a group ends with a blank line already.
                out.0.push(line.clone());
            }
            continue;
        };
        let start = of.line;
        if line.is_code {
            match of.tabs.last_mut() {
                Some(tab) => tab.is_empty = false,
                None => {
                    return fail(format!(
                        "the tab group opened on line {start} holds code before its first \
                         `**Label**` line"
                    ))
                }
            }
            out.0.push(line.clone());
            continue;
        }
        if opens.is_some() {
            return fail(format!(
                "a tab group opens inside the one opened on line {start}; close that one first \
                 with `{CLOSE}`"
            ));
        }
        let label = label(text);
        if let Some(label) = label {
            if of.tabs.iter().any(|x| x.label == label) {
                let label = quote(label.as_bytes());
                return fail(format!(
                    "the tab group opened on line {start} has two tabs labeled {label}"
                ));
            }
            let is_after = at > 0 && !text_at(at - 1).is_empty();
            if is_after || !text_at(at + 1).is_empty() {
                return fail(format!(
                    "tab label {text} must be a paragraph of its own, with a blank line before \
                     and after it"
                ));
            }
        }
        if text == CLOSE || label.is_some() {
            if let Some(tab) = of.tabs.last() {
                if tab.is_empty {
                    let (line, label) = (tab.line, quote(tab.label.as_bytes()));
                    return Err(format!(
                        "{file}:{line}: tab {label} holds nothing before line {n}"
                    ));
                }
                out.html("</div>".to_string());
            }
        }
        if text == CLOSE {
            let count = of.tabs.len();
            if count < 2 {
                return Err(format!(
                    "{file}:{start}: the tab group opened here holds {count} tab; a group holds \
                     two or more, each starting at a `**Label**` line"
                ));
            }
            out.html("</div>".to_string());
            group = None;
        } else if let Some(label) = label {
            let shown = escaped(label);
            out.html(format!(
                "<div class=\"nomi-tabpanel\" data-tab=\"{shown}\">"
            ));
            out.html(format!("<p class=\"nomi-tablabel\">{shown}</p>"));
            of.tabs.push(Tab {
                line: n,
                label,
                is_empty: true,
            });
        } else if heading(text).is_some() {
            return fail(format!(
                "heading {} is inside the tab group opened on line {start}; a tab holds no \
                 heading",
                quoted()
            ));
        } else if text.is_empty() {
            out.blank();
        } else if let Some(tab) = of.tabs.last_mut() {
            tab.is_empty = false;
            out.0.push(line.clone());
        } else {
            return fail(format!(
                "the tab group opened on line {start} holds {} before its first `**Label**` line",
                quoted()
            ));
        }
    }
    match group {
        Some(Group { line, key, .. }) => Err(format!(
            "{file}:{line}: the tab group opened here (key {key}) has no `{CLOSE}`"
        )),
        None => Ok(out.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::lines;

    fn of(text: &str) -> Result<String, String> {
        let out = expanded("a.md", &lines(text))?;
        let out: Vec<String> = out.into_iter().map(|x| x.text).collect();
        Ok(out.join("\n"))
    }

    #[test]
    fn a_group_is_html() {
        let text = "a\n<!-- tabs: os -->\n\n**A&B**\n\n```\nx\n```\n\n**C**\n\ny\n\n\
                    <!-- end tabs -->\n\nb";
        let expect = "a\n\n<div class=\"nomi-tabgroup\" data-tabs=\"os\">\n\n\
                      <div class=\"nomi-tabpanel\" data-tab=\"A&amp;B\">\n\n\
                      <p class=\"nomi-tablabel\">A&amp;B</p>\n\n```\nx\n```\n\n</div>\n\n\
                      <div class=\"nomi-tabpanel\" data-tab=\"C\">\n\n\
                      <p class=\"nomi-tablabel\">C</p>\n\ny\n\n</div>\n\n</div>\n\nb";
        assert_eq!(of(text).as_deref(), Ok(expect));
    }

    #[test]
    fn what_is_wrong_with_a_group() {
        let open = "<!-- tabs: os -->\n\n";
        let cases = [
            (
                "<!-- tabs: OS -->",
                "a.md:1: \"<!-- tabs: OS -->\" does not open",
            ),
            (
                "<!-- end tabs -->",
                "a.md:1: `<!-- end tabs -->` closes no tab group",
            ),
            (open, "a.md:1: the tab group opened here (key os) has no"),
            (
                "**A**\n\n**B**",
                "a.md:3: tab \"A\" holds nothing before line 5",
            ),
            ("**A**\nx", "a.md:3: tab label **A** must be a paragraph"),
            (
                "**A**\n\nx\n\n**A**",
                "a.md:7: the tab group opened on line 1 has two",
            ),
            (
                "**A**\n\nx\n\n<!-- end tabs -->",
                "a.md:1: the tab group opened here holds 1",
            ),
            ("# x", "a.md:3: heading \"# x\" is inside"),
            (
                "x",
                "a.md:3: the tab group opened on line 1 holds \"x\" before",
            ),
        ];
        for (text, expect) in cases {
            let text = match text.starts_with('<') {
                true => text.to_string(),
                false => format!("{open}{text}"),
            };
            let why = of(&text).err().unwrap_or_default();
            assert!(why.starts_with(expect), "{why}");
        }
    }
}
