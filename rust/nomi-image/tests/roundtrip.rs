//! Decoding an image and encoding it again gives back its bytes.
//!
//! `cases/images.txt` holds images, each with its program, in the form of
//! nomi-syntax's `tests/sources`. `NOMI_CASES_WRITE=1` compiles the programs
//! again, for a new form of image. nomi-effects' `tests/effects` walks the same
//! images.

use std::collections::BTreeMap;

use nomi_check::arena::FileId;
use nomi_compile::{Refused, Setting};
use nomi_image::{decode, encode, split_image};

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/sources/mod.rs"]
mod sources;
use sources::Answer;

#[test]
fn every_image_round_trips() {
    let all = committed();
    assert!(!all.is_empty(), "no image");
    let failures: Vec<String> = all
        .iter()
        .filter_map(|(name, bytes)| Some(format!("{name}: {}", check(bytes).err()?)))
        .collect();
    println!("{} images checked, {} differ", all.len(), failures.len());
    assert!(
        failures.is_empty(),
        "{} of {} images do not round trip:\n{}",
        failures.len(),
        all.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

/// The committed images by their names, written first when that is asked for.
fn committed() -> Vec<(String, Vec<u8>)> {
    let mut all = sources::cases("images.txt");
    if json::is_writing() {
        for one in &mut all {
            let image = compiled(&one.name, std::str::from_utf8(&one.source).unwrap());
            let digits: String = image.iter().map(|x| format!("{x:02x}")).collect();
            let digits = Answer::Text(digits.into_bytes());
            one.answers.insert("image".to_string(), digits);
        }
        std::fs::write(
            json::committed("images.txt"),
            sources::written(&all, &["image"]),
        )
        .unwrap();
    }
    let octets = |x: &Answer| match x {
        Answer::Text(digits) => {
            let digits = std::str::from_utf8(digits).unwrap();
            let octet = |at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap();
            (0..digits.len()).step_by(2).map(octet).collect()
        }
        Answer::Digest(_) => unreachable!("a whole text"),
    };
    all.iter()
        .map(|x| (x.name.clone(), octets(&x.answers["image"])))
        .collect()
}

/// The image of the program `text`, whose one file is `name`.
fn compiled(name: &str, text: &str) -> Vec<u8> {
    let mut sources = nomi_compile::std::shared().clone();
    let main = sources.add("", "main", text).expect("it parses");
    sources.entry = Some(main);
    let names: BTreeMap<FileId, String> = BTreeMap::from([(main, name.to_string())]);
    let setting = Setting {
        names: &names,
        paths: &names,
        root: "",
        manifest: None,
    };
    let made = nomi_compile::compile(&sources, setting).unwrap_or_else(|why| match why {
        Refused::Checker(all) => panic!("{name}: {}", nomi_compile::lines(&all)),
        Refused::Builder(gap) => panic!("{name}: {}", gap.0),
    });
    made.bytes().unwrap()
}

fn check(bytes: &[u8]) -> Result<(), String> {
    let (code, _) = split_image(bytes).map_err(|e| e.to_string())?;
    let written = encode(&decode(bytes).map_err(|e| e.to_string())?);
    if written == code {
        return Ok(());
    }
    let at = code
        .iter()
        .zip(&written)
        .take_while(|(a, b)| a == b)
        .count();
    Err(format!(
        "differs from byte {at}; {} bytes read, {} written",
        code.len(),
        written.len()
    ))
}
