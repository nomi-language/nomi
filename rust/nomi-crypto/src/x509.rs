//! X.509 certificates as Go's `crypto/x509` reads and checks them, with its
//! texts, and the pair of a certificate and its key as `crypto/tls` reads it.
//!
//! [`Certificate::parse`] is Go's `ParseCertificate`, [`verify`] its
//! `Certificate.Verify` over a pool of roots, and [`KeyPair::from_pem`]
//! `tls.X509KeyPair`.
//!
//! # Where it differs
//!
//! A chain through an authority with name constraints or with rules on
//! policies is [`Refusal::Unsupported`], where Go checks them. An alternative
//! name that is a URI is not parsed as one, and the names inside a constraint
//! are not looked at, so a certificate Go refuses for either is read. A key
//! over P-224 or of ML-DSA is read, and neither signs nor checks a signature.

use std::fmt::Write;
use std::net::IpAddr;
use std::sync::Arc;

use nomi_num::Int;
use nomi_text::quote::quote;
use nomi_zones::civil::{Date, Naive, Offset, Time};
use num_bigint::BigInt;
use rand_core::CryptoRng;
use sha2::Digest;

use crate::asn1::{self, strict};
use crate::keys::{self, Other, PrivateKey, PublicKey};
use crate::pem;
use crate::signatures::{self, Form, Hash};

mod verify;

pub use verify::{good_for, verify, Chain, Check, Pool, Usage};

/// Why a certificate or a key is refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// Go refuses it too, with this text.
    Invalid { why: Why, text: String },
    /// Go takes it, or would look further, and this does not.
    Unsupported(String),
}

/// What Go's server tells a client apart by when it refuses its certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    UnknownAuthority,
    Expired,
    Other,
}

impl From<String> for Refusal {
    fn from(text: String) -> Refusal {
        let why = Why::Other;
        Refusal::Invalid { why, text }
    }
}

impl From<&str> for Refusal {
    fn from(text: &str) -> Refusal {
        text.to_owned().into()
    }
}

/// `2.5.29.n`, the extensions RFC 5280 defines.
const EXTENSION: &[u8] = b"\x55\x1d";
const AUTHORITY_INFORMATION: &[u8] = b"\x2b\x06\x01\x05\x05\x07\x01\x01";

const DIGITAL_SIGNATURE: u8 = 0x80;
const CERTIFICATE_SIGNING: u8 = 0x04;

/// What a signature algorithm hashes with, when Go checks one that does.
#[derive(Clone, Copy)]
enum Hashed {
    Nothing,
    With(Hash),
    /// MD5 or SHA-1.
    Insecure,
}

/// A row of Go's `signatureAlgorithmDetails`.
struct Algorithm {
    oid: &'static [u8],
    name: &'static str,
    /// The kind of key that makes it.
    key: &'static str,
    hashed: Hashed,
}

macro_rules! algorithms {
    ($($oid:literal $name:literal $key:literal $hashed:expr;)*) => {
        &[$(Algorithm { oid: $oid, name: $name, key: $key, hashed: $hashed }),*]
    };
}

const PSS: &[u8] = b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0a";
const MASK: &[u8] = b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x08";

const ALGORITHMS: &[Algorithm] = algorithms![
    b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x04" "MD5-RSA" "RSA" Hashed::Insecure;
    b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x05" "SHA1-RSA" "RSA" Hashed::Insecure;
    b"\x2b\x0e\x03\x02\x1d" "SHA1-RSA" "RSA" Hashed::Insecure;
    b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0b" "SHA256-RSA" "RSA" Hashed::With(Hash::Sha256);
    b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0c" "SHA384-RSA" "RSA" Hashed::With(Hash::Sha384);
    b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0d" "SHA512-RSA" "RSA" Hashed::With(Hash::Sha512);
    b"\x2a\x86\x48\xce\x38\x04\x03" "DSA-SHA1" "DSA" Hashed::Insecure;
    b"\x60\x86\x48\x01\x65\x03\x04\x03\x02" "DSA-SHA256" "DSA" Hashed::With(Hash::Sha256);
    b"\x2a\x86\x48\xce\x3d\x04\x01" "ECDSA-SHA1" "ECDSA" Hashed::Insecure;
    b"\x2a\x86\x48\xce\x3d\x04\x03\x02" "ECDSA-SHA256" "ECDSA" Hashed::With(Hash::Sha256);
    b"\x2a\x86\x48\xce\x3d\x04\x03\x03" "ECDSA-SHA384" "ECDSA" Hashed::With(Hash::Sha384);
    b"\x2a\x86\x48\xce\x3d\x04\x03\x04" "ECDSA-SHA512" "ECDSA" Hashed::With(Hash::Sha512);
    b"\x2b\x65\x70" "Ed25519" "Ed25519" Hashed::Nothing;
    b"\x60\x86\x48\x01\x65\x03\x04\x03\x11" "ML-DSA-44" "ML-DSA" Hashed::Nothing;
    b"\x60\x86\x48\x01\x65\x03\x04\x03\x12" "ML-DSA-65" "ML-DSA" Hashed::Nothing;
    b"\x60\x86\x48\x01\x65\x03\x04\x03\x13" "ML-DSA-87" "ML-DSA" Hashed::Nothing;
];

/// The three PSS algorithms Go knows, which one OID names. The OID here is
/// the hash's.
const PSS_ALGORITHMS: &[Algorithm] = algorithms![
    b"\x60\x86\x48\x01\x65\x03\x04\x02\x01" "SHA256-RSAPSS" "RSA" Hashed::With(Hash::Sha256);
    b"\x60\x86\x48\x01\x65\x03\x04\x02\x02" "SHA384-RSAPSS" "RSA" Hashed::With(Hash::Sha384);
    b"\x60\x86\x48\x01\x65\x03\x04\x02\x03" "SHA512-RSAPSS" "RSA" Hashed::With(Hash::Sha512);
];

/// An algorithm's OID, and its parameters as DER or nothing.
type Identifier<'a> = (&'a [u8], &'a [u8]);

/// Go's `getSignatureAlgorithmFromAI`.
fn algorithm((oid, parameters): Identifier) -> Option<&'static Algorithm> {
    if oid == PSS {
        return pss_algorithm(parameters);
    }
    let found = ALGORITHMS.iter().find(|row| row.oid == oid)?;
    let bare = matches!(found.hashed, Hashed::Nothing);
    (!bare || parameters.is_empty()).then_some(found)
}

fn pss_algorithm(mut parameters: &[u8]) -> Option<&'static Algorithm> {
    let mut fields = strict::element(&mut parameters, asn1::SEQUENCE)?;
    // An algorithm whose parameters are NULL or left out.
    let plain = |of: &mut &[u8]| {
        let (oid, parameters) = identifier(strict::element(of, asn1::SEQUENCE)?).ok()?;
        matches!(parameters, [] | [asn1::NULL, 0]).then_some(oid.to_vec())
    };
    let hash = plain(&mut strict::element(&mut fields, 0xa0)?)?;
    let mut mask = strict::element(&mut fields, 0xa1)?;
    let mut mask = strict::element(&mut mask, asn1::SEQUENCE)?;
    let same = strict::oid(&mut mask)? == MASK && plain(&mut mask)? == hash;
    let salt = small(strict::integer(&mut strict::element(&mut fields, 0xa2)?)?)?;
    let trailer = match strict::optional(&mut fields, 0xa3)? {
        Some(mut trailer) => small(strict::integer(&mut trailer)?)?,
        None => 1,
    };
    let found = PSS_ALGORITHMS.iter().find(|row| row.oid == hash)?;
    let Hashed::With(hash) = found.hashed else {
        return None;
    };
    (same && salt == hash.size() as i64 && trailer == 1).then_some(found)
}

/// The number an INTEGER's content is, if an i64 holds it.
fn small(content: &[u8]) -> Option<i64> {
    let sign = if *content.first()? & 0x80 == 0 { 0 } else { -1 };
    let add = |value, &byte: &u8| value << 8 | i64::from(byte);
    (content.len() <= 8).then(|| content.iter().fold(sign, add))
}

/// Go's `parseAI`.
fn identifier(mut fields: &[u8]) -> Result<Identifier<'_>, String> {
    let oid = strict::oid(&mut fields).ok_or("x509: malformed OID")?;
    if fields.is_empty() {
        return Ok((oid, &[]));
    }
    let parameters = strict::any(&mut fields).ok_or("x509: malformed parameters")?;
    Ok((oid, parameters.whole))
}

/// Go's `pkix.Name`, as far as its text goes.
struct Name {
    attributes: Vec<Attribute>,
}

struct Attribute {
    oid: Vec<u8>,
    /// Its text, or the DER of a value that is none.
    value: Result<String, Vec<u8>>,
}

/// The attributes Go writes by a name, in the order it writes a sequence of
/// them, which is read from its end.
const ATTRIBUTES: [(u8, &str); 9] = [
    (6, "C"),
    (8, "ST"),
    (7, "L"),
    (9, "STREET"),
    (17, "POSTALCODE"),
    (10, "O"),
    (11, "OU"),
    (COMMON_NAME, "CN"),
    (SERIAL_NUMBER, "SERIALNUMBER"),
];
const COMMON_NAME: u8 = 3;
const SERIAL_NUMBER: u8 = 5;
const ORGANIZATION: u8 = 10;

impl Attribute {
    /// Which of `ATTRIBUTES` it is, if it is one.
    fn known(&self) -> Option<u8> {
        match self.oid[..] {
            [0x55, 0x04, last] if ATTRIBUTES.iter().any(|(known, _)| *known == last) => Some(last),
            _ => None,
        }
    }

    fn write(&self, name: &str, out: &mut String) {
        let text = match &self.value {
            Ok(text) => &text[..],
            // Go cannot write a NULL as DER.
            Err(der) if der[..] == [asn1::NULL, 0] => "<nil>",
            Err(der) => {
                let _ = write!(out, "{name}=#");
                for byte in der {
                    let _ = write!(out, "{byte:02x}");
                }
                return;
            }
        };
        out.push_str(name);
        out.push('=');
        for (at, c) in text.char_indices() {
            let escaped = match c {
                ',' | '+' | '"' | '\\' | '<' | '>' | ';' => true,
                ' ' => at == 0 || at == text.len() - 1,
                '#' => at == 0,
                _ => false,
            };
            if escaped {
                out.push('\\');
            }
            out.push(c);
        }
    }
}

impl Name {
    /// Go's `parseName`, of a SEQUENCE's content.
    fn parse(mut names: &[u8]) -> Result<Name, String> {
        let mut attributes = Vec::new();
        while !names.is_empty() {
            let mut set = strict::element(&mut names, 0x31).ok_or("x509: invalid RDNSequence")?;
            while !set.is_empty() {
                let invalid = "x509: invalid RDNSequence: invalid attribute";
                let mut fields = strict::element(&mut set, asn1::SEQUENCE).ok_or(invalid)?;
                let oid = strict::oid(&mut fields).ok_or_else(|| format!("{invalid} type"))?;
                let value = value(fields).map_err(|why| format!("{invalid} value: {why}"))?;
                let oid = oid.to_vec();
                attributes.push(Attribute { oid, value });
            }
        }
        Ok(Name { attributes })
    }

    /// The texts of an attribute Go keeps apart.
    fn texts(&self, of: u8) -> impl DoubleEndedIterator<Item = &str> {
        let of = move |attribute: &&Attribute| attribute.known() == Some(of);
        let found = self.attributes.iter().filter(of);
        found.filter_map(|attribute| attribute.value.as_deref().ok())
    }

    fn common(&self) -> &str {
        self.texts(COMMON_NAME).next_back().unwrap_or_default()
    }
}

/// Go's `Name.String`.
impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut parts = Vec::new();
        for attribute in self.attributes.iter().filter(|one| one.known().is_none()) {
            let mut part = String::new();
            attribute.write(&dotted(&attribute.oid), &mut part);
            parts.push(part);
        }
        for (known, name) in ATTRIBUTES {
            let of = |one: &&Attribute| one.known() == Some(known) && one.value.is_ok();
            let mut found: Vec<&Attribute> = self.attributes.iter().filter(of).collect();
            // Go keeps the last of these two, and writes none that is empty.
            if matches!(known, COMMON_NAME | SERIAL_NUMBER) {
                found.drain(..found.len().saturating_sub(1));
                found.retain(|one| one.value.as_deref() != Ok(""));
            }
            if found.is_empty() {
                continue;
            }
            let mut part = String::new();
            for (at, attribute) in found.into_iter().enumerate() {
                if at > 0 {
                    part.push('+');
                }
                attribute.write(name, &mut part);
            }
            parts.push(part);
        }
        parts.reverse();
        f.write_str(&parts.join(","))
    }
}

/// An OID's numbers with dots between them.
fn dotted(oid: &[u8]) -> String {
    let arcs = asn1::arcs(oid).unwrap_or_default();
    let arcs: Vec<String> = arcs.iter().map(i64::to_string).collect();
    arcs.join(".")
}

/// Go's `readASN1Any`: a text, or the DER of anything else it reads.
fn value(mut fields: &[u8]) -> Result<Result<String, Vec<u8>>, String> {
    let item = strict::any(&mut fields).ok_or("invalid ASN.1 element")?;
    let content = item.content;
    let mut whole = item.whole;
    let text = |valid: fn(&u8) -> bool, name: &str| match content.iter().all(valid) {
        true => Ok(content.iter().map(|&byte| char::from(byte)).collect()),
        false => Err(format!("invalid {name}")),
    };
    let checked = match item.tag {
        // T61String, which Go reads as Latin-1.
        0x14 => return Ok(Ok(content.iter().map(|&byte| char::from(byte)).collect())),
        0x13 => return text(is_printable, "PrintableString").map(Ok),
        0x16 => return text(u8::is_ascii, "IA5String").map(Ok),
        0x12 => return text(|byte| matches!(byte, b'0'..=b'9' | b' '), "NumericString").map(Ok),
        0x0c => {
            let text = String::from_utf8(content.to_vec());
            return text.map(Ok).map_err(|_| "invalid UTF-8 string".into());
        }
        0x1e => return wide(content).map(Ok).ok_or("invalid BMPString".into()),
        TIME | LONG_TIME => return time(&mut whole).map(|_| Err(item.whole.to_vec())),
        asn1::INTEGER => strict::integer(&mut whole).and_then(small).map(drop),
        asn1::BIT_STRING => strict::bits(&mut whole).map(drop),
        asn1::OID => strict::oid(&mut whole).map(drop),
        asn1::BOOLEAN => strict::boolean(&mut whole).map(drop),
        _ => Some(()),
    };
    checked.ok_or_else(|| {
        let name = match item.tag {
            asn1::INTEGER => "integer",
            asn1::BIT_STRING => "BIT STRING",
            asn1::OID => "OBJECT IDENTIFIER",
            _ => "BOOLEAN",
        };
        format!("invalid ASN.1 {name}")
    })?;
    Ok(Err(item.whole.to_vec()))
}

fn is_printable(byte: &u8) -> bool {
    matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'\''..=b')' | b'+'..=b'/')
        || matches!(byte, b' ' | b':' | b'=' | b'?' | b'*' | b'&')
}

/// A BMPString, two bytes a character.
fn wide(content: &[u8]) -> Option<String> {
    if !content.len().is_multiple_of(2) {
        return None;
    }
    let content = content.strip_suffix(&[0, 0]).unwrap_or(content);
    let read = |pair: &[u8]| {
        let code = u32::from(pair[0]) << 8 | u32::from(pair[1]);
        let reserved = matches!(code, 0xfffe | 0xffff | 0xfdd0..=0xfdef);
        char::from_u32(code).filter(|_| !reserved)
    };
    content.chunks(2).map(read).collect()
}

const TIME: u8 = 0x17;
const LONG_TIME: u8 = 0x18;

/// Go's `readASN1Time`. One in the short form is of 1950 to 2049.
fn time(fields: &mut &[u8]) -> Result<Offset, String> {
    let (digits, name) = match fields.first() {
        Some(&TIME) => (2, "x509: malformed UTCTime"),
        Some(&LONG_TIME) => (4, "x509: malformed GeneralizedTime"),
        _ => return Err("x509: unsupported time format".into()),
    };
    let item = strict::any(fields).ok_or(name)?;
    Ok(read_time(item.content, digits).ok_or(name)?)
}

fn read_time(text: &[u8], digits: usize) -> Option<Offset> {
    let number = |digits: &[u8]| {
        let add = |value, digit: &u8| value * 10 + i64::from(digit - b'0');
        let valid = digits.iter().all(u8::is_ascii_digit);
        valid.then(|| digits.iter().fold(0, add))
    };
    let (year, rest) = text.split_at_checked(digits)?;
    let year = match number(year)? {
        short @ 0..50 if digits == 2 => 2000 + short,
        short if digits == 2 => 1900 + short,
        year => year,
    };
    let parts = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let (parts, zone) = rest.split_at(parts);
    // The short form may leave out the seconds.
    if parts.len() != 10 && !(parts.len() == 8 && digits == 2) {
        return None;
    }
    let parts: Vec<i64> = parts.chunks(2).map(number).collect::<Option<_>>()?;
    let seconds = match zone {
        b"Z" => 0,
        [sign @ (b'+' | b'-'), zone @ ..] if zone.len() == 4 => {
            let (hours, minutes) = (number(&zone[..2])?, number(&zone[2..])?);
            let ahead = (hours * 60 + minutes) * 60;
            // A zone at UTC is written `Z`.
            if hours > 24 || minutes > 59 || ahead == 0 {
                return None;
            }
            if *sign == b'-' {
                -ahead
            } else {
                ahead
            }
        }
        _ => return None,
    };
    let date = Date::new(year.into(), parts[0], parts[1]).ok()?;
    let second = parts.get(4).copied().unwrap_or(0);
    let time = Time::new(parts[2], parts[3], second, 0).ok()?;
    Some(Naive { date, time }.at(seconds))
}

/// A certificate, and what of it is asked for.
pub struct Certificate {
    raw: Vec<u8>,
    /// What its signature is of.
    signed: Vec<u8>,
    signature: Vec<u8>,
    algorithm: Option<&'static Algorithm>,
    version: i64,
    serial: BigInt,
    issuer: Name,
    subject: Name,
    /// The two names as DER, by which an issuer is found.
    raw_issuer: Vec<u8>,
    raw_subject: Vec<u8>,
    not_before: Offset,
    not_after: Offset,
    raw_key: Vec<u8>,
    /// `None` when Go does not know the algorithm.
    key: Option<PublicKey>,
    key_usage: u8,
    /// Whether it is an authority, and how many may come below it. `None`
    /// when it does not say.
    authority: Option<(bool, Option<i64>)>,
    /// What it may be used for besides, as OIDs.
    usages: Vec<Vec<u8>>,
    dns_names: Vec<String>,
    addresses: Vec<IpAddr>,
    /// The extension its names are in.
    alternatives: Option<Vec<u8>>,
    subject_key_id: Vec<u8>,
    authority_key_id: Vec<u8>,
    /// Whether it limits the names, or the policies, of those below it.
    constrained: bool,
    /// Whether it has an extension that must be understood and is not.
    unhandled: bool,
}

impl Certificate {
    /// Go's `x509.ParseCertificate`.
    pub fn parse(der: &[u8]) -> Result<Certificate, String> {
        let mut input = der;
        let malformed = "x509: malformed certificate";
        let outer = strict::any(&mut input).filter(|item| item.tag == asn1::SEQUENCE);
        let outer = outer.ok_or(malformed)?;
        let mut fields = outer.content;
        let signed = sequence(&mut fields, "x509: malformed tbs certificate")?;
        let mut tbs = signed.content;

        let malformed = "x509: malformed version";
        let version = match strict::optional(&mut tbs, 0xa0).ok_or(malformed)? {
            None => 0,
            Some(mut version) => strict::integer(&mut version)
                .and_then(small)
                .filter(|&number| version.is_empty() && number >= 0)
                .ok_or(malformed)?,
        };
        if version > 2 {
            return Err("x509: invalid version".into());
        }
        let serial = strict::integer(&mut tbs).ok_or("x509: malformed serial number")?;
        let serial = BigInt::from_signed_bytes_be(serial);
        if serial < BigInt::ZERO {
            return Err("x509: negative serial number".into());
        }
        let inner = sequence(&mut tbs, "x509: malformed signature algorithm identifier")?;
        let outer_algorithm = sequence(&mut fields, "x509: malformed algorithm identifier")?;
        if inner.content != outer_algorithm.content {
            let refusal = "x509: inner and outer signature algorithm identifiers don't match";
            return Err(refusal.into());
        }
        let algorithm = algorithm(identifier(inner.content)?);
        let raw_issuer = sequence(&mut tbs, "x509: malformed issuer")?;
        let issuer = Name::parse(raw_issuer.content)?;
        let mut validity = sequence(&mut tbs, "x509: malformed validity")?.content;
        let (not_before, not_after) = (time(&mut validity)?, time(&mut validity)?);
        // Go names the issuer here too.
        let raw_subject = sequence(&mut tbs, "x509: malformed issuer")?;
        let subject = Name::parse(raw_subject.content)?;
        let raw_key = sequence(&mut tbs, "x509: malformed spki")?;
        let key = public_key(raw_key.content)?;

        let mut certificate = Certificate {
            raw: outer.whole.to_vec(),
            signed: signed.whole.to_vec(),
            signature: Vec::new(),
            algorithm,
            version: version + 1,
            serial,
            issuer,
            subject,
            raw_issuer: raw_issuer.whole.to_vec(),
            raw_subject: raw_subject.whole.to_vec(),
            not_before,
            not_after,
            raw_key: raw_key.whole.to_vec(),
            key,
            key_usage: 0,
            authority: None,
            usages: Vec::new(),
            dns_names: Vec::new(),
            addresses: Vec::new(),
            alternatives: None,
            subject_key_id: Vec::new(),
            authority_key_id: Vec::new(),
            constrained: false,
            unhandled: false,
        };
        if version > 0 {
            strict::optional(&mut tbs, 0x81).ok_or("x509: malformed issuerUniqueID")?;
            strict::optional(&mut tbs, 0x82).ok_or("x509: malformed subjectUniqueID")?;
        }
        if version == 2 {
            let malformed = "x509: malformed extensions";
            if let Some(mut list) = strict::optional(&mut tbs, 0xa3).ok_or(malformed)? {
                certificate.read_extensions(sequence(&mut list, malformed)?.content)?;
            }
        }
        certificate.signature = strict::bits(&mut fields).ok_or("x509: malformed signature")?;
        if !input.is_empty() {
            return Err("x509: trailing data".into());
        }
        Ok(certificate)
    }

    fn read_extensions(&mut self, mut list: &[u8]) -> Result<(), String> {
        let mut found: Vec<(&[u8], bool, &[u8])> = Vec::new();
        while !list.is_empty() {
            let mut fields = sequence(&mut list, "x509: malformed extension")?.content;
            let malformed = |field: &str| format!("x509: malformed extension {field} field");
            let id = strict::oid(&mut fields).ok_or_else(|| malformed("OID"))?;
            let critical = match fields.first() {
                Some(&asn1::BOOLEAN) => strict::boolean(&mut fields),
                _ => Some(false),
            };
            let critical = critical.ok_or_else(|| malformed("critical"))?;
            let value = strict::element(&mut fields, asn1::OCTET_STRING);
            let value = value.ok_or_else(|| malformed("value"))?;
            if found.iter().any(|(earlier, ..)| *earlier == id) {
                let id = dotted(id);
                return Err(format!(
                    "x509: certificate contains duplicate extension with OID \"{id}\""
                ));
            }
            found.push((id, critical, value));
        }
        for (id, critical, value) in found {
            let handled = self.read_extension(id, critical, value)?;
            self.unhandled |= critical && !handled;
        }
        Ok(())
    }

    /// One case of Go's `processExtensions`. Answers whether it is one this
    /// understands.
    fn read_extension(
        &mut self,
        id: &[u8],
        critical: bool,
        mut value: &[u8],
    ) -> Result<bool, String> {
        if id == AUTHORITY_INFORMATION {
            if critical {
                return Err("x509: authority info access incorrectly marked critical".into());
            }
            check_information(value).ok_or("x509: invalid authority info access")?;
            return Ok(true);
        }
        let number = match id.strip_prefix(EXTENSION) {
            Some(&[number]) => number,
            _ => return Ok(false),
        };
        let value = &mut value;
        match number {
            14 => {
                if critical {
                    let refusal = "x509: subject key identifier incorrectly marked critical";
                    return Err(refusal.into());
                }
                let id = strict::element(value, asn1::OCTET_STRING);
                self.subject_key_id = id.ok_or("x509: invalid subject key identifier")?.to_vec();
            }
            15 => {
                let content = strict::element(value, asn1::BIT_STRING);
                let content = content.filter(|content| asn1::bits(content).is_ok());
                let content = content.ok_or("x509: invalid key usage")?;
                self.key_usage = content.get(1).copied().unwrap_or(0);
            }
            17 => {
                let (names, others) = self.read_names(value)?;
                self.alternatives = Some(names.to_vec());
                return Ok(others || !self.dns_names.is_empty() || !self.addresses.is_empty());
            }
            19 => {
                let read = |value: &mut &[u8]| {
                    let mut fields = strict::element(value, asn1::SEQUENCE)?;
                    let is = match fields.first() {
                        Some(&asn1::BOOLEAN) => strict::boolean(&mut fields)?,
                        _ => false,
                    };
                    let below = match fields.first() {
                        Some(&asn1::INTEGER) => {
                            Some(small(strict::natural(&mut fields)?).filter(|&n| n >= 0)?)
                        }
                        _ => None,
                    };
                    Some((is, below))
                };
                self.authority = Some(read(value).ok_or("x509: invalid basic constraints")?);
            }
            30 => {
                self.constrained = true;
                return check_name_constraints(value);
            }
            31 => check_revocation_points(value)?,
            32 => {
                check_policies(value).ok_or("x509: invalid certificate policies")?;
            }
            33 => {
                self.constrained = true;
                check_policy_mappings(value).ok_or("x509: invalid policy mappings extension")?;
            }
            35 => {
                if critical {
                    let refusal = "x509: authority key identifier incorrectly marked critical";
                    return Err(refusal.into());
                }
                let invalid = "x509: invalid authority key identifier";
                let mut fields = sequence(value, invalid)?.content;
                let id = strict::optional(&mut fields, 0x80).ok_or(invalid)?;
                self.authority_key_id = id.unwrap_or_default().to_vec();
            }
            36 => {
                let invalid = "x509: invalid policy constraints extension";
                let mut fields = sequence(value, invalid)?.content;
                for tag in [0x80, 0x81] {
                    if let Some(number) = strict::optional(&mut fields, tag).ok_or(invalid)? {
                        small(number).ok_or(invalid)?;
                        self.constrained = true;
                    }
                }
            }
            37 => {
                let invalid = "x509: invalid extended key usages";
                let mut list = sequence(value, invalid)?.content;
                while !list.is_empty() {
                    let usage = strict::oid(&mut list).ok_or(invalid)?;
                    self.usages.push(usage.to_vec());
                }
            }
            54 => {
                strict::integer(value)
                    .and_then(small)
                    .ok_or("x509: invalid inhibit any policy extension")?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Go's `parseSANExtension`. Answers the SEQUENCE's content, and whether
    /// it has a name of a kind that is not kept.
    fn read_names<'a>(&mut self, value: &mut &'a [u8]) -> Result<(&'a [u8], bool), String> {
        let content = sequence(value, "x509: invalid subject alternative names")?.content;
        let (mut list, mut others) = (content, false);
        while !list.is_empty() {
            let name = strict::any(&mut list).ok_or("x509: invalid subject alternative name")?;
            let text = || {
                let text = String::from_utf8(name.content.to_vec()).ok();
                text.filter(|text| text.is_ascii())
            };
            match name.tag {
                0x81 => {
                    text().ok_or("x509: SAN rfc822Name is malformed")?;
                    others = true;
                }
                0x82 => {
                    let name = text().ok_or("x509: SAN dNSName is malformed")?;
                    self.dns_names.push(name);
                }
                0x86 => {
                    text().ok_or("x509: SAN uniformResourceIdentifier is malformed")?;
                    others = true;
                }
                0x87 => {
                    let address = match name.content.len() {
                        4 => <[u8; 4]>::try_from(name.content).map(IpAddr::from),
                        16 => <[u8; 16]>::try_from(name.content).map(IpAddr::from),
                        length => {
                            let refusal = "x509: cannot parse IP address of length";
                            return Err(format!("{refusal} {length}"));
                        }
                    };
                    let address = address.map_err(|refusal| refusal.to_string())?;
                    if address.to_canonical() != address {
                        let refusal = "x509: SAN iPAddress contains IPv4-mapped IPv6 address";
                        return Err(refusal.into());
                    }
                    self.addresses.push(address);
                }
                _ => {}
            }
        }
        Ok((content, others))
    }

    /// The certificate as DER.
    pub fn der(&self) -> &[u8] {
        &self.raw
    }

    /// The name of who issued it, as DER.
    pub fn issuer(&self) -> &[u8] {
        &self.raw_issuer
    }

    /// `certInfo` of internal/stdhttp: its subject, issuer, serial number,
    /// validity in nanoseconds from 1970, and the DNS names it is for.
    pub fn info(&self) -> Vec<String> {
        let mut parts = vec![
            self.subject.to_string(),
            self.issuer.to_string(),
            self.serial.to_string(),
            self.not_before.instant.to_string(),
            self.not_after.instant.to_string(),
        ];
        parts.extend(self.dns_names.iter().cloned());
        parts
    }

    /// The hash of the certificate that RFC 5929 binds a channel to, or the
    /// name of its signature's algorithm when that names no hash.
    pub fn end_point(&self) -> Result<Vec<u8>, &'static str> {
        match self.algorithm {
            None => Err("0"),
            Some(algorithm) => match algorithm.hashed {
                Hashed::Nothing => Err(algorithm.name),
                Hashed::Insecure => Ok(Hash::Sha256.digest(&self.raw)),
                Hashed::With(hash) => Ok(hash.digest(&self.raw)),
            },
        }
    }

    /// The kind of its key, or `None` when it is one that signs nothing here.
    pub fn key_kind(&self) -> Option<signatures::KeyKind> {
        signatures::kind_of_public(self.key.as_ref()?).ok()
    }
}

/// A SEQUENCE, or the refusal.
fn sequence<'a>(fields: &mut &'a [u8], refusal: &str) -> Result<strict::Item<'a>, String> {
    let item = strict::any(fields).filter(|item| item.tag == asn1::SEQUENCE);
    item.ok_or_else(|| refusal.into())
}

/// The key of a certificate, or `None` when Go does not know its algorithm.
fn public_key(mut fields: &[u8]) -> Result<Option<PublicKey>, String> {
    let malformed = "x509: malformed public key algorithm identifier";
    let (algorithm, parameters) = identifier(sequence(&mut fields, malformed)?.content)?;
    let key = strict::bits(&mut fields).ok_or("x509: malformed subjectPublicKey")?;
    let known = [keys::RSA, keys::DSA, keys::ECDSA, keys::ED25519].contains(&algorithm)
        || keys::ML_DSA.iter().any(|(named, _)| *named == algorithm);
    known
        .then(|| keys::public_key(algorithm, parameters, key))
        .transpose()
}

fn check_information(mut value: &[u8]) -> Option<()> {
    let mut list = strict::element(&mut value, asn1::SEQUENCE)?;
    while !list.is_empty() {
        let mut fields = strict::element(&mut list, asn1::SEQUENCE)?;
        strict::oid(&mut fields)?;
        strict::optional(&mut fields, 0x86)?;
    }
    Some(())
}

/// Whether it is one Go checks a chain by, which one that names nothing but
/// kinds Go does not know is not.
fn check_name_constraints(value: &mut &[u8]) -> Result<bool, String> {
    let invalid = "x509: invalid NameConstraints extension";
    let mut fields = sequence(value, invalid)?.content;
    let permitted = strict::optional(&mut fields, 0xa0).ok_or(invalid)?;
    let excluded = strict::optional(&mut fields, 0xa1).ok_or(invalid)?;
    if !fields.is_empty() || !value.is_empty() {
        return Err(invalid.into());
    }
    let lists = [permitted, excluded].map(Option::unwrap_or_default);
    if lists.iter().all(|list| list.is_empty()) {
        return Err("x509: empty name constraints extension".into());
    }
    let mut handled = true;
    for mut list in lists {
        while !list.is_empty() {
            let mut fields = sequence(&mut list, invalid)?.content;
            let name = strict::any(&mut fields).ok_or(invalid)?;
            handled &= matches!(name.tag, 0x81 | 0x82 | 0x86 | 0x87);
        }
    }
    Ok(handled)
}

fn check_revocation_points(value: &mut &[u8]) -> Result<(), String> {
    let mut list = sequence(value, "x509: invalid CRL distribution points")?.content;
    let check = |list: &mut &[u8]| {
        let mut fields = strict::element(list, asn1::SEQUENCE)?;
        if let Some(mut name) = strict::optional(&mut fields, 0xa0)? {
            let mut names = strict::element(&mut name, 0xa0)?;
            while names.first() == Some(&0x86) {
                strict::any(&mut names)?;
            }
        }
        Some(())
    };
    while !list.is_empty() {
        check(&mut list).ok_or("x509: invalid CRL distribution point")?;
    }
    Ok(())
}

fn check_policies(value: &mut &[u8]) -> Option<()> {
    let mut list = strict::element(value, asn1::SEQUENCE)?;
    let mut seen = Vec::new();
    while !list.is_empty() {
        let mut fields = strict::element(&mut list, asn1::SEQUENCE)?;
        let oid = strict::element(&mut fields, asn1::OID)?;
        // Each number begins with a digit that is not 0, and the last ends.
        let begins = |at: usize| at == 0 || oid[at - 1] & 0x80 == 0;
        let padded = (0..oid.len()).any(|at| oid[at] == 0x80 && begins(at));
        if seen.contains(&oid) || padded || oid.last()? & 0x80 != 0 {
            return None;
        }
        seen.push(oid);
    }
    Some(())
}

fn check_policy_mappings(value: &mut &[u8]) -> Option<()> {
    let mut list = strict::element(value, asn1::SEQUENCE)?;
    while !list.is_empty() {
        let mut fields = strict::element(&mut list, asn1::SEQUENCE)?;
        strict::element(&mut fields, asn1::OID)?;
        strict::element(&mut fields, asn1::OID)?;
    }
    Some(())
}

/// A certificate, those that lead from it to a root, and its private key.
pub struct KeyPair {
    /// Each as DER, the first one's own.
    pub chain: Vec<Vec<u8>>,
    pub leaf: Arc<Certificate>,
    /// PKCS #8.
    pub key: Vec<u8>,
}

/// The kinds of the blocks of `text` that are not wanted, up to one that is
/// for a key and to the end for certificates, with those that are.
fn blocks(text: &[u8], wanted: fn(&[u8]) -> bool, all: bool) -> (Vec<Vec<u8>>, Vec<String>) {
    let (mut found, mut skipped, mut rest) = (Vec::new(), Vec::new(), text);
    while let Some((block, after)) = pem::decode(rest) {
        rest = after;
        if !wanted(&block.kind) {
            skipped.push(String::from_utf8_lossy(&block.kind).into_owned());
            continue;
        }
        found.push(block.bytes);
        if !all {
            break;
        }
    }
    (found, skipped)
}

impl KeyPair {
    /// Go's `tls.X509KeyPair`.
    pub fn from_pem(certificates: &[u8], key: &[u8]) -> Result<KeyPair, Refusal> {
        let (chain, skipped) = blocks(certificates, |kind| kind == CERTIFICATE.as_bytes(), true);
        let Some(first) = chain.first() else {
            return Err(match &skipped[..] {
                [] => "tls: failed to find any PEM data in certificate input".into(),
                [one] if one.ends_with("PRIVATE KEY") => {
                    "tls: failed to find certificate PEM data in certificate input, but did \
                     find a private key; PEM inputs may have been switched"
                        .into()
                }
                _ => format!(
                    "tls: failed to find \"CERTIFICATE\" PEM block in certificate input after \
                     skipping PEM blocks of the following types: [{}]",
                    skipped.join(" ")
                )
                .into(),
            });
        };
        let is_key = |kind: &[u8]| kind == b"PRIVATE KEY" || kind.ends_with(b" PRIVATE KEY");
        let (keys, skipped) = blocks(key, is_key, false);
        let Some(key) = keys.first() else {
            return Err(match &skipped[..] {
                [] => "tls: failed to find any PEM data in key input".into(),
                [one] if one == CERTIFICATE => {
                    "tls: found a certificate rather than a key in the PEM for the private key"
                        .into()
                }
                _ => format!(
                    "tls: failed to find PEM block with type ending in \"PRIVATE KEY\" in key \
                     input after skipping PEM blocks of the following types: [{}]",
                    skipped.join(" ")
                )
                .into(),
            });
        };
        let leaf = Arc::new(Certificate::parse(first)?);
        let key = private_key(key)?;
        let public = match &leaf.key {
            None | Some(PublicKey::Unsupported(Other::Dsa)) => {
                return Err("tls: unknown public key algorithm".into())
            }
            Some(PublicKey::Unsupported(other)) => return Err(unsupported(other.public())),
            Some(public) => public,
        };
        if let PrivateKey::Unsupported(other) = &key {
            return Err(unsupported(other.private()));
        }
        let own = key.public()?;
        if std::mem::discriminant(&own) != std::mem::discriminant(public) {
            return Err("tls: private key type does not match public key type".into());
        }
        if own != *public {
            return Err("tls: private key does not match public key".into());
        }
        let key = key.to_der()?;
        Ok(KeyPair { chain, leaf, key })
    }
}

fn unsupported(key: String) -> Refusal {
    Refusal::Unsupported(format!("a certificate's key: {key}"))
}

/// Go's `parsePrivateKey` of `crypto/tls`.
fn private_key(der: &[u8]) -> Result<PrivateKey, String> {
    let key = keys::private_from_pkcs8(der).or_else(|refusal| {
        keys::private_from_pkcs1(der)
            .or_else(|_| keys::private_from_sec1(None, der))
            .map_err(|_| format!("tls: failed to parse private key: {refusal}"))
    })?;
    match &key {
        PrivateKey::Unsupported(Other::X25519) => {
            Err("tls: found unknown private key type in PKCS#8 wrapping".into())
        }
        _ => Ok(key),
    }
}

const CERTIFICATE: &str = "CERTIFICATE";

/// `host.test_certificate`: a certificate a test server has, which is its own
/// authority, and its key, each as PEM. `now` is in nanoseconds from 1970.
pub fn test_certificate(now: i64, random: &mut dyn CryptoRng) -> Result<[String; 2], String> {
    let private = signatures::generate_ecdsa(signatures::KeyKind::EcdsaP256, random)?;
    let key = keys::private_from_pkcs8(&private)?;
    let PrivateKey::Ecdsa { curve, scalar } = &key else {
        return Err("tls: a new key is not ECDSA".into());
    };
    let public = key.public()?.to_der()?;

    let hour = 3_600_000_000_000;
    let at = |nanos: i64| {
        let at = Naive::from_nanos(&Int::from(nanos));
        let digits = |text: String| text.replace(['-', ':'], "");
        let (date, time) = (digits(at.date.to_string()), digits(at.time.to_string()));
        let text = format!("{}{}Z", date.get(2..).unwrap_or_default(), &time[..6]);
        asn1::write(TIME, text.as_bytes())
    };
    let name = asn1::write_sequence(&[asn1::write(
        0x31,
        &asn1::write_sequence(&[
            asn1::write(asn1::OID, &[0x55, 0x04, ORGANIZATION]),
            asn1::write(0x13, b"Nomi test server"),
        ]),
    )]);
    let extension = |number: u8, critical: bool, value: Vec<u8>| {
        asn1::write_sequence(&[
            asn1::write(asn1::OID, &[EXTENSION, &[number]].concat()),
            match critical {
                true => asn1::write(asn1::BOOLEAN, &[0xff]),
                false => Vec::new(),
            },
            asn1::write(asn1::OCTET_STRING, &value),
        ])
    };
    let truth = asn1::write(asn1::BOOLEAN, &[0xff]);
    let extensions = asn1::write_sequence(&[
        // The two low bits of the last byte are no part of it.
        extension(
            15,
            true,
            asn1::write(
                asn1::BIT_STRING,
                &[2, DIGITAL_SIGNATURE | CERTIFICATE_SIGNING],
            ),
        ),
        extension(
            37,
            false,
            asn1::write_sequence(&[asn1::write(asn1::OID, Usage::Server.oid())]),
        ),
        extension(19, true, asn1::write_sequence(&[truth])),
        extension(
            14,
            false,
            asn1::write(asn1::OCTET_STRING, &sha2::Sha256::digest(&public)[..20]),
        ),
        extension(
            17,
            false,
            asn1::write_sequence(&[
                asn1::write(0x82, b"localhost"),
                asn1::write(0x87, &[127, 0, 0, 1]),
                asn1::write(0x87, &std::net::Ipv6Addr::LOCALHOST.octets()),
            ]),
        ),
    ]);
    let algorithm =
        asn1::write_sequence(&[asn1::write(asn1::OID, b"\x2a\x86\x48\xce\x3d\x04\x03\x02")]);
    let signed = asn1::write_sequence(&[
        asn1::write(0xa0, &asn1::write_int(2)),
        asn1::write_int(now),
        algorithm.clone(),
        name.clone(),
        asn1::write_sequence(&[at(now - hour), at(now + 24 * hour)]),
        name,
        public,
        asn1::write(0xa3, &extensions),
    ]);
    let signature = signatures::sign(&private, signatures::ECDSA_SHA256_DER, &signed, random)?;
    let certificate = asn1::write_sequence(&[signed, algorithm, asn1::write_bits(&signature)]);
    Ok([
        pem::encode(CERTIFICATE, &certificate),
        pem::encode("EC PRIVATE KEY", &keys::write_sec1(*curve, scalar, true)?),
    ])
}
