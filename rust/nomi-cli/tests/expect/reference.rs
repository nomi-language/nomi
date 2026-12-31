//! The records of the pages of std's reference, each of which lists the page's
//! editors: the examples of its functions, which the site runs as a reader
//! comes to them. Each is run as the site runs it, as a test of the module
//! ([`nomi_web::reference`]), but over this machine's files, sockets and
//! compiler, which the site's module does not have all of.
//!
//! An editor's line says that it ran and what it is called: the heading that it
//! is below, with what its function implements, and `#2` for the second there.
//! One that reaches what a browser does not have is code with no editor on the
//! page. It runs here, and its line says what the browser lacks.
//!
//! No editor fails: a page with one that does has no record.

use std::collections::HashMap;

use nomi_compile::command::on_its_own_stack;
use nomi_docgen::{of_std, reference};
use nomi_host::{Display, FileSystem};
use nomi_vm::{run_unit, Clock, Unit};
use nomi_web::reference::{loaded, TEST};
use nomi_web::run::Made;
use nomi_web::screen::TICKS;

use crate::records::Record;
use crate::tour::{ended, lowered};
use crate::{Source, Sources};

/// The editors of the page of a module.
pub struct Page {
    module: String,
    editors: Vec<Editor>,
}

struct Editor {
    label: String,
    body: String,
    /// What the browser lacks for it, or "" for one that the page runs.
    lacks: String,
}

impl Page {
    /// The label and the text of each editor that the page runs.
    pub fn live(&self) -> impl Iterator<Item = (&str, &str)> {
        let live = self.editors.iter().filter(|x| x.lacks.is_empty());
        live.map(|x| (&x.label[..], &x.body[..]))
    }
}

/// Each page of the reference that has an editor, by its module's name.
pub fn pages() -> Result<Sources, String> {
    nomi_compile::compiler::register();
    let pages = on_its_own_stack(|| of_std(reference::pages));
    let pages = pages.map_err(|why| why.to_string())??;
    let mut out = Sources::new();
    for (name, text) in pages {
        let module = name.trim_end_matches(".md").to_string();
        let editors = editors(&module, &text);
        if !editors.is_empty() {
            out.insert(module.clone(), Source::Page(Page { module, editors }));
        }
    }
    Ok(out)
}

/// The editors that the text of a page has.
fn editors(module: &str, page: &str) -> Vec<Editor> {
    let opening = format!("<pre data-nomi-stdlib-module=\"{module}\"");
    let mut seen = HashMap::<String, usize>::new();
    let editor = |(at, _)| {
        let (head, code) = page[at..].split_once("<code class=\"")?;
        let (code, _) = code.split_once("\">")?.1.split_once("</code></pre>")?;
        let lacks = head.split_once("data-nomi-browser-lacks=\"");
        let lacks = lacks.and_then(|x| x.1.split_once('"'));
        let mut label = heading(&page[..at]);
        let count = seen.entry(label.clone()).or_default();
        *count += 1;
        if *count > 1 {
            label += &format!(" #{count}");
        }
        Some(Editor {
            label,
            body: shown(code),
            lacks: lacks.map_or(String::new(), |x| x.0.to_string()),
        })
    };
    page.match_indices(&opening).filter_map(editor).collect()
}

/// The last heading of `page`, with the block that its function is in, which
/// tells the several that implement one interface apart.
fn heading(page: &str) -> String {
    let of = |line: &str| {
        let text = line
            .strip_prefix("### ")
            .or_else(|| line.strip_prefix("## "));
        text.map(shown)
    };
    let mut below = "";
    for line in page.lines().rev() {
        if let Some(heading) = of(line) {
            let block = below.strip_prefix("<p class=\"nomi-ref-context\">");
            return match block {
                Some(block) => format!("{heading} ({})", shown(block)),
                None => heading,
            };
        }
        if !line.trim().is_empty() {
            below = line;
        }
    }
    String::new()
}

/// What a browser shows of `html`.
fn shown(html: &str) -> String {
    let mut parts = html.split('<');
    let first = parts.next().unwrap_or_default();
    let rest = parts.filter_map(|x| Some(x.split_once('>')?.1));
    let text: String = std::iter::once(first).chain(rest).collect();
    let marks = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ];
    marks.iter().fold(text, |x, (from, to)| x.replace(from, to))
}

/// The record of a page.
pub fn run(page: &Page) -> Result<Record, String> {
    let mut lines = Vec::new();
    let mut wrong = Vec::new();
    for editor in &page.editors {
        let ran = on_its_own_stack(|| run_editor(&page.module, &editor.body));
        if let Err(why) = ran.unwrap_or_else(|why| Err(why.to_string())) {
            wrong.push(format!("{}: {why}", editor.label));
        }
        lines.push(match &editor.lacks[..] {
            "" => format!("ok {}", editor.label),
            lacks => format!("ok {} [not run in the browser: {lacks}]", editor.label),
        });
    }
    match wrong.is_empty() {
        true => Record::new(0, lines.len(), lines.join("\n").as_bytes(), b""),
        false => Err(wrong.join("\n")),
    }
}

fn run_editor(module: &str, body: &str) -> Result<(), String> {
    let made = loaded(module, body, "").and_then(|x| Made::of(x, "".as_ref()));
    let made = made.map_err(|why| why.lines())?;
    lowered(&made)?;
    let unit = Unit {
        program: made.program,
        main: false,
        label: String::new(),
        files: FileSystem::disk(None),
        display: Some(Display::idle(TICKS)),
        stopper: Default::default(),
    };
    let only = Some(vec![TEST.to_string()]);
    let ran = run_unit(&unit, only, None, u64::MAX, Clock::Real);
    let ran = ran.map_err(|x| ended(&x.outcome))?;
    match &ran.cases[..] {
        [case] => match (&case.blocked, &case.failure) {
            (None, None) => Ok(()),
            (Some(why), _) => Err(format!("it cannot be run: {why:?}")),
            (None, Some(why)) => Err(format!("it fails: {why:?}")),
        },
        all => Err(format!("it is {} tests", all.len())),
    }
}
