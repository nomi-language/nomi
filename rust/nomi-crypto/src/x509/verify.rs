//! Go's `Certificate.Verify` and `Certificate.VerifyHostname`: the chains
//! from a certificate to a pool's roots, and whether it is for a host.

use super::*;

/// Certificates a chain may end at, or pass through: Go's `x509.CertPool`.
#[derive(Default)]
pub struct Pool {
    certificates: Vec<Arc<Certificate>>,
}

impl Pool {
    /// Go's `AppendCertsFromPEM`: adds those in `text`, and answers whether
    /// there is any. One that does not parse is passed over.
    pub fn add_pem(&mut self, text: &[u8]) -> bool {
        let (mut any, mut rest) = (false, text);
        while let Some((block, after)) = pem::decode(rest) {
            rest = after;
            if block.kind != CERTIFICATE.as_bytes() || block.has_headers {
                continue;
            }
            if let Ok(certificate) = Certificate::parse(&block.bytes) {
                self.add(Arc::new(certificate));
                any = true;
            }
        }
        any
    }

    pub fn add(&mut self, certificate: Arc<Certificate>) {
        if !self.contains(&certificate) {
            self.certificates.push(certificate);
        }
    }

    /// Their subjects, each as DER: Go's `Subjects`.
    pub fn subjects(&self) -> impl Iterator<Item = &[u8]> {
        self.certificates.iter().map(|held| &held.raw_subject[..])
    }

    fn contains(&self, certificate: &Certificate) -> bool {
        self.certificates
            .iter()
            .any(|held| held.raw == certificate.raw)
    }

    /// Those named as `of`'s issuer is, the likeliest first.
    fn parents(&self, of: &Certificate) -> Vec<&Arc<Certificate>> {
        let named = |held: &&Arc<Certificate>| held.raw_subject == of.raw_issuer;
        let mut found: Vec<_> = self.certificates.iter().filter(named).collect();
        found.sort_by_key(|held| {
            let (own, wanted) = (&held.subject_key_id, &of.authority_key_id);
            match (own == wanted, own.is_empty() != wanted.is_empty()) {
                (true, _) => 0,
                (_, true) => 1,
                _ => 2,
            }
        });
        found
    }
}

/// What a certificate is to be good for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Usage {
    Server,
    Client,
}

/// `anyExtendedKeyUsage`.
const ANY_USAGE: &[u8] = b"\x55\x1d\x25\x00";

impl Usage {
    pub(super) fn oid(self) -> &'static [u8] {
        match self {
            Usage::Server => b"\x2b\x06\x01\x05\x05\x07\x03\x01",
            Usage::Client => b"\x2b\x06\x01\x05\x05\x07\x03\x02",
        }
    }
}

/// What a certificate is checked against.
pub struct Check<'a> {
    pub roots: &'a Pool,
    pub intermediates: &'a Pool,
    /// The host it must be for, or nothing for any.
    pub host: &'a str,
    pub usage: Usage,
    /// The time, on the machine's clock.
    pub now: Offset,
}

/// A certificate and each one that signs the one before.
pub type Chain = Vec<Arc<Certificate>>;

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Leaf,
    Intermediate,
    Root,
}

/// The most signatures that are looked at for one certificate.
const MOST_CHECKS: usize = 100;

/// Go's `Certificate.Verify`: the chains from `leaf` to one of the roots.
pub fn verify(leaf: &Arc<Certificate>, check: &Check) -> Result<Vec<Chain>, Refusal> {
    leaf.is_valid(Place::Leaf, &[], &check.now)?;
    if !check.host.is_empty() {
        leaf.verify_host(check.host)?;
    }
    let chains = match check.roots.contains(leaf) {
        true => vec![vec![leaf.clone()]],
        false => build(leaf, vec![leaf.clone()], &mut 0, check)?,
    };
    let limits = |chain: &Chain| chain.iter().any(|one| one.constrained);
    if chains.iter().any(|chain| chain.len() > 1 && limits(chain)) {
        return Err(Refusal::Unsupported(
            "a certificate authority with name or policy constraints".into(),
        ));
    }
    good_for(chains, check.usage)
}

/// Those of `chains` that are good for `usage` all the way.
pub fn good_for(mut chains: Vec<Chain>, usage: Usage) -> Result<Vec<Chain>, Refusal> {
    chains.retain(|chain| chain.iter().all(|one| one.is_for(usage)));
    match chains.is_empty() {
        true => Err("x509: certificate specifies an incompatible key usage".into()),
        false => Ok(chains),
    }
}

/// Go's `buildChains`: `chain`, which ends at `child`, led on to each root.
fn build(
    child: &Certificate,
    chain: Chain,
    checks: &mut usize,
    check: &Check,
) -> Result<Vec<Chain>, Refusal> {
    let mut chains = Vec::new();
    let mut hint: Option<(Refusal, &Certificate)> = None;
    // Go answers how the last parent it looked at ended.
    let mut ended: Option<Refusal> = None;
    let roots = check.roots.parents(child).into_iter();
    let others = check.intermediates.parents(child).into_iter();
    let parents = roots
        .map(|parent| (Place::Root, parent))
        .chain(others.map(|parent| (Place::Intermediate, parent)));
    for (place, parent) in parents {
        *checks += 1;
        if *checks > MOST_CHECKS {
            ended = Some(
                "x509: signature check attempts limit reached while verifying certificate chain"
                    .into(),
            );
            break;
        }
        if parent.key.is_none() || parent.is_in(&chain) {
            continue;
        }
        if let Err(refusal) = child.check_signature(parent) {
            hint.get_or_insert((refusal.into(), parent));
            continue;
        }
        if let Err(refusal) = parent.is_valid(place, &chain, &check.now) {
            hint.get_or_insert((refusal.clone(), parent));
            ended = Some(refusal);
            continue;
        }
        ended = None;
        let mut longer = chain.clone();
        longer.push(parent.clone());
        if place == Place::Root {
            chains.push(longer);
            continue;
        }
        match build(parent, longer, checks, check) {
            Ok(more) => chains.extend(more),
            Err(refusal) => ended = Some(refusal),
        }
        if *checks > MOST_CHECKS {
            break;
        }
    }
    if !chains.is_empty() {
        return Ok(chains);
    }
    Err(ended.unwrap_or_else(|| {
        let mut text = "x509: certificate signed by unknown authority".to_owned();
        if let Some((Refusal::Invalid { text: because, .. }, parent)) = hint {
            let (because, name) = (quote(because.as_bytes()), parent.called());
            let name = quote(name.as_bytes());
            text = format!(
                "{text} (possibly because of {because} while trying to verify candidate \
                 authority certificate {name})"
            );
        }
        let why = Why::UnknownAuthority;
        Refusal::Invalid { why, text }
    }))
}

impl Certificate {
    /// Go's `isValid`, of a certificate that follows `chain`.
    fn is_valid(
        &self,
        place: Place,
        chain: &[Arc<Certificate>],
        now: &Offset,
    ) -> Result<(), Refusal> {
        if self.unhandled {
            return Err("x509: unhandled critical extension".into());
        }
        if chain
            .last()
            .is_some_and(|child| child.raw_issuer != self.raw_subject)
        {
            let refusal = "x509: issuer name does not match subject from issuing certificate";
            return Err(refusal.into());
        }
        let out = if now.instant < self.not_before.instant {
            Some(("before", &self.not_before))
        } else if now.instant > self.not_after.instant {
            Some(("after", &self.not_after))
        } else {
            None
        };
        if let Some((side, limit)) = out {
            let text = format!(
                "x509: certificate has expired or is not yet valid: current time {} is {side} {}",
                moment(now),
                moment(limit)
            );
            let why = Why::Expired;
            return Err(Refusal::Invalid { why, text });
        }
        if place == Place::Intermediate && !matches!(self.authority, Some((true, _))) {
            let refusal = "x509: certificate is not authorized to sign other certificates";
            return Err(refusal.into());
        }
        if let Some((_, Some(most))) = self.authority {
            if chain.len() as i64 - 1 > most {
                let refusal = "x509: too many intermediates for path length constraint";
                return Err(refusal.into());
            }
        }
        Ok(())
    }

    /// Go's `CheckSignatureFrom`.
    fn check_signature(&self, parent: &Certificate) -> Result<(), String> {
        let unsupported = "x509: cannot verify signature: algorithm unimplemented";
        let signs = match parent.authority {
            Some((is, _)) => is,
            None => parent.version != 3,
        };
        if !signs || (parent.key_usage != 0 && parent.key_usage & CERTIFICATE_SIGNING == 0) {
            return Err(
                "x509: invalid signature: parent certificate cannot sign this kind of \
                        certificate"
                    .into(),
            );
        }
        let (Some(key), Some(algorithm)) = (&parent.key, self.algorithm) else {
            return Err(unsupported.into());
        };
        let hash = match algorithm.hashed {
            Hashed::Nothing => None,
            Hashed::With(hash) => Some(hash),
            Hashed::Insecure => {
                return Err(format!(
                    "x509: cannot verify signature: insecure algorithm {}",
                    algorithm.name
                ))
            }
        };
        let (kind, go_type) = match key {
            PublicKey::Rsa { .. } => ("RSA", "*rsa.PublicKey"),
            PublicKey::Ecdsa { .. } => ("ECDSA", "*ecdsa.PublicKey"),
            PublicKey::Ed25519(_) => ("Ed25519", "ed25519.PublicKey"),
            PublicKey::Unsupported(_) => return Err(unsupported.into()),
        };
        if algorithm.key != kind {
            return Err(format!(
                "x509: signature algorithm specifies an {} public key, but have public key of \
                 type {go_type}",
                algorithm.key
            ));
        }
        let form = match (hash, kind) {
            (None, _) => Form::Ed25519,
            (Some(hash), "ECDSA") => Form::Der(hash),
            (Some(hash), _) if algorithm.name.ends_with("PSS") => Form::Pss(hash),
            (Some(hash), _) => Form::Pkcs1(hash),
        };
        signatures::verify(key, form, true, &self.signed, &self.signature)
    }

    /// Go's `alreadyInChain`.
    fn is_in(&self, chain: &[Arc<Certificate>]) -> bool {
        let same = |one: &&Arc<Certificate>| {
            one.raw_subject == self.raw_subject && one.raw_key == self.raw_key
        };
        for one in chain.iter().filter(same) {
            if one.alternatives == self.alternatives {
                return true;
            }
            // Go looks no further past one of the two without names.
            if one.alternatives.is_none() || self.alternatives.is_none() {
                return false;
            }
        }
        false
    }

    /// Whether nothing it says keeps it from a use.
    fn is_for(&self, usage: Usage) -> bool {
        let named = |one: &Vec<u8>| one == ANY_USAGE || one == usage.oid();
        self.usages.is_empty() || self.usages.iter().any(named)
    }

    /// What Go calls it when it is a parent that did not do.
    fn called(&self) -> String {
        let common = self.subject.common();
        if !common.is_empty() {
            return common.to_owned();
        }
        match self.subject.texts(ORGANIZATION).next() {
            Some(name) => name.to_owned(),
            None => format!("serial:{}", self.serial),
        }
    }

    /// Go's `VerifyHostname`: whether the certificate is for `host`, and what
    /// it is for when it is not.
    pub fn verify_host(&self, host: &str) -> Result<(), String> {
        let inside = host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'));
        let inside = inside.filter(|inside| !inside.is_empty()).unwrap_or(host);
        if let Some(address) = address(inside) {
            return match self.addresses.contains(&address) {
                true => Ok(()),
                false => Err(self.not_for(&address.to_string(), Some(address))),
            };
        }
        let lower = host.to_ascii_lowercase();
        let valid = is_host(&lower, false);
        let found = self.dns_names.iter().any(|name| {
            if valid && is_host(name, true) {
                matches(name, &lower)
            } else {
                let empty = |name: &str| name.is_empty() || name == ".";
                !empty(name) && !empty(&lower) && name.eq_ignore_ascii_case(&lower)
            }
        });
        match found {
            true => Ok(()),
            false => Err(self.not_for(host, None)),
        }
    }

    /// Go's `HostnameError`.
    fn not_for(&self, host: &str, address: Option<IpAddr>) -> String {
        const MOST_NAMES: usize = 100;
        if self.alternatives.is_none() && matches(self.subject.common(), host) {
            return "x509: certificate relies on legacy Common Name field, use SANs instead".into();
        }
        let (names, kind) = match address {
            Some(_) if self.addresses.is_empty() => {
                return format!(
                    "x509: cannot validate certificate for {host} because it doesn't contain any \
                     IP SANs"
                )
            }
            Some(_) => (
                self.addresses.iter().map(IpAddr::to_string).collect(),
                "IP SANs",
            ),
            None => (self.dns_names.clone(), "names"),
        };
        if names.len() >= MOST_NAMES {
            let count = names.len();
            return format!(
                "x509: certificate is valid for {count} {kind}, but none matched {host}"
            );
        }
        let names = names.join(", ");
        if names.is_empty() {
            return format!(
                "x509: certificate is not valid for any names, but wanted to match {host}"
            );
        }
        format!("x509: certificate is valid for {names}, not {host}")
    }
}

/// An address, whose zone does not matter.
fn address(text: &str) -> Option<IpAddr> {
    let (bare, zone) = match text.split_once('%') {
        Some((bare, zone)) => (bare, Some(zone)),
        None => (text, None),
    };
    let address: IpAddr = bare.parse().ok()?;
    let zoned = zone.is_none_or(|zone| address.is_ipv6() && !zone.is_empty());
    zoned.then(|| address.to_canonical())
}

/// Go's `validHostname`.
fn is_host(name: &str, is_pattern: bool) -> bool {
    let name = match is_pattern {
        true => name,
        false => name.strip_suffix('.').unwrap_or(name),
    };
    let is_label = |(at, label): (usize, &str)| {
        let valid = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        (is_pattern && at == 0 && label == "*")
            || !label.is_empty() && !label.starts_with('-') && label.bytes().all(valid)
    };
    name != "*" && name.split('.').enumerate().all(is_label)
}

/// Go's `matchHostnames`.
fn matches(pattern: &str, host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    let (pattern, host): (Vec<_>, Vec<_>) =
        (pattern.split('.').collect(), host.split('.').collect());
    let same = |(at, (pattern, label)): (usize, (&&str, &&str))| {
        (at == 0 && *pattern == "*") || pattern.eq_ignore_ascii_case(label)
    };
    pattern != [""]
        && pattern.len() == host.len()
        && pattern.iter().zip(&host).enumerate().all(same)
}

/// A moment as Go's `time.RFC3339` writes it, to the second.
fn moment(at: &Offset) -> String {
    let mut at = at.clone();
    let rest = at.wall().time.nanosecond;
    at.instant = &at.instant - &Int::from(rest);
    match at.seconds {
        0 => format!("{}Z", at.wall()),
        _ => at.to_string(),
    }
}
