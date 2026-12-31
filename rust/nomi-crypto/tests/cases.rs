//! Holds the cryptography and compression functions to what the Go ones
//! answer, both ways.
//!
//! `TestCryptoExport` (internal/stdlibadapters/cryptoexport_test.go) writes
//! one JSON object a line: a function's name, its arguments, and what it
//! answered. `cryptoCase` there says how each is written. `cases/calls.txt`
//! holds a sample of them. This test requires every case of it to agree, or of
//! the file NOMI_CRYPTO_CASES names.
//!
//! What a random function makes has no answer to compare. Where
//! NOMI_CRYPTO_ANSWERS names a file, this test writes the keys, signatures,
//! encrypted and compressed data made here to it, as cases of the functions
//! that read them, and `TestCryptoAnswers` requires Go's to agree.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fs::File;
use std::io::{BufWriter, Write};

use nomi_crypto::compress::{self, Decoder, Encoder, Encoding, Failure, Format, Step};
use nomi_crypto::key_exchange::{self, Curve};
use nomi_crypto::rand_core::{TryCryptoRng, TryRng};
use nomi_crypto::signatures::{self, Encryption, KeyKind, Scheme};
use nomi_crypto::{cipher, passwords};
use nomi_num::Int;
use sha2::{Digest, Sha256};

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;

/// Random numbers of a seed.
struct Seeded(u64);

impl TryRng for Seeded {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(self.try_next_u64()? as u32)
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        self.0 += 1;
        let block = Sha256::digest(self.0.to_le_bytes());
        Ok(u64::from_le_bytes(
            block[..8].try_into().expect("eight bytes"),
        ))
    }

    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), Infallible> {
        for chunk in out.chunks_mut(8) {
            let bytes = self.try_next_u64()?.to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

impl TryCryptoRng for Seeded {}

struct Case {
    name: String,
    args: Vec<String>,
    want: Vec<String>,
}

impl Case {
    /// Reads a line, whose keys come in the order the Go test writes them and
    /// whose strings hold nothing that is escaped.
    fn read(line: &str) -> Option<Case> {
        let line = line.strip_prefix(r#"{"name":""#)?.strip_suffix("]}")?;
        let (name, rest) = line.split_once(r#"","args":["#)?;
        let (args, want) = rest.split_once(r#"],"want":["#)?;
        let list = |text: &str| -> Vec<String> {
            text.split(',')
                .filter(|item| !item.is_empty())
                .map(|item| item.trim_matches('"').to_owned())
                .collect()
        };
        Some(Case {
            name: name.to_owned(),
            args: list(args),
            want: list(want),
        })
    }

    fn write(&self, out: &mut impl Write) -> std::io::Result<()> {
        let list = |items: &[String]| format!("[\"{}\"]", items.join("\",\""));
        writeln!(
            out,
            r#"{{"name":"{}","args":{},"want":{}}}"#,
            self.name,
            list(&self.args),
            list(&self.want)
        )
    }

    fn bytes(&self, at: usize) -> Vec<u8> {
        octets(&self.args[at])
    }

    fn text(&self, at: usize) -> String {
        String::from_utf8(self.bytes(at)).expect("text")
    }

    fn big(&self, at: usize) -> Int {
        Int::parse(&self.args[at]).expect("a number")
    }

    fn int(&self, at: usize) -> i64 {
        self.big(at).as_i64().expect("a number of 64 bits")
    }

    fn count(&self, at: usize) -> u32 {
        self.int(at) as u32
    }

    fn option(&self, at: usize) -> Option<Vec<u8>> {
        (self.args[at] != "none").then(|| self.bytes(at))
    }

    fn format(&self, at: usize) -> Format {
        Format::from_number(self.int(at))
    }

    /// What the function here answers.
    fn run(&self, random: &mut Seeded) -> Vec<String> {
        match self.name.as_str() {
            "cipher/host.seal" => trapped(cipher::seal(
                self.int(0),
                &self.bytes(1),
                &self.bytes(2),
                &self.bytes(3),
                &self.bytes(4),
            )),
            "cipher/host.open" => trapped(cipher::open(
                self.int(0),
                &self.bytes(1),
                &self.bytes(2),
                &self.bytes(3),
                &self.bytes(4),
            )),
            "cipher/host.aes_ctr" => trapped(cipher::aes_ctr(
                &self.bytes(0),
                &self.bytes(1),
                &self.bytes(2),
            )),

            "key_exchange/host.private_is_valid?" => trapped(
                Curve::from_number(self.int(0))
                    .map(|curve| key_exchange::private_is_valid(curve, &self.bytes(1))),
            ),
            "key_exchange/host.public_is_valid?" => trapped(
                Curve::from_number(self.int(0))
                    .map(|curve| key_exchange::public_is_valid(curve, &self.bytes(1))),
            ),
            "key_exchange/host.public_of" => trapped(
                Curve::from_number(self.int(0))
                    .and_then(|curve| key_exchange::public_of(curve, &self.bytes(1))),
            ),
            "key_exchange/host.shared_secret" => {
                trapped(Curve::from_number(self.int(0)).and_then(|curve| {
                    key_exchange::shared_secret(curve, &self.bytes(1), &self.bytes(2))
                }))
            }

            "passwords/host.argon2id" => trapped(passwords::argon2id(
                &self.bytes(0),
                &self.bytes(1),
                self.count(2),
                self.count(3),
                self.count(4),
                self.count(5),
            )),
            "passwords/host.scrypt" => refused(passwords::scrypt(
                &self.bytes(0),
                &self.bytes(1),
                self.count(2),
                self.count(3),
                self.count(4),
                self.count(5),
            )),
            "passwords/host.bcrypt_hash" => refused(passwords::bcrypt_hash(
                &self.bytes(0),
                self.count(1),
                random,
            )),
            "passwords/host.bcrypt_verify" => {
                refused(passwords::bcrypt_verify(&self.bytes(0), &self.text(1)))
            }
            "passwords/host.bcrypt_cost" => ok(passwords::bcrypt_cost(&self.text(0))),

            "signatures/host.generate_rsa" => {
                refused(signatures::generate_rsa(&self.big(0), random))
            }
            "signatures/host.private_from_der" => {
                refused(signatures::private_from_der(&self.bytes(0)))
            }
            "signatures/host.private_from_pem" => {
                refused(signatures::private_from_pem(&self.text(0)))
            }
            "signatures/host.private_to_pem" => ok(signatures::private_to_pem(&self.bytes(0))),
            "signatures/host.private_kind" => {
                trapped(signatures::private_kind(&self.bytes(0)).map(KeyKind::code))
            }
            "signatures/host.public_of" => trapped(signatures::public_of(&self.bytes(0))),
            "signatures/host.public_from_der" => {
                refused(signatures::public_from_der(&self.bytes(0)))
            }
            "signatures/host.public_from_pem" => {
                refused(signatures::public_from_pem(&self.text(0)))
            }
            "signatures/host.public_to_pem" => ok(signatures::public_to_pem(&self.bytes(0))),
            "signatures/host.public_kind" => {
                trapped(signatures::public_kind(&self.bytes(0)).map(KeyKind::code))
            }
            "signatures/host.ed25519_from_seed" => {
                refused(signatures::ed25519_from_seed(&self.bytes(0)))
            }
            "signatures/host.ed25519_seed" => trapped(signatures::ed25519_seed(&self.bytes(0))),
            "signatures/host.ed25519_public_from_bytes" => {
                refused(signatures::ed25519_public_from_bytes(&self.bytes(0)))
            }
            "signatures/host.ed25519_public_bytes" => {
                trapped(signatures::ed25519_public_bytes(&self.bytes(0)))
            }
            "signatures/host.sign" => trapped(Scheme::from_code(self.int(1)).and_then(|scheme| {
                signatures::sign(&self.bytes(0), scheme, &self.bytes(2), random)
            })),
            "signatures/host.valid?" => {
                trapped(Scheme::from_code(self.int(1)).and_then(|scheme| {
                    signatures::is_valid(&self.bytes(0), scheme, &self.bytes(2), &self.bytes(3))
                }))
            }
            "signatures/host.scheme_kind" => trapped(
                Scheme::from_code(self.int(0)).map(|scheme| signatures::scheme_kind(scheme).code()),
            ),
            "signatures/host.scheme_name" => trapped(
                Scheme::from_code(self.int(0))
                    .map(|scheme| signatures::scheme_name(scheme).to_owned()),
            ),
            "signatures/host.encrypt" => {
                let sealed = Encryption::from_code(self.int(1)).and_then(|encryption| {
                    let (plain, label) = (self.bytes(2), self.bytes(3));
                    signatures::encrypt(&self.bytes(0), encryption, &plain, &label, random)
                });
                match sealed {
                    Ok(sealed) => refused(sealed),
                    Err(trap) => trapped(Err::<i64, _>(trap)),
                }
            }
            "signatures/host.decrypt" => {
                trapped(Encryption::from_code(self.int(1)).and_then(|encryption| {
                    let (sealed, label) = (self.bytes(2), self.bytes(3));
                    signatures::decrypt(&self.bytes(0), encryption, &sealed, &label, random)
                }))
            }

            "compress/host.encode" => self.encode(),
            "compress/host.decode" => failed(
                compress::decode(
                    self.format(0),
                    &self.bytes(1),
                    self.big(2).saturated(),
                    self.option(3).as_deref(),
                )
                .map(|out| vec![out.shown()]),
            ),
            "compress/host.gzip_header" => failed(
                compress::gzip_header(&self.bytes(0), self.big(1).saturated()).map(|header| {
                    vec![
                        header.name.shown(),
                        header.comment.shown(),
                        header.modified.shown(),
                        header.os.shown(),
                    ]
                }),
            ),
            "compress/host.decode_at" => failed(
                compress::decode_at(
                    self.format(0),
                    &self.bytes(1),
                    self.big(2).saturated(),
                    self.big(3).saturated(),
                    self.option(4).as_deref(),
                )
                .map(|(out, end)| vec![out.shown(), end.shown()]),
            ),
            "compress/host.reader" => self.reader(),
            name => panic!("no function {name}"),
        }
    }

    /// The wanted answer when what is encoded here decodes to the data and
    /// has Go's header and trailer around it.
    fn encode(&self) -> Vec<String> {
        let (data, name, comment) = (self.bytes(1), self.text(3), self.text(4));
        let dictionary = self.option(7);
        let format = self.format(0);
        let made = compress::encode(
            &Encoding {
                format,
                level: self.int(2),
                name: &name,
                comment: &comment,
                modified: self.big(5).saturated(),
                os: self.big(6).saturated(),
                dictionary: dictionary.as_deref(),
            },
            &data,
        );
        let go = octets(&self.want[1]);
        let decoded = |encoded: &[u8]| {
            let most = i64::MAX;
            compress::decode(format, encoded, most, dictionary.as_deref()).map_err(|_| ())
        };
        // A name or a comment of over 511 bytes makes a header no reader
        // takes, in Go too.
        let readable = name.len() < 512 && comment.len() < 512;
        let expected = if readable { Ok(data) } else { Err(()) };
        if decoded(&made) != expected {
            return vec!["ok".into(), "does not decode".into()];
        }
        // From level 7, Go writes a short preset dictionary into the stream
        // when the data does not compress (rust/go-defects.md).
        let short = dictionary.as_ref().is_some_and(|d| d.len() < 3000);
        if decoded(&go) != expected && !(short && self.int(2) >= 7) {
            return ok(made);
        }
        let text = |text: &str| match text.chars().count() {
            0 => 0,
            n => n + 1,
        };
        let (header, trailer) = match (format, &dictionary) {
            (Format::Gzip, _) => (10 + text(&name) + text(&comment), 8),
            (Format::Zlib, Some(_)) => (6, 4),
            (Format::Zlib, None) => (2, 4),
            (Format::Deflate, _) => (0, 0),
        };
        if made[..header] == go[..header]
            && made[made.len() - trailer..] == go[go.len() - trailer..]
        {
            return self.want.clone();
        }
        ok(made)
    }

    /// The events `readerEvents` in the Go test writes.
    fn reader(&self) -> Vec<String> {
        let (format, data) = (self.format(0), self.bytes(1));
        let (size, fails) = (self.int(2) as usize, self.int(4));
        let mut decoder = Decoder::new(format, self.option(3).as_deref());
        let mut events = vec!["ok".to_owned()];
        let mut source = data.chunks(size);
        // What the source gave and the decoder has not asked for yet.
        let mut given: &[u8] = &[];
        let (mut reads, mut failures) = (0, 0);
        while failures < 3 {
            match decoder.step() {
                Step::Need => {
                    if given.is_empty() {
                        events.push("s".into());
                        reads += 1;
                        if reads - 1 == fails {
                            decoder.source_failed();
                            continue;
                        }
                        match source.next() {
                            Some(chunk) => given = chunk,
                            None => {
                                decoder.end();
                                continue;
                            }
                        }
                    }
                    let (now, later) = given.split_at(given.len().min(compress::SOURCE_READ));
                    decoder.feed(now);
                    given = later;
                    continue;
                }
                Step::Piece(piece) => {
                    events.push(format!("p{}", piece.len()));
                    continue;
                }
                Step::End => {
                    events.push("end".into());
                    return events;
                }
                Step::SourceFailed => events.push("f".into()),
                Step::Failed(failure) => {
                    let name = format.stream_name();
                    events.push(match failure.stream_reason(format) {
                        None => format!("truncated {name}"),
                        Some(reason) => format!("corrupt {name} {reason}"),
                    });
                }
            }
            failures += 1;
        }
        events
    }
}

/// A value as `cryptoCase` writes it.
trait Shown {
    fn shown(&self) -> String;
}

impl Shown for Vec<u8> {
    fn shown(&self) -> String {
        self.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl Shown for String {
    fn shown(&self) -> String {
        self.as_bytes().to_vec().shown()
    }
}

impl Shown for bool {
    fn shown(&self) -> String {
        self.to_string()
    }
}

impl Shown for i64 {
    fn shown(&self) -> String {
        self.to_string()
    }
}

impl<T: Shown> Shown for Option<T> {
    fn shown(&self) -> String {
        self.as_ref().map_or("none".into(), Shown::shown)
    }
}

fn ok(value: impl Shown) -> Vec<String> {
    vec!["ok".into(), value.shown()]
}

fn refused(result: Result<impl Shown, String>) -> Vec<String> {
    match result {
        Ok(value) => ok(value),
        Err(refusal) => vec!["err".into(), refusal.shown()],
    }
}

fn trapped(result: Result<impl Shown, String>) -> Vec<String> {
    match result {
        Ok(value) => ok(value),
        Err(trap) => vec!["trap".into(), trap.shown()],
    }
}

fn failed(result: Result<Vec<String>, Failure>) -> Vec<String> {
    match result {
        Ok(values) => std::iter::once("ok".to_owned()).chain(values).collect(),
        Err(failure) => vec![
            "err".into(),
            failure.kind().shown(),
            failure.found().shown(),
            failure.reason().to_owned().shown(),
        ],
    }
}

fn octets(hex: &str) -> Vec<u8> {
    let digit = |byte: u8| char::from(byte).to_digit(16).expect("a hexadecimal digit") as u8;
    hex.as_bytes()
        .chunks(2)
        .map(|pair| digit(pair[0]) << 4 | digit(pair[1]))
        .collect()
}

/// A list as a person reads it: what is text in hexadecimal is quoted.
fn readable(items: &[String]) -> String {
    let one = |item: &String| {
        let is_hex = item.len() > 3 && item.bytes().all(|byte| byte.is_ascii_hexdigit());
        if is_hex && item.len().is_multiple_of(2) {
            if let Ok(text) = String::from_utf8(octets(item)) {
                return format!("{text:?}");
            }
        }
        item.clone()
    };
    let text = items.iter().map(one).collect::<Vec<_>>().join(", ");
    text.chars().take(600).collect()
}

/// Whether `got` is the answer wanted. A public key that is no point aborts
/// here with one text, which the committed cases have, and in Go with several,
/// which differ by processor.
fn agrees(case: &Case, got: &[String]) -> bool {
    let is_trap = got[0] == "trap" && case.want[0] == "trap";
    let is_from_go = std::env::var_os("NOMI_CRYPTO_CASES").is_some();
    let is_no_point = is_trap && case.name == "key_exchange/host.shared_secret";
    got == case.want || (is_from_go && is_no_point)
}

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_CRYPTO_CASES", "calls.txt");
    let mut random = Seeded(1);
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut written = BTreeMap::new();
    for (number, line) in file.lines().enumerate() {
        let case = Case::read(&json::in_hexadecimal(line))
            .unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let got = case.run(&mut random);
        let (total, failures) = counts.entry(case.name.clone()).or_default();
        *total += 1;
        if !agrees(&case, &got) {
            *failures += 1;
            // Digits stay where the text of them would be longer.
            let item = |digits: &String| {
                let text = json::in_quotes(&format!("s{digits}"));
                let is_short = text.len() <= digits.len();
                format!("\"{}\"", if is_short { &text[1..] } else { digits })
            };
            let answer = got.iter().map(item).collect::<Vec<_>>().join(",");
            let answer = format!("[{answer}]");
            written.insert(number, json::with(line, "want", &answer));
            if *failures <= 8 {
                println!(
                    "line {}: {}({}): got {}, want {}",
                    number + 1,
                    case.name,
                    case.args.join(", ").chars().take(500).collect::<String>(),
                    readable(&got),
                    readable(&case.want)
                );
            }
        }
    }
    let total: usize = counts.values().map(|(total, _)| total).sum();
    let failures: usize = counts.values().map(|(_, failures)| failures).sum();
    println!(
        "{} of {total} cases agree, over {} functions",
        total - failures,
        counts.len()
    );
    for (name, (total, failures)) in &counts {
        println!("  {name}: {total}, {failures} differ");
    }
    assert!(total > 0, "the file holds no cases");
    if json::write("NOMI_CRYPTO_CASES", "calls.txt", &file, &written) {
        return;
    }
    assert_eq!(failures, 0, "of {total} cases, this many differ");
}

/// Writes the cases that Go checks. Each is also run here first.
struct Answers {
    out: Box<dyn Write>,
    random: Seeded,
    count: usize,
}

impl Answers {
    fn expect(&mut self, name: &str, args: &[&dyn Shown], want: impl Shown) {
        let case = Case {
            name: name.to_owned(),
            args: args.iter().map(|arg| arg.shown()).collect(),
            want: ok(want),
        };
        let got = case.run(&mut self.random);
        assert_eq!(readable(&got), readable(&case.want), "{name}");
        case.write(&mut self.out).expect("a line written");
        self.count += 1;
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        let mut out = vec![0; count];
        self.random.try_fill_bytes(&mut out).expect("random bytes");
        out
    }

    fn key_exchange(&mut self) {
        for number in 0..4 {
            let curve = Curve::from_number(number).expect("a curve");
            for _ in 0..10 {
                let ours = key_exchange::generate(curve, &mut self.random);
                let theirs = key_exchange::generate(curve, &mut self.random);
                let public = key_exchange::public_of(curve, &theirs).expect("a public key");
                let secret = key_exchange::shared_secret(curve, &ours, &public).expect("a secret");
                let prefix = "key_exchange/host.";
                let named = |name: &str| format!("{prefix}{name}");
                self.expect(&named("private_is_valid?"), &[&number, &ours], true);
                self.expect(&named("public_is_valid?"), &[&number, &public], true);
                self.expect(&named("public_of"), &[&number, &theirs], public.clone());
                self.expect(&named("shared_secret"), &[&number, &ours, &public], secret);
            }
        }
    }

    fn passwords(&mut self) {
        for (length, cost) in [(0, 4), (1, 4), (8, 5), (71, 4), (72, 6), (20, 0)] {
            let password = self.bytes(length);
            let stored = passwords::bcrypt_hash(&password, cost, &mut self.random).expect("a hash");
            // A cost under the least is the default.
            let cost = if cost < 4 { 10 } else { i64::from(cost) };
            let other = [&password[..], b"!"].concat();
            self.expect("passwords/host.bcrypt_cost", &[&stored], cost);
            self.expect("passwords/host.bcrypt_verify", &[&password, &stored], true);
            if length < 72 {
                self.expect("passwords/host.bcrypt_verify", &[&other, &stored], false);
            }
        }
    }

    fn signatures(&mut self) {
        let mut keys = Vec::new();
        for _ in 0..4 {
            keys.push(signatures::generate_ed25519(&mut self.random).expect("a key"));
            for code in 1..4 {
                let kind = KeyKind::from_code(code).expect("a kind");
                keys.push(signatures::generate_ecdsa(kind, &mut self.random).expect("a key"));
            }
        }
        for bits in [2048_i64, 2049, 3072] {
            keys.push(signatures::generate_rsa(&bits.into(), &mut self.random).expect("a key"));
        }
        for key in keys {
            let public = signatures::public_of(&key).expect("a public key");
            let kind = signatures::private_kind(&key).expect("a kind");
            // Reading a key writes it again, so these are Go's own bytes.
            self.expect("signatures/host.private_from_der", &[&key], key.clone());
            self.expect(
                "signatures/host.public_from_der",
                &[&public],
                public.clone(),
            );
            self.expect("signatures/host.public_of", &[&key], public.clone());
            self.expect("signatures/host.private_kind", &[&key], kind.code());
            for code in 0..13 {
                let scheme = Scheme::from_code(code).expect("a scheme");
                if signatures::scheme_kind(scheme) != kind {
                    continue;
                }
                for length in [0, 5, 300] {
                    let message = self.bytes(length);
                    let signature = signatures::sign(&key, scheme, &message, &mut self.random)
                        .expect("a signature");
                    let other = [&message[..], b"!"].concat();
                    let name = "signatures/host.valid?";
                    self.expect(name, &[&public, &code, &message, &signature], true);
                    self.expect(name, &[&public, &code, &other, &signature], false);
                }
            }
            if kind != KeyKind::Rsa {
                continue;
            }
            for code in 0..3 {
                let encryption = Encryption::from_code(code).expect("an encryption");
                for (length, label) in [(0, 0), (1, 5), (32, 0), (126, 30)] {
                    let (plain, label) = (self.bytes(length), self.bytes(label));
                    let random = &mut self.random;
                    let sealed = signatures::encrypt(&public, encryption, &plain, &label, random)
                        .expect("a key")
                        .expect("room for the text");
                    let name = "signatures/host.decrypt";
                    self.expect(name, &[&key, &code, &sealed, &label], plain);
                }
            }
        }
    }

    fn compress(&mut self) {
        for number in 0..3 {
            let format = Format::from_number(number);
            for level in -1..10 {
                for pieces in [&[0][..], &[1], &[100, 1, 0, 3000], &[70000, 40000]] {
                    let dictionary = (level % 2 == 0).then(|| words(&self.bytes(300)));
                    let encoding = Encoding {
                        format,
                        level,
                        name: "é.txt",
                        comment: "",
                        modified: 1_700_000_000,
                        os: 3,
                        dictionary: dictionary.as_deref(),
                    };
                    let (mut data, mut made) = (Vec::new(), Vec::new());
                    let mut encoder = Encoder::new(&encoding);
                    for length in pieces {
                        let piece = words(&self.bytes(length / 4));
                        made.extend(encoder.write(&piece));
                        made.extend(encoder.flush());
                        data.extend(piece);
                        // What a flush passed on is all of what was written.
                        assert_eq!(so_far(&encoding, &made), data);
                    }
                    made.extend(encoder.close());
                    let most = i64::MAX;
                    let name = "compress/host.decode";
                    self.expect(name, &[&number, &made, &most, &dictionary], data);
                }
            }
        }
    }
}

/// `bytes` as text of a few words, which compresses.
fn words(bytes: &[u8]) -> Vec<u8> {
    let words = ["nomi ", "a", "stream\n", "of ", "values "];
    let word = |byte: &u8| words[usize::from(byte % 5)].as_bytes();
    bytes.iter().flat_map(word).copied().collect()
}

/// What a reader of a stream that has not ended answers before it waits.
fn so_far(encoding: &Encoding, made: &[u8]) -> Vec<u8> {
    let mut decoder = Decoder::new(encoding.format, encoding.dictionary);
    decoder.feed(made);
    let mut out = Vec::new();
    loop {
        match decoder.step() {
            Step::Piece(piece) => out.extend(piece),
            Step::Need => return out,
            step => panic!("{step:?}"),
        }
    }
}

/// Requires the crate to read what it makes, and writes that to the file
/// NOMI_CRYPTO_ANSWERS names, for Go to read too.
#[test]
fn what_is_made_here_is_read() {
    let file = std::env::var_os("NOMI_CRYPTO_ANSWERS")
        .map(|path| BufWriter::new(File::create(path).expect("the answers file")));
    let mut answers = Answers {
        out: file.map_or_else(
            || Box::new(std::io::sink()) as Box<dyn Write>,
            |file| Box::new(file),
        ),
        random: Seeded(2),
        count: 0,
    };
    answers.key_exchange();
    answers.passwords();
    answers.signatures();
    answers.compress();
    answers.out.flush().expect("the answers written");
    println!("{} cases made", answers.count);
}
