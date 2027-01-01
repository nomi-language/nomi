//! The walk alone, over images.

use nomi_effects::*;
use nomi_image::{decode, FuncId, Image};

use crate::sources::Answer;
use crate::{json, read, sources};

/// The images of nomi-image's `tests/roundtrip.rs`, and what is said of each in
/// `cases/walks.txt`.
#[test]
fn the_walks_are_those_of_the_cases() {
    let mut walks = sources::cases("walks.txt");
    let images = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../nomi-image/tests/cases/images.txt"
    );
    let images = sources::texts(&read(images.into()));
    let mut differ = Vec::new();
    for walk in &mut walks {
        let image = images.iter().find(|x| x.name == walk.name);
        let Some(Answer::Text(digits)) = image.map(|x| &x.answers["image"]) else {
            panic!("no image {}", walk.name);
        };
        let digits = std::str::from_utf8(digits).unwrap();
        let octet = |at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap();
        let octets: Vec<u8> = (0..digits.len()).step_by(2).map(octet).collect();
        let ours = answer(&decode(&octets).unwrap_or_else(|x| panic!("{}: {x}", walk.name)));
        let ours = ours.join("\n").into_bytes();
        let wanted = &walk.answers["rows"];
        if !wanted.is(&ours) {
            wanted.show(walk, "rows", &ours);
            differ.push(walk.name.clone());
            let ours = Answer::Text(ours);
            walk.answers.insert("rows".to_string(), ours);
        }
    }
    if json::is_writing() {
        std::fs::write(
            json::committed("walks.txt"),
            sources::written(&walks, &["rows"]),
        )
        .unwrap();
        return;
    }
    println!("{} images, {} differ", walks.len(), differ.len());
    assert!(differ.is_empty(), "{differ:?} differ");
}

/// What the walk finds, a line for each function that is reached, for each
/// refusal and for each call with an effect.
fn answer(image: &Image) -> Vec<String> {
    let (mut funcs, boots) = test_roots(image, &|_| true);
    let (main, _) = main_roots(image);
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
    let mut rows = Vec::new();
    let mut row = |parts: &[&str]| {
        let parts: Vec<_> = parts
            .iter()
            .map(|x| x.replace(['\t', '\n', '\r'], " "))
            .collect();
        rows.push(parts.join("\t"));
    };
    let name = |x: FuncId| format!("{} {}", at(&walk.declared(x)), walk.name(x));
    for &func in walk.functions() {
        let (edge, parent) = walk.arrival(func).unwrap();
        let parent = parent.map_or("-".to_string(), name);
        row(&["reached", &name(func), edge.name(), &parent]);
        if walk.is_std(func) {
            continue;
        }
        let found = Evaluation::of(image, &[func]);
        let is_whole = !found
            .effects
            .iter()
            .any(|x| x.contains(" cannot run here ("));
        if let Some(why) = found.refusal().filter(|_| is_whole) {
            row(&["refusal", &name(func), &why]);
        }
        for (why, calls) in [("effect", &found.effects), ("unbounded", &found.unbounded)] {
            for call in calls.iter().filter(|x| !x.contains(" cannot run here (")) {
                row(&["eval", &name(func), why, call]);
            }
        }
    }
    let found = Calls::new(walk);
    for x in &found.calls {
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
