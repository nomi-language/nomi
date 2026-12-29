//! The walk alone: Go's and this one over the same images.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use nomi_effects::*;
use nomi_image::{decode, FuncId, Image};

use crate::{directory, read};

#[test]
fn crossings_are_go_s() {
    let Some(dir) = directory("NOMI_EFFECTS_EXPORT") else {
        return;
    };
    let committed = concat!(env!("CARGO_MANIFEST_DIR"), "/src/crossings.txt");
    let go = read(dir.join("crossings.txt"));
    if std::env::var_os("NOMI_EFFECTS_UPDATE").is_some() {
        std::fs::write(committed, &go).unwrap();
    }
    assert!(!go.is_empty());
    assert!(
        go == read(committed.into()),
        "{committed} is not the export's; NOMI_EFFECTS_UPDATE=1 writes it"
    );
}

#[test]
fn walks_are_go_s() {
    let (Some(dir), Some(images)) = (directory("NOMI_EFFECTS_EXPORT"), directory("NOMI_IMAGES"))
    else {
        return;
    };
    let text = read(dir.join("images.txt"));
    let text = format!(
        "
{text}"
    );
    let of: Vec<_> = text
        .split(
            "
= ",
        )
        .filter(|x| !x.is_empty())
        .collect();
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    let rows = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |x| x.get());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(one) = of.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (name, go) = one.split_once('\n').unwrap();
                    let go: Vec<_> = go.lines().collect();
                    rows.fetch_add(go.len(), Ordering::Relaxed);
                    if let Some(first) = differs(&images.join(name), &go) {
                        failed.lock().unwrap().push(format!("{name}\n{first}"));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    println!(
        "{} images, {} rows, {} images differ",
        of.len(),
        rows.into_inner(),
        failed.len()
    );
    assert!(!of.is_empty());
    let shown = failed.iter().take(10).cloned().collect::<Vec<_>>();
    assert!(
        failed.is_empty(),
        "{} differ\n{}",
        failed.len(),
        shown.join("\n")
    );
}

/// The first rows that only one of the two has.
fn differs(path: &Path, go: &[&str]) -> Option<String> {
    let image = match decode(&std::fs::read(path).unwrap()) {
        Ok(x) => x,
        Err(x) => return Some(x.to_string()),
    };
    let ours = answer(&image);
    let only = |a: &[String], b: &[String], who: &str| {
        let mut b = b.iter().peekable();
        let mut out = Vec::new();
        for x in a {
            while b.next_if(|y| *y < x).is_some() {}
            if b.next_if(|y| *y == x).is_none() {
                out.push(format!("  {who}: {x}"));
            }
        }
        out.truncate(3);
        out
    };
    let go: Vec<_> = go.iter().map(|x| x.to_string()).collect();
    let found = [only(&go, &ours, "go  "), only(&ours, &go, "rust")].concat();
    (!found.is_empty()).then(|| found.join("\n"))
}

/// The rows that Go's `exportWalk` writes.
fn answer(image: &Image) -> Vec<String> {
    let (mut funcs, mut boots) = test_roots(image);
    let (main, boot) = main_roots(image);
    boots.splice(0..0, boot);
    funcs.extend(main);
    funcs.extend(image.exports.iter().map(|x| x.func));
    let roots = Roots {
        funcs: &funcs,
        kind: Edge::Root,
        boots: &boots,
        late: &[],
    };
    let walk = Walk::new(image, roots);
    let at = |x: &Place| format!("{}:{}:{}", x.file, x.line, x.col);
    let name = |x: FuncId| format!("{} {}", at(&walk.declared(x)), walk.name(x));
    let mut rows = Vec::new();
    let mut row = |parts: &[&str]| {
        let parts: Vec<_> = parts
            .iter()
            .map(|x| x.replace(['\t', '\n', '\r'], " "))
            .collect();
        rows.push(parts.join("\t"));
    };
    for &func in walk.functions() {
        let (edge, parent) = walk.arrival(func).unwrap();
        let parent = parent.map_or("-".to_string(), name);
        row(&["reached", &name(func), edge.name(), &parent]);
        if walk.is_std(func) {
            continue;
        }
        let found = Evaluation::of(image, &[func]);
        for (why, calls) in [("effect", &found.effects), ("unbounded", &found.unbounded)] {
            for call in calls.iter().filter(|x| !x.contains(" cannot run here (")) {
                row(&["eval", &name(func), why, call]);
            }
        }
    }
    for x in Calls::new(&walk).calls {
        let reach = reach_text(&x.chain, x.edge, &x.callee);
        let unlisted = x.unlisted.to_string();
        let edge = x.edge.name();
        row(&[
            "call",
            &at(&x.at),
            &x.std,
            &x.crossing,
            &x.callee,
            edge,
            &unlisted,
            &reach,
        ]);
    }
    rows.sort();
    rows
}
