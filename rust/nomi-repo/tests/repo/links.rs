//! A link of a guide's to a file of the repository leads to one.

use std::path::Path;

use nomi_docgen::markdown::{lines, with_targets};

use crate::files::{none, read, root, tracked};

#[test]
fn a_link_to_a_file_leads_to_one() {
    let files = tracked(&[
        "AGENTS.md",
        "CONTRIBUTING.md",
        "README.md",
        "docs/*.md",
        "editors/*.md",
        "tour/README.md",
        "tree-sitter-nomi/README.md",
    ]);
    assert!(files.len() > 5, "git lists {} guides", files.len());
    let mut problems = Vec::new();
    let mut count = 0;
    for name in &files {
        let dir = root().join(Path::new(name).parent().unwrap());
        for (line, at) in lines(&read(name)).iter().zip(1..) {
            if line.is_code {
                continue;
            }
            with_targets(&line.text, &mut |target| {
                let path = target.split('#').next().unwrap_or_default();
                let is_elsewhere = path.contains("://") || path.starts_with("mailto:");
                if path.is_empty() || path.starts_with('/') || is_elsewhere {
                    return None;
                }
                count += 1;
                if !dir.join(path).exists() {
                    problems.push(format!(
                        "{name}:{at}: a link to {target}, which is not there"
                    ));
                }
                None
            });
        }
    }
    println!("{count} links of {} guides", files.len());
    assert!(count > 100, "{count} links");
    none(&problems);
}
