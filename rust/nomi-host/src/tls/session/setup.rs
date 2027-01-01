//! What rustls is told of a configuration, and what it asks while it works:
//! whether a certificate is trusted, which one to show, and where its secrets
//! go. It asks where nothing can wait and no program can be asked. What it is
//! answered, and why, is left in [`HEARD`] for the handshake to take up when
//! rustls returns.
//!
//! macOS and iOS are asked whether they trust a server, as Go asks them.
//! Elsewhere the roots that the machine lists are checked against by the code
//! that checks against a program's own.

use std::cell::RefCell;
use std::sync::Arc;
#[cfg(not(target_vendor = "apple"))]
use std::sync::OnceLock;

use nomi_crypto::x509::{self, Chain, Check, Pool, Refusal, Usage, Why};
use nomi_rt::{Halt, Shared};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{ClientConfig, ResolvesClientCert, Resumption};
use rustls::crypto::ring::{self, cipher_suite, kx_group};
use rustls::crypto::{
    verify_tls12_signature, verify_tls13_signature, CryptoProvider, SupportedKxGroup,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ClientHello, NoServerSessionStorage, ResolvesServerCert, ServerConfig};
use rustls::sign::CertifiedKey;
use rustls::{
    CertificateError, DigitallySignedStruct, DistinguishedName, KeyLog, SignatureScheme,
    SupportedCipherSuite,
};

use crate::system::local_time;
use crate::tls::{Broke, Certificate, Roots, TlsConfig};
/// The suites of TLS 1.2, first those for a key that is RSA, in Go's order.
const RSA: [u16; 3] = [0xc02f, 0xc030, 0xcca8];
const ECDSA: [u16; 3] = [0xc02b, 0xc02c, 0xcca9];

/// The numbers of the suites of TLS 1.2 that go with a key.
pub(in crate::tls) fn suites(is_ecdsa: bool) -> &'static [u16] {
    match is_ecdsa {
        true => &ECDSA,
        false => &RSA,
    }
}

/// Every suite there is, in the order Go prefers them.
const SUITES: [SupportedCipherSuite; 9] = [
    cipher_suite::TLS13_AES_128_GCM_SHA256,
    cipher_suite::TLS13_AES_256_GCM_SHA384,
    cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
    cipher_suite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
    cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
    cipher_suite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
    cipher_suite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
    cipher_suite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
    cipher_suite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
];

/// What rustls was told and asked while it worked on one record.
#[derive(Default)]
pub(super) struct Heard {
    /// The host that a client is to reach.
    host: String,
    /// Why the peer's certificate is refused.
    pub(super) broke: Option<Broke>,
    /// What this engine lacks to go on.
    pub(super) halt: Option<Halt>,
    pub(super) chains: Vec<Chain>,
    /// The certificate that a client shows.
    pub(super) shown: Option<Shared<Certificate>>,
    /// Lines for the log of keys.
    pub(super) keys: Vec<String>,
}

thread_local! {
    static HEARD: RefCell<Heard> = RefCell::default();
}

fn hear(told: impl FnOnce(&mut Heard)) {
    HEARD.with_borrow_mut(told);
}

/// Runs a call of rustls that is about `host`, and answers what came of it.
pub(super) fn hearing<T>(host: &str, call: impl FnOnce() -> T) -> (T, Heard) {
    HEARD.set(Heard {
        host: host.to_owned(),
        ..Heard::default()
    });
    (call(), HEARD.take())
}

/// Go's `systemVerify`: whether the system trusts a server's
/// certificate.
#[cfg(target_vendor = "apple")]
fn trusted(chain: &[Arc<x509::Certificate>], host: &str) -> Result<Vec<Chain>, Refusal> {
    use security_framework::certificate::SecCertificate;
    use security_framework::policy::SecPolicy;
    use security_framework::secure_transport::SslProtocolSide;
    use security_framework::trust::SecTrust;

    // `errSecCertificateExpired`, `errSecHostNameMismatch` and
    // `errSecNotTrusted`.
    const EXPIRED: isize = -67818;
    const OTHER_HOST: isize = -67602;
    const NOT_TRUSTED: isize = -67843;

    let failed = |error: security_framework::base::Error| Refusal::from(error.to_string());
    let certificates = chain.iter().map(|one| SecCertificate::from_der(one.der()));
    let certificates: Vec<SecCertificate> =
        certificates.collect::<Result<_, _>>().map_err(failed)?;
    let policy = SecPolicy::create_ssl(SslProtocolSide::SERVER, Some(host));
    let trust = SecTrust::create_with_certificates(&certificates, &[policy]).map_err(failed)?;
    if let Err(error) = trust.evaluate_with_error() {
        let text = error.description().to_string();
        return Err(match error.code() {
            EXPIRED => Refusal::Invalid {
                why: Why::Expired,
                text: format!("x509: certificate has expired or is not yet valid: {text}"),
            },
            OTHER_HOST => match chain[0].verify_host(host) {
                Err(why) => why.into(),
                Ok(()) => format!("x509: {text}").into(),
            },
            NOT_TRUSTED => Refusal::Invalid {
                why: Why::UnknownAuthority,
                text: "x509: certificate signed by unknown authority".to_owned(),
            },
            _ => format!("x509: {text}").into(),
        });
    }
    let found = trust.chain();
    let found = found
        .iter()
        .map(|one| x509::Certificate::parse(&one.to_der()));
    let found: Chain = found
        .map(|one| one.map(Arc::new))
        .collect::<Result<_, _>>()?;
    if !host.is_empty() {
        chain[0].verify_host(host)?;
    }
    x509::good_for(vec![found], Usage::Server)
}

/// The roots that this machine lists.
#[cfg(not(target_vendor = "apple"))]
fn listed() -> &'static Pool {
    static LISTED: OnceLock<Pool> = OnceLock::new();
    LISTED.get_or_init(|| {
        let mut pool = Pool::default();
        for der in rustls_native_certs::load_native_certs().certs {
            // Go passes over one that it does not read.
            if let Ok(certificate) = x509::Certificate::parse(&der) {
                pool.add(Arc::new(certificate));
            }
        }
        pool
    })
}

impl Roots {
    /// The ways from the first certificate to one that is trusted.
    pub(super) fn lead(
        &self,
        chain: &[Arc<x509::Certificate>],
        host: &str,
        usage: Usage,
    ) -> Result<Vec<Chain>, Refusal> {
        let roots = match self {
            Roots::Own(roots) => &**roots,
            #[cfg(target_vendor = "apple")]
            Roots::System if usage == Usage::Server => return trusted(chain, host),
            #[cfg(target_vendor = "apple")]
            Roots::System => {
                let why = "a client's certificate against the roots of this system";
                return Err(Refusal::Unsupported(why.to_owned()));
            }
            #[cfg(not(target_vendor = "apple"))]
            Roots::System => listed(),
        };
        let mut intermediates = Pool::default();
        for one in &chain[1..] {
            intermediates.add(one.clone());
        }
        let check = Check {
            roots,
            intermediates: &intermediates,
            host,
            usage,
            now: local_time(),
        };
        x509::verify(&chain[0], &check)
    }
}

/// Checks the peer's certificates as Go does, and the signatures of its
/// handshake as rustls does.
struct Verifies {
    /// What it trusts, or `None` to look at no more than whether a
    /// certificate is one.
    roots: Option<Roots>,
    usage: Usage,
    provider: Arc<CryptoProvider>,
    /// Go's `ClientAuthType`, of a server.
    client_auth: i64,
    /// Whom a client's certificate may be from.
    hints: Vec<DistinguishedName>,
}

impl std::fmt::Debug for Verifies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Verifies")
    }
}

impl Verifies {
    fn check(&self, first: &CertificateDer, rest: &[CertificateDer]) -> Result<(), rustls::Error> {
        let refused = |broke, error| {
            hear(|heard| heard.broke = Some(broke));
            Err(rustls::Error::InvalidCertificate(error))
        };
        let chain = std::iter::once(first).chain(rest);
        let chain: Chain = match chain
            .map(|der| x509::Certificate::parse(der).map(Arc::new))
            .collect::<Result<_, _>>()
        {
            Ok(chain) => chain,
            Err(why) => {
                let whose = match self.usage {
                    Usage::Server => "certificate from server",
                    Usage::Client => "client certificate",
                };
                let why = format!("tls: failed to parse {whose}: {why}");
                return refused(Broke::Other(why), CertificateError::BadEncoding);
            }
        };
        let Some(roots) = &self.roots else {
            return Ok(());
        };
        let host = match self.usage {
            Usage::Server => HEARD.with_borrow(|heard| heard.host.clone()),
            Usage::Client => String::new(),
        };
        match roots.lead(&chain, &host, self.usage) {
            Ok(chains) => {
                hear(|heard| heard.chains = chains);
                Ok(())
            }
            Err(Refusal::Unsupported(what)) => {
                hear(|heard| heard.halt = Some(Halt::unsupported(what)));
                Err(CertificateError::BadEncoding.into())
            }
            Err(Refusal::Invalid { why, text }) => {
                // Go's client tells a server no more than that it is bad.
                let error = match (self.usage, why) {
                    (Usage::Client, Why::UnknownAuthority) => CertificateError::UnknownIssuer,
                    (Usage::Client, Why::Expired) => CertificateError::Expired,
                    _ => CertificateError::BadEncoding,
                };
                refused(Broke::Verification { text, peers: chain }, error)
            }
        }
    }

    fn signed(
        &self,
        verify: Verify,
        message: &[u8],
        certificate: &CertificateDer,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify(message, certificate, signature, algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        let algorithms = &self.provider.signature_verification_algorithms;
        algorithms.supported_schemes()
    }
}

type Verify = fn(
    &[u8],
    &CertificateDer<'_>,
    &DigitallySignedStruct,
    &rustls::crypto::WebPkiSupportedAlgorithms,
) -> Result<HandshakeSignatureValid, rustls::Error>;

/// What both kinds of verifier ask of a handshake's signature.
macro_rules! signatures {
    () => {
        fn verify_tls12_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            self.signed(verify_tls12_signature, message, certificate, signature)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            self.signed(verify_tls13_signature, message, certificate, signature)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.schemes()
        }
    };
}

impl ServerCertVerifier for Verifies {
    fn verify_server_cert(
        &self,
        first: &CertificateDer<'_>,
        rest: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(first, rest)
            .map(|()| ServerCertVerified::assertion())
    }

    signatures!();
}

impl ClientCertVerifier for Verifies {
    fn offer_client_auth(&self) -> bool {
        self.client_auth > 0
    }

    fn client_auth_mandatory(&self) -> bool {
        matches!(self.client_auth, 2 | 4)
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &self.hints
    }

    fn verify_client_cert(
        &self,
        first: &CertificateDer<'_>,
        rest: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.check(first, rest)
            .map(|()| ClientCertVerified::assertion())
    }

    signatures!();
}

/// A certificate as the program has it and as rustls does.
pub(super) type Own = (Shared<Certificate>, Arc<CertifiedKey>);

pub(super) fn own(
    provider: &CryptoProvider,
    certificate: &Shared<Certificate>,
) -> Result<Own, Halt> {
    let pair = &certificate.0;
    let chain = pair.chain.iter().cloned().map(CertificateDer::from);
    let key = PrivateKeyDer::Pkcs8(pair.key.clone().into());
    let key = provider.key_provider.load_private_key(key);
    // One of RSA may be too short, and ring has no P-521.
    let failed = |error| Halt::unsupported(format!("TLS with a certificate's key: {error}"));
    let key = CertifiedKey::new(chain.collect(), key.map_err(failed)?);
    Ok((certificate.clone(), Arc::new(key)))
}

/// The certificates a client may show, of which it shows the first that the
/// server has a use for.
struct Shows(Vec<Own>);

impl std::fmt::Debug for Shows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Shows")
    }
}

impl ResolvesClientCert for Shows {
    fn resolve(&self, from: &[&[u8]], schemes: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        let fits = |(certificate, key): &&Own| {
            let is_from = |one: &x509::Certificate| from.contains(&one.issuer());
            let is_known = || {
                let mut chain = certificate.0.chain.iter();
                chain.any(|der| x509::Certificate::parse(der).is_ok_and(|one| is_from(&one)))
            };
            key.key.choose_scheme(schemes).is_some() && (from.is_empty() || is_known())
        };
        let (certificate, key) = self.0.iter().find(fits)?;
        hear(|heard| heard.shown = Some(certificate.clone()));
        Some(key.clone())
    }

    fn has_certs(&self) -> bool {
        !self.0.is_empty()
    }
}

/// The one certificate a server shows a client.
#[derive(Debug)]
pub(super) struct Chosen(pub(super) Option<Arc<CertifiedKey>>);

impl ResolvesServerCert for Chosen {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        self.0.clone()
    }
}

/// Go's `KeyLogWriter`.
#[derive(Debug)]
struct Logs;

impl KeyLog for Logs {
    fn log(&self, label: &str, client: &[u8], secret: &[u8]) {
        // Go tells of no more than decrypting takes.
        if label == "EXPORTER_SECRET" {
            return;
        }
        let hex = |octets: &[u8]| -> String { octets.iter().map(|b| format!("{b:02x}")).collect() };
        let line = format!("{label} {} {}\n", hex(client), hex(secret));
        hear(|heard| heard.keys.push(line));
    }
}

/// What rustls has of a configuration.
pub(in crate::tls) struct Made {
    pub(super) provider: Arc<CryptoProvider>,
    pub(super) side: Side,
}

pub(super) enum Side {
    Client(Arc<ClientConfig>),
    /// One for each curve, the best first. rustls has an order of its own for
    /// the curves, so it is given the one that Go would choose.
    Server(Vec<(u16, ServerConfig)>),
}

/// The curves in the order Go prefers them, by the names std has for them.
fn curves() -> [(&'static str, &'static dyn SupportedKxGroup); 3] {
    [
        ("X25519", kx_group::X25519),
        ("P256", kx_group::SECP256R1),
        ("P384", kx_group::SECP384R1),
    ]
}

impl Made {
    fn new(config: &TlsConfig) -> Result<Made, Halt> {
        let asks = &config.asks;
        let (oldest, newest) = asks.versions;
        if newest < 12 {
            return Err(Halt::unsupported("TLS 1.0 and TLS 1.1"));
        }
        // rustls calls it deprecated only for a feature that is not on.
        #[allow(deprecated)]
        let mut provider = ring::default_provider();
        let speaks = |version| (oldest..=newest).contains(&version);
        let named = |suite: &SupportedCipherSuite| match (suite, &asks.suites) {
            (SupportedCipherSuite::Tls12(_), Some(named)) => {
                speaks(12) && named.contains(&u16::from(suite.suite()))
            }
            (SupportedCipherSuite::Tls12(_), None) => speaks(12),
            // Go lets no program choose among these.
            (SupportedCipherSuite::Tls13(_), _) => speaks(13),
        };
        provider.cipher_suites = SUITES.into_iter().filter(named).collect();
        let suites = &provider.cipher_suites;
        let has = |version| suites.iter().any(|suite| suite.version() == version);
        let versions = [&rustls::version::TLS13, &rustls::version::TLS12];
        let versions: Vec<_> = versions
            .into_iter()
            .filter(|&version| has(version))
            .collect();
        if versions.is_empty() {
            return Err(Halt::unsupported("TLS 1.2 with the cipher suites named"));
        }
        let is_named = |name: &str| asks.curves.is_empty() || asks.curves.iter().any(|c| c == name);
        let groups = curves().into_iter().filter(|(name, _)| is_named(name));
        provider.kx_groups = groups.map(|(_, group)| group).collect();
        if provider.kx_groups.is_empty() {
            return Err(Halt::unsupported("TLS with the curves named"));
        }
        let provider = Arc::new(provider);
        let refused = |error: rustls::Error| Halt::unsupported(format!("TLS: {error}"));
        let logs: Option<Arc<dyn KeyLog>> = asks.key_log.is_some().then(|| Arc::new(Logs) as _);
        let has_roots = match asks.is_server {
            true => asks.client_auth >= 3,
            false => !asks.insecure,
        };
        let verifies = Verifies {
            roots: has_roots.then(|| asks.roots.clone()),
            usage: match asks.is_server {
                true => Usage::Client,
                false => Usage::Server,
            },
            provider: provider.clone(),
            client_auth: asks.client_auth,
            hints: match &asks.roots {
                Roots::Own(roots) => roots.subjects().map(|name| name.to_vec().into()).collect(),
                Roots::System => Vec::new(),
            },
        };
        let side = if asks.is_server {
            let verifies = Arc::new(verifies);
            let tickets = asks.tickets.then(ring::Ticketer::new);
            let tickets = tickets.transpose().map_err(refused)?;
            let with = |&group: &&'static dyn SupportedKxGroup| {
                let provider = CryptoProvider {
                    kx_groups: vec![group],
                    ..CryptoProvider::clone(&provider)
                };
                let builder = ServerConfig::builder_with_provider(Arc::new(provider));
                let builder = builder.with_protocol_versions(&versions).map_err(refused)?;
                let mut made = builder
                    .with_client_cert_verifier(verifies.clone())
                    .with_cert_resolver(Arc::new(Chosen(None)));
                made.ignore_client_order = true;
                made.session_storage = Arc::new(NoServerSessionStorage {});
                made.send_tls13_tickets = usize::from(asks.tickets);
                if let Some(tickets) = &tickets {
                    made.ticketer = tickets.clone();
                }
                if let Some(logs) = &logs {
                    made.key_log = logs.clone();
                }
                Ok::<_, Halt>((group.name().into(), made))
            };
            let made = provider.kx_groups.iter().map(with);
            Side::Server(made.collect::<Result<_, _>>()?)
        } else {
            let certificates = config.certificates.iter();
            let shows = certificates.map(|one| own(&provider, one));
            let builder = ClientConfig::builder_with_provider(provider.clone());
            let builder = builder.with_protocol_versions(&versions).map_err(refused)?;
            let mut made = builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(verifies))
                .with_client_cert_resolver(Arc::new(Shows(shows.collect::<Result<_, _>>()?)));
            made.resumption = match asks.sessions {
                sessions if sessions > 0 && asks.tickets => {
                    Resumption::in_memory_sessions(sessions)
                }
                _ => Resumption::disabled(),
            };
            if let Some(logs) = logs {
                made.key_log = logs;
            }
            Side::Client(Arc::new(made))
        };
        Ok(Made { provider, side })
    }
}

impl TlsConfig {
    pub(super) fn made(&self) -> Result<&Made, Halt> {
        if let Some(made) = self.made.get() {
            return Ok(made);
        }
        let made = Made::new(self)?;
        Ok(self.made.get_or_init(|| made))
    }
}
