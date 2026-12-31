//! TLS over a [`Line`], spoken by rustls with ring's ciphers.
//!
//! [`Shaking`] is a handshake in progress and [`Secure`] is what it comes to,
//! which carries a line of its own. rustls does no reading or writing: it is
//! given each record that has come whole, and what it answers is put on the
//! line beneath.
//!
//! The program's own functions run between two records, before anything more
//! is sent: rustls cannot wait for one (`setup`).

use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Write};
use std::sync::{Arc, Mutex};
use std::task::Waker;

use nomi_crypto::x509::{self, Chain, Usage};
use nomi_rt::{Halt, Shared, Value};

use rustls::client::{ClientConfig, Resumption};
use rustls::pki_types::ServerName;
use rustls::server::{Accepted, Acceptor, ServerConfig};
use rustls::{
    AlertDescription, CipherSuite, ClientConnection, Connection, HandshakeKind, NamedGroup,
    PeerIncompatible, PeerMisbehaved, ProtocolVersion,
};

use super::{Broke, Certificate, Facts, Hello, TlsConfig};
use crate::ask::{Outside, Turn, Wants};
use crate::connection::{Line, Put, Way};
use crate::http1::BadRecord;
use crate::streams::locked;
use crate::value::Arg;
use crate::writers::{Then, Writing};
use crate::Context;

mod setup;

use setup::{hearing, own, Chosen, Heard, Side};
pub(super) use setup::{suites, Made};

/// What a client tells a server that it is reaching: Go's `hostnameInSNI`,
/// which is nothing for an address.
fn told_name(name: &str) -> &str {
    let bare = name
        .strip_prefix('[')
        .and_then(|name| name.strip_suffix(']'));
    let bare = bare.unwrap_or(name);
    let bare = match bare.rsplit_once('%') {
        Some((bare, _)) if !bare.is_empty() => bare,
        _ => bare,
    };
    match bare.parse::<std::net::IpAddr>() {
        Ok(_) => "",
        Err(_) => name.trim_end_matches('.'),
    }
}

fn wired(protocols: &[String]) -> Vec<Vec<u8>> {
    protocols
        .iter()
        .map(|name| name.as_bytes().to_vec())
        .collect()
}

/// Go's words for an alert.
fn alert_text(alert: AlertDescription) -> String {
    let text = match u8::from(alert) {
        0 => "close notify",
        10 => "unexpected message",
        20 => "bad record MAC",
        21 => "decryption failed",
        22 => "record overflow",
        30 => "decompression failure",
        40 => "handshake failure",
        42 => "bad certificate",
        43 => "unsupported certificate",
        44 => "revoked certificate",
        45 => "expired certificate",
        46 => "unknown certificate",
        47 => "illegal parameter",
        48 => "unknown certificate authority",
        49 => "access denied",
        50 => "error decoding message",
        51 => "error decrypting message",
        60 => "export restriction",
        70 => "protocol version not supported",
        71 => "insufficient security level",
        80 => "internal error",
        86 => "inappropriate fallback",
        90 => "user canceled",
        100 => "no renegotiation",
        109 => "missing extension",
        110 => "unsupported extension",
        111 => "certificate unobtainable",
        112 => "unrecognized name",
        113 => "bad certificate status response",
        114 => "bad certificate hash value",
        115 => "unknown PSK identity",
        116 => "certificate required",
        120 => "no application protocol",
        121 => "encrypted client hello required",
        other => return format!("tls: alert({other})"),
    };
    format!("tls: {text}")
}

/// The alert Go sends for a record that it cannot take, without `tls: `.
fn wrong_record(error: &rustls::Error) -> &'static str {
    use rustls::Error;
    match error {
        Error::DecryptError => "bad record MAC",
        Error::PeerSentOversizedRecord => "record overflow",
        Error::InvalidMessage(_) => "error decoding message",
        Error::PeerMisbehaved(_) => "illegal parameter",
        _ => "unexpected message",
    }
}

/// An alert as a record, before there are any keys.
fn alert_record(alert: AlertDescription) -> Vec<u8> {
    vec![21, 3, 3, 0, 2, 2, alert.into()]
}

/// The octets that come of a line, taken apart into records.
#[derive(Default)]
struct Records {
    held: Vec<u8>,
    /// Whether one has come, which says that the peer speaks TLS.
    any: bool,
}

const HEAD: usize = 5;

/// Go's limits on what a record holds, before TLS 1.3 and since.
const MOST: usize = 16_384 + 2048;
const MOST_13: usize = 16_384 + 256;

impl Records {
    /// Reads what has come of the line. `Ok(false)` is its end.
    fn fill(&mut self, line: &Line) -> std::io::Result<bool> {
        let mut chunk = [0; 16 << 10];
        let count = line.read(&mut chunk)?;
        self.held.extend_from_slice(&chunk[..count]);
        Ok(count > 0)
    }

    /// The next record that is whole, or why Go takes nothing for one.
    fn next(&mut self, is_13: bool) -> Result<Option<Vec<u8>>, String> {
        let Some(&[kind, major, minor, high, low]) = self.held.first_chunk::<HEAD>() else {
            return Ok(None);
        };
        if !self.any {
            if kind == 0x80 {
                return Err("unsupported SSLv2 handshake received".to_owned());
            }
            let version = u16::from_be_bytes([major, minor]);
            if !matches!(kind, 21 | 22) || version >= 0x1000 {
                return Err("first record does not look like a TLS handshake".to_owned());
            }
        }
        let count = usize::from(u16::from_be_bytes([high, low]));
        if count > if is_13 { MOST_13 } else { MOST } {
            return Err(format!("oversized record received with length {count}"));
        }
        if self.held.len() < HEAD + count {
            return Ok(None);
        }
        self.any = true;
        Ok(Some(self.held.drain(..HEAD + count).collect()))
    }

    /// Whether the line may end here.
    fn is_between(&self) -> bool {
        self.held.is_empty()
    }
}

/// Gives a session a record.
fn give(session: &mut Connection, record: &[u8]) -> Result<rustls::IoState, rustls::Error> {
    let mut left = record;
    while !left.is_empty() {
        // One that has been told of the end takes no more.
        if !matches!(session.read_tls(&mut left), Ok(1..)) {
            break;
        }
        session.process_new_packets()?;
    }
    session.process_new_packets()
}

/// What a session has to send.
fn sends(session: &mut Connection) -> Vec<u8> {
    let mut octets = Vec::new();
    while session.wants_write() {
        // Memory takes all of it.
        if !matches!(session.write_tls(&mut octets), Ok(1..)) {
            break;
        }
    }
    octets
}

/// What the program is asked in the middle of a handshake.
enum Asked {
    /// Which certificate its client is shown.
    Choice,
    /// Whether it takes the connection.
    Verdict,
    /// To write a line to its log of keys.
    Log(Box<Writing>),
}

enum At {
    /// A server waits for its client to say what it wants.
    Greets(Box<Acceptor>, Vec<u8>),
    /// It knows, and has no certificate to show yet.
    Chooses(Box<Accepted>, Shared<Hello>),
    Speaks(Box<Connection>),
    /// It is over when the peer was told why.
    Fails(Broke),
    Over,
}

/// A handshake in progress.
pub(crate) struct Shaking {
    under: Shared<Line>,
    config: Shared<TlsConfig>,
    /// The host a client is to reach, or what a client calls its server.
    name: String,
    protocols: Vec<String>,
    records: Records,
    at: At,
    put: Option<Put>,
    asked: Option<Asked>,
    /// The lines the log of keys is to have.
    keys: VecDeque<String>,
    chains: Vec<Chain>,
    shown: Option<Shared<Certificate>>,
    /// Whether the program was asked for its verdict.
    is_judged: bool,
    /// The cipher suites that a server's client offers.
    offered: Vec<u16>,
}

impl Shaking {
    fn new(under: Shared<Line>, config: &Shared<TlsConfig>, protocols: Vec<String>) -> Shaking {
        Shaking {
            under,
            config: config.clone(),
            name: String::new(),
            protocols,
            records: Records::default(),
            at: At::Over,
            put: None,
            asked: None,
            keys: VecDeque::new(),
            chains: Vec::new(),
            shown: None,
            is_judged: false,
            offered: Vec::new(),
        }
    }

    /// The client's side over a line. `host` is who it is to reach when the
    /// configuration does not say.
    pub(crate) fn client(
        under: Shared<Line>,
        config: &Shared<TlsConfig>,
        host: &str,
        protocols: Vec<String>,
    ) -> Result<Shaking, Halt> {
        let mut shaking = Shaking::new(under, config, protocols);
        let asks = &config.asks;
        shaking.name = match &*asks.name {
            "" => host.to_owned(),
            name => name.to_owned(),
        };
        let wrong = if shaking.name.is_empty() && !asks.insecure {
            Some("tls: either ServerName or InsecureSkipVerify must be specified in the tls.Config")
        } else if shaking
            .protocols
            .iter()
            .any(|name| name.is_empty() || name.len() > 255)
        {
            Some("tls: invalid NextProtos value")
        } else if asks.versions.0 > asks.versions.1 {
            Some("tls: no supported versions satisfy MinVersion and MaxVersion")
        } else {
            None
        };
        if let Some(why) = wrong {
            shaking.at = At::Fails(Broke::Other(why.to_owned()));
            return Ok(shaking);
        }
        let Side::Client(made) = &config.made()?.side else {
            return Err(Halt::malformed("a server's configuration for a client"));
        };
        let mut made = ClientConfig::clone(made);
        made.alpn_protocols = wired(&shaking.protocols);
        // Go takes the brackets off an address too.
        let bare = shaking.name.trim_start_matches('[').trim_end_matches(']');
        let name = match ServerName::try_from(bare.to_owned()) {
            Ok(name) => name,
            Err(_) => {
                // The peer is not told of one that rustls takes for no name,
                // and no session is kept under it.
                made.enable_sni = false;
                made.resumption = Resumption::disabled();
                ServerName::from(rustls::pki_types::IpAddr::from(
                    std::net::Ipv4Addr::UNSPECIFIED,
                ))
            }
        };
        let made = Arc::new(made);
        let (session, heard) = hearing(&shaking.name, || ClientConnection::new(made, name));
        shaking.heard(heard)?;
        match session {
            Ok(session) => shaking.speak(Connection::Client(session)),
            Err(error) => shaking.at = At::Fails(shaking.broke(&error)),
        }
        Ok(shaking)
    }

    /// The server's side over a line.
    pub(crate) fn server(
        under: Shared<Line>,
        config: &Shared<TlsConfig>,
        protocols: Vec<String>,
    ) -> Result<Shaking, Halt> {
        let mut shaking = Shaking::new(under, config, protocols);
        shaking.at = At::Greets(Box::default(), Vec::new());
        Ok(shaking)
    }

    pub(crate) fn under(&self) -> &Shared<Line> {
        &self.under
    }

    fn put(&mut self, octets: Vec<u8>) {
        if !octets.is_empty() {
            self.put = Some(Put::new(&self.under, octets));
        }
    }

    /// Ends it, once the peer has what there is to tell it.
    fn fail(&mut self, broke: Broke, tells: Vec<u8>) {
        self.put(tells);
        self.at = At::Fails(broke);
    }

    /// Takes up what rustls told of. Answers why it stopped, when that is
    /// this engine's doing.
    fn heard(&mut self, heard: Heard) -> Result<Option<Broke>, Halt> {
        self.keys.extend(heard.keys);
        if !heard.chains.is_empty() {
            self.chains = heard.chains;
        }
        self.shown = heard.shown.or(self.shown.take());
        match heard.halt {
            Some(halt) => Err(halt),
            None => Ok(heard.broke),
        }
    }

    /// Goes on with a session after a step of it.
    fn speak(&mut self, session: Connection) {
        self.at = At::Speaks(Box::new(session));
    }

    /// What Go says of an error of rustls in a handshake.
    fn broke(&self, error: &rustls::Error) -> Broke {
        use rustls::Error;
        Broke::Other(match error {
            Error::AlertReceived(alert) => format!("remote error: {}", alert_text(*alert)),
            Error::NoCertificatesPresented => "tls: client didn't provide a certificate".into(),
            Error::PeerIncompatible(PeerIncompatible::NoCipherSuitesInCommon) => {
                let offered: Vec<_> = self.offered.iter().map(|id| format!("{id:x}")).collect();
                let offered = offered.join(" ");
                let why = "tls: no cipher suite supported by both client and server";
                format!("{why}; client offered: [{offered}]")
            }
            Error::PeerIncompatible(
                PeerIncompatible::NoKxGroupsInCommon
                | PeerIncompatible::NamedGroupsExtensionRequired,
            ) => "tls: no key exchanges supported by both client and server".into(),
            Error::PeerIncompatible(PeerIncompatible::NoSignatureSchemesInCommon) => {
                "tls: peer doesn't support any of the certificate's signature algorithms".into()
            }
            Error::PeerIncompatible(PeerIncompatible::ServerTlsVersionIsDisabledByOurConfig) => {
                let version = match self.config.asks.versions.0 {
                    13 => "303",
                    _ => "304",
                };
                format!("tls: server selected unsupported protocol version {version}")
            }
            Error::PeerMisbehaved(PeerMisbehaved::SelectedUnofferedApplicationProtocol) => {
                "tls: server selected unadvertised ALPN protocol".into()
            }
            Error::PeerMisbehaved(PeerMisbehaved::SelectedUnofferedCipherSuite) => {
                "tls: server chose an unconfigured cipher suite".into()
            }
            Error::PeerMisbehaved(
                PeerMisbehaved::AttemptedDowngradeToTls12WhenTls13IsSupported,
            ) => "tls: downgrade attempt detected, possibly due to a MitM attack or a broken \
                 middlebox"
                .into(),
            Error::DecryptError
            | Error::PeerSentOversizedRecord
            | Error::InvalidMessage(_)
            | Error::InappropriateMessage { .. }
            | Error::InappropriateHandshakeMessage { .. } => {
                format!("local error: tls: {}", wrong_record(error))
            }
            error => format!("tls: {error}"),
        })
    }

    /// The octets of a line that has nothing more to say.
    fn ended(&self) -> Broke {
        Broke::Other(match self.records.is_between() {
            true => "EOF".to_owned(),
            false => "unexpected EOF".to_owned(),
        })
    }

    fn lost(&self, way: &str, error: Error) -> Broke {
        let text = self.under.says(way, &error);
        Broke::Line { error, text }
    }

    /// A server's client has said what it wants. Answers what the program is
    /// asked before it is answered.
    fn greeted(&mut self, accepted: Accepted, message: &[u8]) -> Result<Option<Wants>, Halt> {
        let unread = || Halt::malformed("a ClientHello that rustls reads and this does not");
        let hello = Hello::parse(&self.config, message).ok_or_else(unread)?;
        self.name = hello.name.clone();
        self.offered = hello.suites.clone();
        let refuse = |shaking: &mut Shaking, why: String, alert| {
            shaking.fail(Broke::Other(why), alert_record(alert));
            Ok(None)
        };
        if hello.version().is_none() {
            let versions: Vec<String> = hello.versions.iter().map(|v| format!("{v:x}")).collect();
            let versions = versions.join(" ");
            let why = format!("tls: client offered only unsupported versions: [{versions}]");
            return refuse(self, why, AlertDescription::ProtocolVersion);
        }
        let both = |ours: &String| hello.protocols.contains(ours);
        if !hello.protocols.is_empty() && !self.protocols.iter().any(both) {
            let has = |list: &[String], name: &str| list.iter().any(|one| one == name);
            if has(&self.protocols, "h2") && has(&hello.protocols, "http/1.1") {
                // Go takes such a client for one that names no protocol.
                self.protocols.clear();
            } else if !self.protocols.is_empty() {
                let quoted = hello.protocols.iter();
                let quoted = quoted.map(|name| nomi_text::quote::quote(name.as_bytes()));
                let quoted = quoted.collect::<Vec<_>>().join(" ");
                let why = "tls: client requested unsupported application protocols";
                let why = format!("{why} ([{quoted}])");
                return refuse(self, why, AlertDescription::NoApplicationProtocol);
            }
        }
        let hello = Shared::new(hello);
        self.at = At::Chooses(Box::new(accepted), hello.clone());
        let is_open = self.config.certificates.is_empty() || !hello.name.is_empty();
        match self
            .config
            .asks
            .certificate_for
            .as_ref()
            .filter(|_| is_open)
        {
            Some(function) => {
                self.asked = Some(Asked::Choice);
                let hello = crate::value::Answer::answer(hello);
                Ok(Some(Wants::Call(function.clone(), vec![hello])))
            }
            None => self.choose(None).map(|()| None),
        }
    }

    /// Answers a server's client with the certificate the program chose, or
    /// with one of the configuration's.
    fn choose(&mut self, chosen: Option<Shared<Certificate>>) -> Result<(), Halt> {
        let At::Chooses(accepted, hello) = std::mem::replace(&mut self.at, At::Over) else {
            return Err(Halt::malformed("a certificate for nobody"));
        };
        let config = self.config.clone();
        let chosen = chosen.or_else(|| match &config.certificates[..] {
            [] => None,
            [one] => Some(one.clone()),
            many => {
                let fits = many.iter().find(|one| hello.supports(one).is_ok());
                Some(fits.unwrap_or(&many[0]).clone())
            }
        });
        let Some(chosen) = chosen else {
            let why = "tls: no certificates configured".to_owned();
            self.fail(
                Broke::Other(why),
                alert_record(AlertDescription::UnrecognisedName),
            );
            return Ok(());
        };
        let made = config.made()?;
        let Side::Server(bases) = &made.side else {
            return Err(Halt::malformed("a client's configuration for a server"));
        };
        let curves: Vec<u16> = bases.iter().map(|&(curve, _)| curve).collect();
        let curve = hello.curve(&curves);
        let base = bases.iter().find(|&&(id, _)| Some(id) == curve);
        // With none in common, any will say so.
        let Some((_, base)) = base.or(bases.first()) else {
            return Err(Halt::malformed("a server without a curve"));
        };
        let (shown, key) = own(&made.provider, &chosen)?;
        let mut own = ServerConfig::clone(base);
        own.cert_resolver = Arc::new(Chosen(Some(key)));
        own.alpn_protocols = wired(&self.protocols);
        self.shown = Some(shown);
        let own = Arc::new(own);
        let (session, heard) = hearing(&self.name, || accepted.into_connection(own));
        let broke = self.heard(heard)?;
        match session {
            Ok(session) => self.speak(Connection::Server(session)),
            Err((error, mut alert)) => {
                let mut tells = Vec::new();
                // Memory takes all of it.
                let _ = alert.write_all(&mut tells);
                let broke = broke.unwrap_or_else(|| self.broke(&error));
                self.fail(broke, tells);
            }
        }
        Ok(())
    }

    /// Goes on with one record that has come.
    fn take(&mut self, record: Vec<u8>) -> Result<Option<Wants>, Halt> {
        match std::mem::replace(&mut self.at, At::Over) {
            At::Greets(mut acceptor, mut message) => {
                message.extend_from_slice(&record[HEAD..]);
                let mut left = &record[..];
                while !left.is_empty() && matches!(acceptor.read_tls(&mut left), Ok(1..)) {}
                match acceptor.accept() {
                    Ok(Some(accepted)) => return self.greeted(accepted, &message),
                    Ok(None) => self.at = At::Greets(acceptor, message),
                    Err((error, mut alert)) => {
                        let mut tells = Vec::new();
                        // Memory takes all of it.
                        let _ = alert.write_all(&mut tells);
                        self.fail(self.broke(&error), tells);
                    }
                }
            }
            At::Speaks(mut session) => {
                let (state, heard) = hearing(&self.name, || give(&mut session, &record));
                let broke = self.heard(heard)?;
                match state {
                    Ok(state) if state.peer_has_closed() && session.is_handshaking() => {
                        self.at = At::Fails(Broke::Other("EOF".to_owned()));
                    }
                    Ok(_) => self.at = At::Speaks(session),
                    Err(error) => {
                        let broke = broke.unwrap_or_else(|| self.broke(&error));
                        let is_12 = session.protocol_version() == Some(ProtocolVersion::TLSv1_2);
                        let tells = match error {
                            // Go has the alert for it in TLS 1.3 alone.
                            rustls::Error::NoCertificatesPresented if is_12 => {
                                alert_record(AlertDescription::HandshakeFailure)
                            }
                            _ => sends(&mut session),
                        };
                        self.fail(broke, tells);
                    }
                }
            }
            at => self.at = at,
        }
        Ok(None)
    }

    /// Takes the program's answer to what it was asked.
    fn answered(
        &mut self,
        cx: &mut dyn Context,
        asked: Asked,
        answer: Option<&Value>,
    ) -> Result<Option<Wants>, Halt> {
        let wrong = || Halt::malformed("the answer of a function of a TLS configuration");
        match asked {
            Asked::Log(mut writing) => {
                if let Turn::Wait(wants) = writing.step(cx, answer)? {
                    self.asked = Some(Asked::Log(writing));
                    return Ok(Some(wants));
                }
                // Go goes on without a log that cannot be written.
            }
            Asked::Choice => {
                let chosen = answer.and_then(Option::<Shared<Certificate>>::read);
                self.choose(chosen.ok_or_else(wrong)?)?;
            }
            Asked::Verdict => {
                let why = answer.and_then(<&str>::read).ok_or_else(wrong)?;
                if !why.is_empty() {
                    // rustls has no way to say so in TLS 1.3, where it takes
                    // the session's keys. Before that, nothing this side has
                    // sent was encrypted yet.
                    let tells = match self.is_13() {
                        true => Vec::new(),
                        false => alert_record(AlertDescription::BadCertificate),
                    };
                    self.fail(Broke::Other(why.to_owned()), tells);
                }
            }
        }
        Ok(None)
    }

    /// What is known of a session, whose handshake may still go on.
    fn facts(&self, session: &Connection) -> Facts {
        let version = match session.protocol_version() {
            Some(ProtocolVersion::TLSv1_3) => 13,
            _ => 12,
        };
        let resumed = session.handshake_kind() == Some(HandshakeKind::Resumed);
        let suite = session.negotiated_cipher_suite();
        let suite = suite.map_or(CipherSuite::Unknown(0), |suite| suite.suite());
        // Go knows the curve of TLS 1.2 only once a client has answered.
        let is_early = version == 12 && !self.config.asks.is_server && session.is_handshaking();
        let group = session.negotiated_key_exchange_group();
        let curve = match group.filter(|_| !is_early).map(|group| group.name()) {
            Some(NamedGroup::X25519) => "X25519",
            Some(NamedGroup::secp256r1) => "P256",
            Some(NamedGroup::secp384r1) => "P384",
            _ => "",
        };
        let peers = session.peer_certificates().unwrap_or_default().iter();
        let peers = peers.filter_map(|der| x509::Certificate::parse(der).ok());
        let peers: Chain = peers.map(Arc::new).collect();
        let mut chains = self.chains.clone();
        let asks = &self.config.asks;
        let is_checked = match asks.is_server {
            true => asks.client_auth >= 3,
            false => !asks.insecure,
        };
        if resumed && is_checked && !peers.is_empty() {
            // The session does not say how it was trusted.
            let (host, usage) = match asks.is_server {
                true => ("", Usage::Client),
                false => (&*self.name, Usage::Server),
            };
            chains = asks.roots.lead(&peers, host, usage).unwrap_or_default();
        }
        let protocol = session.alpn_protocol().unwrap_or_default();
        Facts {
            is_server: asks.is_server,
            version,
            resumed,
            suite: suite.into(),
            curve,
            protocol: String::from_utf8_lossy(protocol).into_owned(),
            name: match asks.is_server {
                true => self.name.clone(),
                false => told_name(&self.name).to_owned(),
            },
            own: self.shown.clone().filter(|_| !resumed),
            peers,
            chains,
            renegotiates: asks.renegotiates,
        }
    }

    /// Whether it waits for the program, and not for the line beneath.
    pub(crate) fn asks(&self) -> bool {
        self.asked.is_some()
    }

    /// Goes on with it until it has to wait. It comes to a line that TLS
    /// carries, whose deadlines are those the line beneath had. `waker` is of
    /// whoever waits for the line beneath.
    pub(crate) fn go(
        &mut self,
        cx: &mut dyn Context,
        waker: &Waker,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Result<Shared<Line>, Broke>>, Halt> {
        loop {
            if let Some(asked) = self.asked.take() {
                if let Some(wants) = self.answered(cx, asked, answer.take())? {
                    return Ok(Turn::Wait(wants));
                }
                continue;
            }
            if let Some(line) = self.keys.pop_front() {
                if let Some(log) = &self.config.asks.key_log {
                    // One that is closed takes no more.
                    if let Ok(writing) =
                        Writing::start(log.clone(), line.into_bytes(), Then::Flush)?
                    {
                        if let Some(wants) =
                            self.answered(cx, Asked::Log(Box::new(writing)), None)?
                        {
                            return Ok(Turn::Wait(wants));
                        }
                    }
                }
                continue;
            }
            if let At::Speaks(session) = &mut self.at {
                let is_known = !session.is_handshaking() || session.peer_certificates().is_some();
                let verify = self.config.asks.verify.clone();
                if let Some(verify) = verify.filter(|_| is_known && !self.is_judged) {
                    self.is_judged = true;
                    self.asked = Some(Asked::Verdict);
                    let At::Speaks(session) = &self.at else {
                        continue;
                    };
                    let state = self.facts(session).listed(false);
                    let state = crate::value::Answer::answer(state);
                    return Ok(Turn::Wait(Wants::Call(verify, vec![state])));
                }
                if self.put.is_none() {
                    let octets = sends(session);
                    self.put(octets);
                }
            }
            let is_done = matches!(&self.at, At::Speaks(session) if !session.is_handshaking());
            let reads_later = is_done && self.config.asks.is_server && self.is_13();
            if let Some(put) = &mut self.put {
                match put.go() {
                    // The tickets of TLS 1.3 are read when the client next
                    // reads something.
                    None if reads_later => {}
                    None => return Ok(Turn::Wait(Wants::Outside(put.wait(waker)))),
                    Some(Ok(())) => {
                        self.put = None;
                        continue;
                    }
                    Some(Err(error)) => {
                        self.put = None;
                        if !matches!(self.at, At::Fails(_)) {
                            self.at = At::Fails(self.lost("write", error));
                        }
                    }
                }
            }
            match std::mem::replace(&mut self.at, At::Over) {
                At::Fails(broke) => return Ok(Turn::Done(Err(broke))),
                At::Speaks(session) if is_done => return Ok(Turn::Done(Ok(self.done(*session)))),
                At::Over => return Err(Halt::malformed("a handshake that is over")),
                at => self.at = at,
            }
            match self.records.next(self.is_13()) {
                Ok(Some(record)) => {
                    if let Some(wants) = self.take(record)? {
                        return Ok(Turn::Wait(wants));
                    }
                }
                Err(why) => {
                    let starts = self.records.held.first_chunk().copied().unwrap_or_default();
                    self.at = At::Fails(Broke::NotTls { why, starts });
                }
                Ok(None) => match self.records.fill(&self.under) {
                    Ok(true) => {}
                    Ok(false) => self.at = At::Fails(self.ended()),
                    Err(error) => match error.kind() {
                        ErrorKind::WouldBlock => {
                            let wait = self.under.wait(Way::Read, waker);
                            return Ok(Turn::Wait(Wants::Outside(wait)));
                        }
                        ErrorKind::Interrupted => {}
                        _ => self.at = At::Fails(self.lost("read", error)),
                    },
                },
            }
        }
    }

    fn is_13(&self) -> bool {
        match &self.at {
            At::Speaks(session) => session.protocol_version() == Some(ProtocolVersion::TLSv1_3),
            _ => false,
        }
    }

    /// The line that a handshake which is done comes to.
    fn done(&mut self, session: Connection) -> Shared<Line> {
        let facts = self.facts(&session);
        let is_13 = facts.version == 13;
        let secure = Secure {
            under: self.under.clone(),
            is_13,
            inner: Mutex::new(Inner {
                session,
                records: std::mem::take(&mut self.records),
                put: self.put.take(),
                ended: None,
                is_shut: false,
            }),
        };
        let line = Line::secured(secure, facts);
        for way in [Way::Read, Way::Write] {
            line.until(way, self.under.until_of(way));
            self.under.until(way, 0);
        }
        line
    }
}

/// How the reading of a connection came to its end.
enum Ended {
    /// The peer said that it is over, or the line beneath ended.
    Well,
    /// The line ended within a record.
    Short,
    /// The peer sent an alert.
    Alert(String),
    /// A record was no good, and why.
    Bad(String),
}

impl Ended {
    fn read(&self) -> std::io::Result<usize> {
        Err(match self {
            Ended::Well => return Ok(0),
            Ended::Short => ErrorKind::UnexpectedEof.into(),
            Ended::Alert(text) => {
                Error::new(ErrorKind::ConnectionReset, format!("remote error: {text}"))
            }
            Ended::Bad(why) => Error::new(ErrorKind::InvalidData, BadRecord(why.clone())),
        })
    }
}

struct Inner {
    session: Connection,
    records: Records,
    /// What is on its way to the line beneath.
    put: Option<Put>,
    ended: Option<Ended>,
    /// Whether the peer was told that nothing more comes.
    is_shut: bool,
}

impl Inner {
    /// Sends what the session has for the peer. `None` is that some of it is
    /// still on its way.
    fn flush(&mut self, under: &Shared<Line>) -> Option<std::io::Result<()>> {
        loop {
            if let Some(put) = &mut self.put {
                let sent = put.go()?;
                self.put = None;
                if sent.is_err() {
                    return Some(sent);
                }
            }
            let octets = sends(&mut self.session);
            if octets.is_empty() {
                return Some(Ok(()));
            }
            self.put = Some(Put::new(under, octets));
        }
    }
}

/// How much of a write goes into one record.
const RECORD: usize = 16 << 10;

/// TLS over a connection.
pub(crate) struct Secure {
    under: Shared<Line>,
    is_13: bool,
    inner: Mutex<Inner>,
}

impl Secure {
    pub(crate) fn under(&self) -> &Shared<Line> {
        &self.under
    }

    pub(crate) fn read(&self, into: &mut [u8], is_late: bool) -> std::io::Result<usize> {
        let inner = &mut *locked(&self.inner);
        if into.is_empty() {
            return Ok(0);
        }
        loop {
            if let Ok(count @ 1..) = inner.session.reader().read(into) {
                return Ok(count);
            }
            if let Some(ended) = &inner.ended {
                return ended.read();
            }
            if is_late {
                return Err(ErrorKind::TimedOut.into());
            }
            match inner.records.next(self.is_13) {
                Ok(Some(record)) => {
                    // A handshake is over, so there is nobody to ask.
                    let (state, _) = hearing("", || give(&mut inner.session, &record));
                    match state {
                        Ok(state) if state.peer_has_closed() => inner.ended = Some(Ended::Well),
                        Ok(_) => {}
                        Err(rustls::Error::AlertReceived(alert)) => {
                            inner.ended = Some(Ended::Alert(alert_text(alert)));
                        }
                        Err(error) => {
                            inner.ended = Some(Ended::Bad(wrong_record(&error).to_owned()));
                        }
                    }
                    // An answer that does not go now goes with the next.
                    let _ = inner.flush(&self.under);
                }
                Err(why) => inner.ended = Some(Ended::Bad(why)),
                Ok(None) => match inner.records.fill(&self.under) {
                    Ok(true) => {}
                    Ok(false) => {
                        inner.ended = Some(match inner.records.is_between() {
                            true => Ended::Well,
                            false => Ended::Short,
                        });
                    }
                    Err(error) => {
                        if error.kind() == ErrorKind::WouldBlock {
                            // The same goes for it.
                            let _ = inner.flush(&self.under);
                        }
                        return Err(error);
                    }
                },
            }
        }
    }

    /// Writes as much of `octets` as one record holds. `waits` is whether an
    /// earlier call did, and that is still on its way.
    pub(crate) fn write(
        &self,
        octets: &[u8],
        waits: &mut bool,
        is_late: bool,
    ) -> std::io::Result<usize> {
        let inner = &mut *locked(&self.inner);
        if inner.is_shut {
            return Err(Error::other("tls: protocol is shutdown"));
        }
        if is_late {
            return Err(ErrorKind::TimedOut.into());
        }
        let blocked = || Err(ErrorKind::WouldBlock.into());
        let count = octets.len().min(RECORD);
        if !*waits {
            let Some(sent) = inner.flush(&self.under) else {
                return blocked();
            };
            sent?;
            inner.session.writer().write_all(&octets[..count])?;
            *waits = true;
        }
        let Some(sent) = inner.flush(&self.under) else {
            return blocked();
        };
        *waits = false;
        sent.map(|()| count)
    }

    /// What a read or a write that cannot go on waits for: the line beneath,
    /// which a read waits to write to as well when it has something to tell the
    /// peer.
    pub(crate) fn wait(&self, way: Way, waker: &Waker) -> Outside {
        let inner = &mut *locked(&self.inner);
        let writes = || self.under.wait(Way::Write, waker);
        let reads = || self.under.wait(Way::Read, waker);
        // Another read may have left some of a record.
        let has_more = |session: &mut Connection| match session.process_new_packets() {
            Ok(state) => state.plaintext_bytes_to_read() > 0,
            Err(_) => true,
        };
        match way {
            Way::Write => writes(),
            Way::Read if inner.ended.is_some() || has_more(&mut inner.session) => {
                waker.wake_by_ref();
                Outside::at(None)
            }
            Way::Read if inner.put.is_some() => reads().or(writes()),
            Way::Read => reads(),
        }
    }

    /// Tells the peer that nothing more comes.
    pub(crate) fn shut(&self) {
        let inner = &mut *locked(&self.inner);
        if !std::mem::replace(&mut inner.is_shut, true) {
            inner.session.send_close_notify();
        }
        // A peer that reads nothing is not waited for.
        let _ = inner.flush(&self.under);
    }

    pub(crate) fn export(
        &self,
        label: &[u8],
        context: Option<&[u8]>,
        count: usize,
    ) -> std::io::Result<Vec<u8>> {
        let octets = vec![0; count];
        if count == 0 {
            return Ok(octets);
        }
        let session = &locked(&self.inner).session;
        let made = session.export_keying_material(octets, label, context);
        made.map_err(|error| Error::other(format!("crypto/tls: {error}")))
    }
}

impl Drop for Secure {
    /// A line that closes closes the one beneath it.
    fn drop(&mut self) {
        self.shut();
        self.under.close();
    }
}
