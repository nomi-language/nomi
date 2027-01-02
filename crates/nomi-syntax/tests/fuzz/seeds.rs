//! The programs that the repository has: its Nomi files, and the blocks of the
//! spec and of the tour.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

use super::{root, Files, Input};

/// The seeds, in the order of their names. A file of `tests/` comes with the
/// files beside it that it names, and with those that they name.
pub static ALL: LazyLock<Vec<Input>> = LazyLock::new(|| {
    let mut git = Command::new("git");
    git.arg("-C").arg(root());
    let list = git.args(["ls-files", "-z", "*.nomi", "*.md"]).output();
    let list = String::from_utf8(list.expect("git lists the files").stdout);
    let list = list.expect("names in UTF-8");
    let mut all = Vec::new();
    for name in list.split_terminator('\0') {
        let is_page = name.ends_with(".md");
        if is_page && name != "docs/spec.md" && !name.starts_with("tour/src/content/docs/") {
            continue;
        }
        // A file that is tracked and deleted is not there to read.
        let Ok(text) = std::fs::read_to_string(root().join(name)) else {
            continue;
        };
        if is_page {
            all.extend(blocks(&text).map(|(line, text)| Input {
                name: format!("{name}:L{line}"),
                text: text.into_bytes(),
            }));
        } else {
            all.push(Input {
                name: name.to_string(),
                text: with_siblings(name, text),
            });
        }
    }
    assert!(!all.is_empty(), "git lists no file");
    all
});

/// The text of each fence of a page whose language is `nomi` or `nomi-run`,
/// with the line that the fence is on.
fn blocks(page: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut lines = page.lines().zip(1..);
    std::iter::from_fn(move || {
        let (_, at) = lines.find(|(line, _)| {
            let info = line.strip_prefix("```").unwrap_or_default();
            matches!(info.split(' ').next(), Some("nomi" | "nomi-run"))
        })?;
        let body = lines.by_ref().take_while(|(line, _)| *line != "```");
        Some((at, body.map(|(line, _)| format!("{line}\n")).collect()))
    })
}

fn with_siblings(name: &str, text: String) -> Vec<u8> {
    let path = Path::new(name);
    let (Some(dir), Some(own)) = (path.parent(), path.file_name()) else {
        return text.into_bytes();
    };
    let own = own.to_string_lossy().into_owned();
    if !name.starts_with("tests/") {
        return text.into_bytes();
    }
    let beside = std::fs::read_dir(root().join(dir)).into_iter().flatten();
    let beside = beside.filter_map(|x| x.ok()?.file_name().into_string().ok());
    let mut beside: BTreeSet<String> = beside.filter(|x| x.ends_with(".nomi")).collect();
    beside.remove(&own);
    let mut files = vec![(own, text.into_bytes())];
    let mut at = 0;
    while at < files.len() {
        let text = String::from_utf8_lossy(&files[at].1).into_owned();
        let words: BTreeSet<&str> = text
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .collect();
        let named = |x: &String| words.contains(x.trim_end_matches(".nomi"));
        let (more, rest) = beside.into_iter().partition(named);
        beside = rest;
        let more: BTreeSet<String> = more;
        for name in more {
            if let Ok(text) = std::fs::read(root().join(dir).join(&name)) {
                files.push((name, text));
            }
        }
        at += 1;
    }
    match files.len() {
        1 => files.remove(0).1,
        _ => Files(files).text(),
    }
}
