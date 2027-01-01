//! Holds every collation type to ICU's collator of the same release of CLDR,
//! under four settings, pair by pair over strings of the characters that its
//! rules name and Latin letters, and the root order over strings of every
//! script. This is how a new release checks what compiles the rules.
//!
//! It compares when `NOMI_ICU_ORACLE` names a build of `icuoracle.c`, which
//! links macOS's libicucore (ICU 78, CLDR 48).
//!
//! Three differences are left out, in each of which Nomi follows UTS #10 and
//! CLDR's conformance files. ICU4C's root orders Han by radical and stroke, and
//! Nomi's by code point. ICU orders a string whose marks are not in canonical
//! order apart from its NFD in some tailorings (Turkish `â̧`). After punctuation
//! that is shifted, ICU keeps some marks that UTS #10 makes ignorable there:
//! U+0901, U+0A01 and U+0A70.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use nomi_cldr::Rules;
use nomi_locale::{collator_compare_raw, collator_new_raw, Data};
use nomi_text::codepoint::{
    is_decimal_digit, is_letter, is_mark, is_number, is_punctuation, is_symbol,
};
use nomi_text::normalize::{normalize, Form};

const LATIN: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ\
                     áàâäãåæçéèêëíìîïñóòôöõøœúùûüýÿßðþ0123456789 -'.,_";

/// ICU's attributes and values, and the strength, numeric, first case and
/// shifted punctuation that say the same of a `Collator`.
const SETTINGS: [(&str, i64, bool, i64, bool); 4] = [
    ("", 0, false, 0, false),
    ("1 20 5 3", 4, false, 0, true),
    ("2 25", 0, false, 2, false),
    ("5 15 7 17", 5, true, 0, false),
];

/// Numbers in no order that anything depends on (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    /// A string of at most `most` characters.
    fn text(&mut self, of: &[char], most: usize) -> String {
        let count = 1 + self.below(most);
        (0..count).map(|_| of[self.below(of.len())]).collect()
    }
}

/// A line of `<`, `=` and `>` for each word against every word, or `None` when
/// ICU has no data for the locale.
fn icu(oracle: &str, locale: &str, attributes: &str, words: &[String]) -> Option<Vec<Vec<u8>>> {
    let mut command = Command::new(oracle);
    let command = command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = command.stderr(Stdio::piped()).spawn().expect(oracle);
    let input = format!("{locale}\n{attributes}\n{}\n", words.join("\n"));
    let mut stdin = child.stdin.take().expect("a pipe");
    stdin.write_all(input.as_bytes()).expect("a write");
    drop(stdin);
    let out = child.wait_with_output().expect("an output");
    let says = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{locale}: {says}");
    if says.contains("status -127") && locale != "und" {
        return None;
    }
    let lines = out.stdout.split(|byte| *byte == b'\n').map(<[u8]>::to_vec);
    Some(lines.collect())
}

/// Whether the marks of a string are in canonical order as they are.
fn is_in_order(text: &str) -> bool {
    let each = text.chars().map(|c| normalize(&c.to_string(), Form::Nfd));
    each.collect::<String>() == normalize(text, Form::Nfd)
}

/// Compares every pair of the words, adding those that differ to `differ`, and
/// answers how many pairs there were.
fn compare(
    data: &Data,
    spec: &str,
    words: &[String],
    signs: &[Vec<u8>],
    differ: &mut Vec<String>,
) -> usize {
    let is_shifted = spec.ends_with("true");
    let is_same = |word: &String| {
        is_in_order(word) && !(is_shifted && word.contains(['\u{901}', '\u{a01}', '\u{a70}']))
    };
    let same: Vec<bool> = words.iter().map(is_same).collect();
    let mut count = 0;
    for (i, a) in words.iter().enumerate().filter(|(i, _)| same[*i]) {
        for (j, b) in words.iter().enumerate().filter(|(j, _)| same[*j]) {
            let sign = match collator_compare_raw(data, spec, a, b) {
                -1 => b'<',
                0 => b'=',
                _ => b'>',
            };
            count += 1;
            if sign != signs[i][j] {
                let [sign, icu] = [sign, signs[i][j]].map(char::from);
                differ.push(format!("{spec}: {a:?} {sign} {b:?}, and {icu} for ICU"));
            }
        }
    }
    count
}

/// Han, or what the root has the elements of Han for.
fn is_like_han(c: char) -> bool {
    matches!(
        u32::from(c),
        0x2e80..=0x2fdf | 0x3005..=0x3007 | 0x3021..=0x3029 | 0x3038..=0x303b | 0x3190..=0x9fff
            | 0xf900..=0xfaff | 0x16fe0..=0x16fff | 0x1f200..=0x1f2ff | 0x20000..=0x3ffff
    )
}

#[test]
fn collation_matches_icu() {
    let Ok(oracle) = std::env::var("NOMI_ICU_ORACLE") else {
        eprintln!("skipped: NOMI_ICU_ORACLE names no build of tests/icuoracle.c");
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut data = Data::default();
    for name in ["collation-cjk.cldr", "locales.cldr", "root.cldr"] {
        let file = fs::read(dir.join("../nomi-locale/data").join(name)).expect(name);
        data.read(&file).expect(name);
    }
    let rules = fs::read_to_string(dir.join("data/collation/rules.txt")).expect("the rules");
    let rules = Rules::read(&rules).expect("the rules").rules;
    let (mut count, mut types) = (0, 0);
    let (mut differ, mut unknown) = (Vec::new(), Vec::new());
    for ((locale, kind), rules) in &rules {
        let tag = locale.replace("root", "und").replace('_', "-");
        // `en-US-POSIX` has collations and is no locale of the data.
        if kind.starts_with("private-") || !data.has(&tag) {
            continue;
        }
        let keyword = match kind.as_str() {
            "phonebook" => "phonebk",
            "traditional" => "trad",
            "dictionary" => "dict",
            "gb2312han" => "gb2312",
            kind => kind,
        };
        let tag = format!("{tag}-u-co-{keyword}");
        let named = |c: &char| is_letter(*c) || is_mark(*c) || is_decimal_digit(*c);
        let letters = rules.chars().filter(named);
        let all: BTreeSet<char> = letters.chain(LATIN.chars()).collect();
        let all: Vec<char> = all.into_iter().collect();
        let mut random = Random(1);
        let mut words: BTreeSet<String> = all.iter().take(100).map(char::to_string).collect();
        while words.len() < 300 {
            words.insert(random.text(&all, 4));
        }
        let words: Vec<String> = words.into_iter().collect();
        let of_icu = format!("{locale}@collation={kind}");
        for (attributes, strength, numeric, case, shifted) in SETTINGS {
            let spec = collator_new_raw(&tag, strength, numeric, case, shifted);
            match icu(&oracle, &of_icu, attributes, &words) {
                Some(signs) => count += compare(&data, &spec, &words, &signs, &mut differ),
                None => {
                    unknown.push(of_icu);
                    break;
                }
            }
        }
        types += 1;
    }

    let classes = [is_letter, is_mark, is_number, is_punctuation, is_symbol];
    let all: Vec<char> = (' '..'\u{32000}')
        .filter(|c| classes.iter().any(|is| is(*c)) && !is_like_han(*c))
        .collect();
    let mut random = Random(7);
    let words: Vec<String> = (0..1500).map(|_| random.text(&all, 3)).collect();
    for (attributes, strength, numeric, case, shifted) in &SETTINGS[..2] {
        let spec = collator_new_raw("und", *strength, *numeric, *case, *shifted);
        let signs = icu(&oracle, "und", attributes, &words).expect("the root");
        count += compare(&data, &spec, &words, &signs, &mut differ);
    }
    let first = &differ[..differ.len().min(20)];
    assert!(
        differ.is_empty(),
        "{} pairs differ: {first:#?}",
        differ.len()
    );
    let missing = unknown.len();
    println!("{count} pairs of {types} types agree; ICU has no {missing} of them: {unknown:?}");
    assert!(
        types - missing >= 60 && count > 1_000_000,
        "too little was compared"
    );
}
