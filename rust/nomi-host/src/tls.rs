//! `std::tls`: a certificate with its key, the configuration of either side of
//! a connection, and what is known of one once its handshake is done (Go's
//! crypto/tls).
//!
//! `nomi_crypto::x509` reads and checks certificates as Go does, and rustls
//! speaks TLS with ring's ciphers (`session`). Where there is no ring, which
//! is a module in a browser or on a WASI host, `session` is `tls/none.rs`,
//! and whatever would open a connection is unsupported.

use std::io::{Error, ErrorKind};
#[cfg(not(target_family = "wasm"))]
use std::sync::OnceLock;

use nomi_crypto::x509::{self, Chain, KeyPair, Pool, Refusal};
use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, Operation, Turn};
use crate::connection::{answer, conn, parts, Conn, Line};
use crate::http::cipher_suite_name;
use crate::value::{Answer, Tried};
use crate::writers::Writer;
use crate::{argument, fault, Acting, Context, Reply};

#[cfg_attr(target_family = "wasm", path = "tls/none.rs")]
mod session;

#[cfg(not(target_family = "wasm"))]
pub(crate) use session::Secure;
pub(crate) use session::Shaking;

/// The name and the fields of a `tls.Error`.
type Parts = Vec<String>;

fn unfit(why: impl Into<String>) -> Parts {
    vec!["Certificate".to_owned(), why.into()]
}

/// `http/host`'s `Certificate`: a chain, and the key of its first.
pub(crate) struct Certificate(KeyPair);

impl Opaque for Certificate {
    fn type_name(&self) -> &str {
        "http/host.Certificate"
    }
}

/// What a file holds, or what Go says of one that is not read.
fn file(path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;

    let says = |did: &str, error: Error| format!("{did} {path}: {}", crate::system::words(&error));
    let mut file = std::fs::File::open(path).map_err(|error| says("open", error))?;
    let mut octets = Vec::new();
    let read = file.read_to_end(&mut octets);
    read.map(|_| octets).map_err(|error| says("read", error))
}

fn certificate(certificates: &[u8], key: &[u8]) -> Result<Reply, Halt> {
    answer(Tried(match KeyPair::from_pem(certificates, key) {
        Ok(pair) => Ok(Shared::new(Certificate(pair))),
        Err(Refusal::Invalid { text, .. }) => Err(unfit(text)),
        Err(Refusal::Unsupported(what)) => return Err(Halt::unsupported(what)),
    }))
}

/// Whose certificates are trusted.
#[derive(Clone)]
enum Roots {
    /// Those the machine trusts.
    System,
    #[cfg_attr(target_family = "wasm", allow(dead_code))] // No peer is checked there.
    Own(Shared<Pool>),
}

/// `http/host`'s `TlsConfig`: Go's `tls.Config` for one side.
pub(crate) struct TlsConfig {
    asks: Asks,
    certificates: Vec<Shared<Certificate>>,
    /// What rustls has of it, which holds the sessions that a later
    /// connection resumes.
    #[cfg(not(target_family = "wasm"))]
    made: OnceLock<session::Made>,
}

/// What a program asks of TLS. In WebAssembly it asks too, and what is wrong of
/// it is said, but no connection comes of it.
#[derive(Clone)]
#[cfg_attr(target_family = "wasm", allow(dead_code))]
struct Asks {
    is_server: bool,
    roots: Roots,
    name: String,
    /// Whether a server is taken for who it says it is.
    insecure: bool,
    protocols: Vec<String>,
    /// The oldest and the newest version, 10 to 13.
    versions: (i64, i64),
    /// The suites and the curves it names, if any.
    suites: Option<Vec<u16>>,
    curves: Vec<String>,
    tickets: bool,
    /// How many sessions a client keeps.
    sessions: usize,
    renegotiates: bool,
    /// Go's `ClientAuthType`.
    client_auth: i64,
    certificate_for: Option<Value>,
    verify: Option<Value>,
    key_log: Option<Shared<Writer>>,
}

impl Opaque for TlsConfig {
    fn type_name(&self) -> &str {
        "http/host.TlsConfig"
    }
}

impl TlsConfig {
    /// What Go's client has unless it is told otherwise.
    pub(crate) fn usual() -> Shared<TlsConfig> {
        TlsConfig::of(
            Asks {
                is_server: false,
                roots: Roots::System,
                name: String::new(),
                insecure: false,
                protocols: Vec::new(),
                versions: (12, 13),
                suites: None,
                curves: Vec::new(),
                tickets: true,
                sessions: 0,
                renegotiates: false,
                client_auth: 0,
                certificate_for: None,
                verify: None,
                key_log: None,
            },
            Vec::new(),
        )
    }

    fn of(asks: Asks, certificates: Vec<Shared<Certificate>>) -> Shared<TlsConfig> {
        Shared::new(TlsConfig {
            asks,
            certificates,
            #[cfg(not(target_family = "wasm"))]
            made: OnceLock::new(),
        })
    }

    /// The protocols it names.
    pub(crate) fn protocols(&self) -> Vec<String> {
        self.asks.protocols.clone()
    }

    /// The protocols that HTTP is spoken by with it, in either version.
    pub(crate) fn http_protocols(&self, http1: bool, http2: bool) -> Vec<String> {
        let mut protocols = self.asks.protocols.clone();
        for (name, is_on) in [("h2", http2), ("http/1.1", http1)] {
            match is_on {
                true if protocols.iter().any(|own| own == name) => {}
                true => protocols.push(name.to_owned()),
                false => protocols.retain(|own| own != name),
            }
        }
        protocols
    }
}

/// The version `at` names, or `other` when it names none.
fn version(a: &[Value], at: usize, other: i64) -> Result<i64, Halt> {
    let version = argument::<&Int>(a, at)?.saturated();
    Ok(match version {
        10..=13 => version,
        _ => other,
    })
}

fn roots(a: &[Value]) -> Result<Result<Roots, Parts>, Halt> {
    let mut pool = Pool::default();
    Ok(match argument::<&Int>(a, 1)?.saturated() {
        1 => match pool.add_pem(argument::<&str>(a, 2)?.as_bytes()) {
            true => Ok(Roots::Own(Shared::new(pool))),
            false => Err(unfit("the roots' PEM text holds no certificate")),
        },
        2 => {
            for path in argument::<Vec<&str>>(a, 3)? {
                match file(path) {
                    Err(why) => return Ok(Err(unfit(why))),
                    Ok(text) if pool.add_pem(&text) => {}
                    Ok(_) => return Ok(Err(unfit(format!("{path} holds no PEM certificate")))),
                }
            }
            Ok(Roots::Own(Shared::new(pool)))
        }
        _ => Ok(Roots::System),
    })
}

fn config(a: &[Value]) -> Result<Reply, Halt> {
    let roots = match roots(a)? {
        Ok(roots) => roots,
        Err(why) => return answer(Tried::<(), _>(Err(why))),
    };
    let int = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let owned = |at| {
        let texts: Vec<&str> = argument(a, at)?;
        Ok::<_, Halt>(texts.into_iter().map(str::to_owned).collect::<Vec<_>>())
    };
    let suite = |id: &Int| {
        let number = id.as_i64().and_then(|id| u16::try_from(id).ok());
        number.ok_or_else(|| {
            let name = cipher_suite_name(id);
            fault(format!(
                "tls: cipher suite {name} is past a suite ID's 16 bits, 0x0000 to 0xFFFF"
            ))
        })
    };
    let suites: Vec<&Int> = argument(a, 9)?;
    let suites = match argument(a, 10)? {
        true => Some(suites.into_iter().map(suite).collect::<Result<_, _>>()?),
        false => None,
    };
    let hook = |at| {
        let is_set = argument::<bool>(a, at + 1)?;
        let function = is_set.then(|| argument::<&Value>(a, at)).transpose()?;
        Ok::<_, Halt>(function.cloned())
    };
    let asks = Asks {
        is_server: argument(a, 0)?,
        roots,
        name: argument::<&str>(a, 4)?.to_owned(),
        insecure: argument(a, 5)?,
        protocols: owned(6)?,
        versions: (version(a, 7, 12)?, version(a, 8, 13)?),
        suites,
        curves: if argument(a, 12)? {
            owned(11)?
        } else {
            Vec::new()
        },
        tickets: argument(a, 13)?,
        sessions: usize::try_from(int(14)?).unwrap_or(0),
        renegotiates: int(15)? != 0,
        client_auth: int(16)?,
        certificate_for: hook(17)?,
        verify: hook(19)?,
        key_log: match argument(a, 22)? {
            true => Some(argument(a, 21)?),
            false => None,
        },
    };
    answer(Tried::<_, ()>(Ok(TlsConfig::of(asks, Vec::new()))))
}

/// What is known of a connection when its handshake is done.
pub(crate) struct Facts {
    is_server: bool,
    version: i64,
    resumed: bool,
    suite: u16,
    curve: &'static str,
    protocol: String,
    name: String,
    /// The certificate this side showed.
    own: Option<Shared<Certificate>>,
    peers: Chain,
    /// The ways from the peer's certificate to a root.
    chains: Vec<Chain>,
    renegotiates: bool,
}

fn told(chain: &Chain) -> Vec<String> {
    chain.iter().map(|one| one.info().join("\n")).collect()
}

impl Facts {
    /// Whether both ends agreed on HTTP/2.
    pub(crate) fn is_http2(&self) -> bool {
        self.protocol == "h2"
    }

    /// The parts of a connection's state.
    fn listed(&self, is_complete: bool) -> Vec<Vec<String>> {
        let own = self.own.as_ref().map(|own| own.0.leaf.info());
        let mut parts = vec![
            vec![
                self.version.to_string(),
                is_complete.to_string(),
                self.resumed.to_string(),
                self.suite.to_string(),
                self.curve.to_owned(),
                self.protocol.clone(),
                self.name.clone(),
            ],
            own.unwrap_or_default(),
            told(&self.peers),
        ];
        parts.extend(self.chains.iter().map(told));
        parts
    }

    pub(crate) fn parts(&self) -> Vec<Vec<String>> {
        self.listed(true)
    }

    /// Why `host` is not who the server showed itself to be, or nothing.
    fn verify_host(&self, host: &str) -> String {
        let why = match (&self.peers[..], self.is_server) {
            (_, true) => Err("tls: VerifyHostname called on TLS server connection".to_owned()),
            ([peer, ..], _) if !self.chains.is_empty() => peer.verify_host(host),
            _ => Err("tls: handshake did not verify certificate chain".to_owned()),
        };
        why.err().unwrap_or_default()
    }

    /// The hash of the server's certificate that `tls-server-end-point` is.
    fn end_point(&self) -> Result<Bytes, String> {
        let server = match self.is_server {
            true => self.own.as_ref().map(|own| &own.0.leaf),
            false => self.peers.first(),
        };
        let server = server.ok_or("the server presented no certificate")?;
        let hash = server.end_point().map_err(|algorithm| {
            format!(
                "the server's certificate is signed with {algorithm}, which names no hash for \
                 tls-server-end-point"
            )
        });
        Ok(Bytes::from(&hash?[..]))
    }

    /// Why no keys of a program's own come from the connection, if none do.
    fn withholds(&self, label: &str, context: Option<&[u8]>) -> Option<String> {
        const RESERVED: [&str; 4] = [
            "client finished",
            "server finished",
            "master secret",
            "key expansion",
        ];
        if self.renegotiates {
            let why = "ExportKeyingMaterial is unavailable when renegotiation is enabled";
            return Some(format!("crypto/tls: {why}"));
        }
        if self.version == 13 {
            return None;
        }
        if RESERVED.contains(&label) {
            let why = "reserved ExportKeyingMaterial label";
            return Some(format!("crypto/tls: {why}: {label}"));
        }
        let is_long = context.is_some_and(|context| context.len() >= 1 << 16);
        is_long.then(|| "crypto/tls: ExportKeyingMaterial context too long".to_owned())
    }
}

/// Why a handshake came to nothing. In WebAssembly there is no handshake, so no
/// one makes any of these.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) enum Broke {
    /// The peer's certificate is not trusted.
    Verification {
        text: String,
        peers: Chain,
    },
    /// What came first is no TLS, and how it begins.
    NotTls {
        why: String,
        starts: [u8; 5],
    },
    /// The connection beneath failed, and its own words for that.
    Line {
        error: Error,
        text: String,
    },
    Other(String),
}

impl Broke {
    /// What Go says of it.
    pub(crate) fn text(&self) -> String {
        match self {
            Broke::Verification { text, .. } => {
                format!("tls: failed to verify certificate: {text}")
            }
            Broke::NotTls { why, .. } => format!("tls: {why}"),
            Broke::Line { text, .. } | Broke::Other(text) => text.clone(),
        }
    }

    /// The parts of an error of TLS.
    pub(crate) fn parts(&self) -> Parts {
        match self {
            Broke::Verification { text, peers } => {
                let mut parts = vec!["Verification".to_owned(), text.clone()];
                parts.extend(told(peers));
                parts
            }
            Broke::NotTls { why, .. } => vec!["NotTls".to_owned(), why.clone()],
            _ => vec!["Handshake".to_owned(), self.text()],
        }
    }

    /// The error of an operation on `address`.
    pub(crate) fn net_parts(&self, operation: &str, address: &str) -> Parts {
        match self {
            Broke::Verification { .. } | Broke::NotTls { .. } => self.parts(),
            Broke::Line { error, text } => parts(operation, address, error, || text.clone()),
            Broke::Other(text) => {
                let parts = ["Other", operation, address, text];
                parts.map(str::to_owned).to_vec()
            }
        }
    }

    pub(crate) fn is_late(&self) -> bool {
        matches!(self, Broke::Line { error, .. } if error.kind() == ErrorKind::TimedOut)
    }
}

/// What a server's client says of itself first: Go's `ClientHelloInfo`, which
/// is a `Handle` to `certificate_for`.
pub(crate) struct Hello {
    config: Shared<TlsConfig>,
    name: String,
    protocols: Vec<String>,
    /// As they are sent, newest first as a rule.
    versions: Vec<u16>,
    suites: Vec<u16>,
    schemes: Vec<u16>,
    curves: Vec<u16>,
    /// The curves of which it sent its share of a key already.
    #[cfg(not(target_family = "wasm"))]
    shares: Vec<u16>,
}

impl Opaque for Hello {
    fn type_name(&self) -> &str {
        "http/host.Handle"
    }
}

/// Takes `count` octets off the front.
#[cfg(not(target_family = "wasm"))]
fn take<'a>(from: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, rest) = from.split_at_checked(count)?;
    *from = rest;
    Some(taken)
}

#[cfg(not(target_family = "wasm"))]
fn number(from: &mut &[u8], octets: usize) -> Option<usize> {
    let digits = take(from, octets)?;
    Some(digits.iter().fold(0, |n, &b| n << 8 | usize::from(b)))
}

/// What comes after its own length, which so many octets write.
#[cfg(not(target_family = "wasm"))]
fn list<'a>(from: &mut &'a [u8], octets: usize) -> Option<&'a [u8]> {
    let count = number(from, octets)?;
    take(from, count)
}

#[cfg(not(target_family = "wasm"))]
fn pairs(octets: &[u8]) -> Vec<u16> {
    let pairs = octets.as_chunks::<2>().0.iter();
    pairs.map(|&pair| u16::from_be_bytes(pair)).collect()
}

/// Go's numbers for the versions 10 to 13.
fn wire_version(version: i64) -> u16 {
    0x0300 + (version - 9) as u16
}

impl Hello {
    /// Reads the message that a handshake begins with, or answers `None`
    /// when it is not one.
    #[cfg(not(target_family = "wasm"))]
    fn parse(config: &Shared<TlsConfig>, message: &[u8]) -> Option<Hello> {
        let mut rest = message;
        if number(&mut rest, 1)? != 1 {
            return None;
        }
        let mut rest = list(&mut rest, 3)?;
        let oldest = number(&mut rest, 2)? as u16;
        take(&mut rest, 32)?;
        list(&mut rest, 1)?;
        let mut hello = Hello {
            config: config.clone(),
            name: String::new(),
            protocols: Vec::new(),
            versions: Vec::new(),
            suites: pairs(list(&mut rest, 2)?),
            schemes: Vec::new(),
            curves: Vec::new(),
            shares: Vec::new(),
        };
        list(&mut rest, 1)?;
        let mut extensions = match rest.is_empty() {
            true => rest,
            false => list(&mut rest, 2)?,
        };
        let text = |octets: &[u8]| String::from_utf8_lossy(octets).into_owned();
        while !extensions.is_empty() {
            let kind = number(&mut extensions, 2)?;
            let mut data = list(&mut extensions, 2)?;
            match kind {
                0 => {
                    let mut names = list(&mut data, 2)?;
                    while !names.is_empty() {
                        let is_host = number(&mut names, 1)? == 0;
                        let name = list(&mut names, 2)?;
                        if is_host {
                            hello.name = text(name);
                        }
                    }
                }
                10 => hello.curves = pairs(list(&mut data, 2)?),
                13 => hello.schemes = pairs(list(&mut data, 2)?),
                16 => {
                    let mut names = list(&mut data, 2)?;
                    while !names.is_empty() {
                        hello.protocols.push(text(list(&mut names, 1)?));
                    }
                }
                51 => {
                    let mut shares = list(&mut data, 2)?;
                    while !shares.is_empty() {
                        hello.shares.push(number(&mut shares, 2)? as u16);
                        list(&mut shares, 2)?;
                    }
                }
                43 => hello.versions = pairs(list(&mut data, 1)?),
                _ => {}
            }
        }
        if hello.versions.is_empty() {
            let known = (10..=13).rev().map(wire_version);
            hello.versions = known.filter(|&version| version <= oldest).collect();
        }
        Some(hello)
    }

    /// The newest version, 10 to 13, that both sides speak.
    fn version(&self) -> Option<i64> {
        let (oldest, newest) = self.config.asks.versions;
        let mut versions = (oldest.max(12)..=newest).rev();
        versions.find(|&version| self.versions.contains(&wire_version(version)))
    }

    /// Which of the curves of a server, the best first, Go chooses.
    #[cfg(not(target_family = "wasm"))]
    fn curve(&self, own: &[u16]) -> Option<u16> {
        if self.version() == Some(12) {
            let mut curves = self.curves.iter().copied();
            return curves.find(|curve| own.contains(curve));
        }
        let both = own.iter().copied();
        let both: Vec<u16> = both.filter(|curve| self.curves.contains(curve)).collect();
        // One whose share is here saves a round trip.
        let shared = both.iter().find(|curve| self.shares.contains(curve));
        shared.or(both.first()).copied()
    }

    /// Why the client cannot use the certificate: Go's
    /// `ClientHelloInfo.SupportsCertificate`.
    fn supports(&self, own: &Certificate) -> Result<(), String> {
        use nomi_crypto::signatures::KeyKind;

        let version = self.version();
        let version = version.ok_or("no mutually supported protocol versions")?;
        let leaf = &own.0.leaf;
        if !self.name.is_empty() {
            leaf.verify_host(&self.name).map_err(|why| {
                format!("certificate is not valid for requested server name: {why}")
            })?;
        }
        // Each curve of a key, and the schemes that sign with it.
        let (curve, own_scheme): (Option<u16>, &[u16]) = match leaf.key_kind() {
            Some(KeyKind::EcdsaP256) => (Some(23), &[0x0403]),
            Some(KeyKind::EcdsaP384) => (Some(24), &[0x0503]),
            Some(KeyKind::EcdsaP521) => (Some(25), &[0x0603]),
            Some(KeyKind::Ed25519) => (None, &[0x0807]),
            Some(KeyKind::Rsa) if version == 13 => (None, &[0x0804, 0x0805, 0x0806]),
            Some(KeyKind::Rsa) => (None, &[0x0804, 0x0805, 0x0806, 0x0401, 0x0501, 0x0601]),
            None => (None, &[]),
        };
        let schemes: &[u16] = match curve {
            // The curve of a key is no part of TLS 1.2's schemes.
            Some(_) if version == 12 => &[0x0403, 0x0503, 0x0603],
            _ => own_scheme,
        };
        if !self.schemes.is_empty() && !schemes.iter().any(|one| self.schemes.contains(one)) {
            let why = "tls: peer doesn't support any of the certificate's signature algorithms";
            return Err(why.to_owned());
        }
        if version == 13 {
            return Ok(());
        }
        let no_curve = "client doesn't support ECDHE, can only use legacy RSA key exchange";
        if !self.curves.is_empty() && !self.curves.iter().any(|id| [29, 23, 24, 25].contains(id)) {
            return Err(no_curve.to_owned());
        }
        if curve.is_some_and(|curve| !self.curves.contains(&curve)) {
            return Err("client doesn't support certificate curve".to_owned());
        }
        let is_ecdsa = leaf.key_kind() != Some(KeyKind::Rsa);
        let is_named = |id: &u16| match &self.config.asks.suites {
            Some(named) => named.contains(id),
            None => true,
        };
        let mut fits = session::suites(is_ecdsa).iter().filter(|id| is_named(id));
        match fits.any(|id| self.suites.contains(id)) {
            true => Ok(()),
            false => Err(
                "client doesn't support any cipher suites compatible with the certificate"
                    .to_owned(),
            ),
        }
    }

    fn listed(&self) -> Vec<Vec<String>> {
        let known = (10..=13).map(|version| (wire_version(version), version));
        let known: Vec<(u16, i64)> = known.collect();
        let versions = self.versions.iter().filter_map(|sent| {
            let version = known.iter().find(|(wire, _)| wire == sent)?.1;
            Some(version.to_string())
        });
        vec![
            vec![self.name.clone()],
            self.protocols.clone(),
            versions.collect(),
            self.suites.iter().map(u16::to_string).collect(),
        ]
    }
}

/// `tls_client` and `tls_server`: a handshake over a connection that is open.
struct Wraps(Shaking);

impl Operation for Wraps {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let waker = cx.waker();
        Ok(match self.0.go(cx, &waker, answer)? {
            Turn::Wait(wants) => Turn::Wait(wants),
            Turn::Done(done) => {
                let done = done.map(Conn::over).map_err(|broke| broke.parts());
                Turn::Done(Tried(done).answer())
            }
        })
    }
}

/// The most keying material that is given out at once.
const MOST_EXPORTED: i64 = 1 << 16;

const NOT_TLS: &str = "the connection is not TLS";

/// The TLS state of a connection, if it has one.
/// What a tracer is told of a handshake that is over.
pub(crate) fn shaken(done: Result<&Line, &str>) -> Vec<Vec<String>> {
    let event = |why: &str| vec!["TlsDone".to_owned(), why.to_owned()];
    match done {
        Ok(line) => [vec![event("")], state(line).unwrap_or_default()].concat(),
        // Go's state of no connection.
        Err(why) => {
            let nothing = ["0", "false", "false", "0", "", "", ""];
            let nothing = nothing.map(str::to_owned).to_vec();
            vec![event(why), nothing, Vec::new(), Vec::new()]
        }
    }
}

pub(crate) fn state(line: &Line) -> Option<Vec<Vec<String>>> {
    line.tls.as_ref().map(|facts| facts.parts())
}

fn export(a: &[Value]) -> Result<Result<Bytes, String>, Halt> {
    let line = &conn(a)?.line;
    let Some(facts) = &line.tls else {
        return Ok(Err(NOT_TLS.to_owned()));
    };
    let (label, length): (&str, &Int) = (argument(a, 1)?, argument(a, 4)?);
    let context = argument::<bool>(a, 3)?.then(|| argument::<&[u8]>(a, 2));
    let context = context.transpose()?;
    let count = length.saturated();
    if count > MOST_EXPORTED {
        return Ok(Err(format!(
            "at most {MOST_EXPORTED} bytes of keying material are exported, got {length}"
        )));
    }
    if let Some(why) = facts.withholds(label, context) {
        return Ok(Err(why));
    }
    let count = usize::try_from(count).unwrap_or(0);
    let made = line.on(|wire| wire.export(label.as_bytes(), context, count));
    Ok(match made {
        Ok(octets) => Ok(Bytes::from(&octets[..])),
        Err(error) => Err(line.says("export", &error)),
    })
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.certificate_from_pem" => |_, a| {
            let [text, key]: [&str; 2] = [argument(a, 0)?, argument(a, 1)?];
            certificate(text.as_bytes(), key.as_bytes())
        },
        "http/host.certificate_load" => |_, a| {
            let (certificates, key): (&str, &str) = (argument(a, 0)?, argument(a, 1)?);
            match file(certificates).and_then(|text| Ok([text, file(key)?])) {
                Ok([certificates, key]) => certificate(&certificates, &key),
                Err(why) => answer(Tried::<(), _>(Err(unfit(why)))),
            }
        },
        "http/host.certificate_info" => |_, a| {
            let own: Shared<Certificate> = argument(a, 0)?;
            answer(own.0.leaf.info())
        },
        "http/host.test_certificate" => |_, _| {
            let made = x509::test_certificate(
                crate::connection::wall_clock(),
                &mut crate::random::machine(),
            );
            answer(made.map_err(fault)?.to_vec())
        },
        "http/host.tls_config" => |_, a| config(a),
        "http/host.tls_with_certificate" => |_, a| {
            let config: Shared<TlsConfig> = argument(a, 0)?;
            let mut certificates = config.certificates.clone();
            certificates.push(argument(a, 1)?);
            answer(TlsConfig::of(config.asks.clone(), certificates))
        },
        "http/host.tls_client" => |cx, a| {
            let (line, config): (_, Shared<TlsConfig>) = (conn(a)?.line.clone(), argument(a, 1)?);
            let protocols = config.protocols();
            begin(cx, Wraps(Shaking::client(line, &config, "", protocols)?))
        },
        "http/host.tls_server" => |cx, a| {
            let (line, config): (_, Shared<TlsConfig>) = (conn(a)?.line.clone(), argument(a, 1)?);
            let protocols = config.protocols();
            begin(cx, Wraps(Shaking::server(line, &config, protocols)?))
        },
        "http/host.hello_parts" => |_, a| {
            let hello: Shared<Hello> = argument(a, 0)?;
            answer(hello.listed())
        },
        "http/host.hello_supports" => |_, a| {
            let hello: Shared<Hello> = argument(a, 0)?;
            let own: Shared<Certificate> = argument(a, 1)?;
            answer(hello.supports(&own).err().unwrap_or_default())
        },
        "http/host.tls_state_parts" => |_, a| answer(state(&conn(a)?.line)),
        "http/host.tls_export_keying_material" => |_, a| answer(Tried(export(a)?)),
        "http/host.tls_server_end_point" => |_, a| {
            answer(Tried(match &conn(a)?.line.tls {
                Some(facts) => facts.end_point(),
                None => Err(NOT_TLS.to_owned()),
            }))
        },
        "http/host.tls_verify_hostname" => |_, a| match &conn(a)?.line.tls {
            Some(facts) => answer(facts.verify_host(argument(a, 1)?)),
            None => answer(NOT_TLS),
        },
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests;
